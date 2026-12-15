use crate::{catalog, catalog::*, player::*};
use eframe::egui::{self, Context, TextureHandle};
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, PartialEq)]
pub enum Page {
    Home,
    Search,
    Liked,
    Files,
    List(usize),
    Queue,
    Connect,
}
pub enum Dialog {
    Create(Option<Track>),
    Rename(usize),
    Delete(usize),
    Add(Track),
    Lyrics,
    Import,
}
enum Event {
    Results(u64, Res<Vec<Track>>),
    Audio(u64, Res<PathBuf>),
    Words(u64, Res<Lyrics>),
    Cover(String, Option<image::RgbaImage>),
    Remote(u64, Option<Remote>),
}
pub struct App {
    pub solo: bool,
    pub services: crate::services::Services,
    pub presence: crate::presence::Presence,
    pub tray: crate::tray::Tray,
    pub export: crate::ui::export::Export,
    pub library: Library,
    pub page: Page,
    pub dialog: Option<Dialog>,
    pub name: String,
    pub query: String,
    pub results: Vec<Track>,
    pub searching: bool,
    pub focus_search: bool,
    pub queue: Vec<Track>,
    pub current: Track,
    pub deck: Deck,
    pub busy: bool,
    pub remote: Option<Remote>,
    pub lyrics: Lyrics,
    pub toast: Option<(String, Instant)>,
    pub error: String,
    pub covers: HashMap<String, TextureHandle>,
    pub big_art: Option<(String, usize, TextureHandle)>,
    pub art_data: HashMap<String, image::RgbaImage>,
    pub ctx: Context,
    pub stored_volume: f32,
    pub focus: bool,
    pub studio: bool,
    tx: Sender<Event>,
    rx: Receiver<Event>,
    art_tx: Sender<(Track, Option<PathBuf>)>,
    requested: HashSet<String>,
    audio_id: u64,
    pub search_id: u64,
    words_id: u64,
    remote_id: u64,
    last_poll: Instant,
    pending_save: Option<Instant>,
    remote_pending: bool,
}
impl App {
    pub fn new(ctx: Context) -> Self {
        let (tx, rx) = mpsc::channel();
        let (art_tx, art_rx) = mpsc::channel::<(Track, Option<PathBuf>)>();
        let art_rx = std::sync::Arc::new(std::sync::Mutex::new(art_rx));
        for _ in 0..3 {
            let tx = tx.clone();
            let rx = art_rx.clone();
            let ctx = ctx.clone();
            thread::spawn(move || loop {
                let item = rx.lock().unwrap().recv();
                let Ok((t, custom)) = item else { break };
                if tx
                    .send(Event::Cover(t.key(), catalog::cover(&t, custom)))
                    .is_err()
                {
                    break;
                }
                ctx.request_repaint();
            });
        }
        let library = Library::read();
        crate::lang::set(library.english);
        let current = library.last.clone();
        let mut app = Self {
            solo: false,
            services: crate::services::Services::new(),
            presence: Default::default(),
            tray: crate::tray::Tray::new(ctx.clone()),
            export: Default::default(),
            library,
            page: Page::Home,
            dialog: None,
            name: String::new(),
            query: String::new(),
            results: vec![],
            searching: false,
            focus_search: false,
            queue: vec![],
            current: current.clone(),
            deck: Default::default(),
            busy: false,
            remote: None,
            lyrics: Default::default(),
            toast: None,
            error: String::new(),
            covers: HashMap::new(),
            big_art: None,
            art_data: HashMap::new(),
            ctx,
            stored_volume: 0.65,
            focus: false,
            studio: false,
            tx,
            rx,
            art_tx,
            requested: HashSet::new(),
            audio_id: 0,
            search_id: 0,
            words_id: 0,
            remote_id: 0,
            last_poll: Instant::now(),
            pending_save: None,
            remote_pending: false,
        };
        app.queue = app.tracks();
        app.deck.duration = current.duration as f64;
        app.request_cover(&current);
        app.load_lyrics();
        app
    }
    fn job(&self, f: impl FnOnce() -> Event + Send + 'static) {
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        thread::spawn(move || {
            let _ = tx.send(f());
            ctx.request_repaint()
        });
    }
    pub fn dirty(&mut self) {
        self.pending_save = Some(Instant::now());
        self.ctx.request_repaint_after(Duration::from_millis(400))
    }
    pub fn notify(&mut self, text: impl Into<String>) {
        self.toast = Some((text.into(), Instant::now()));
        self.ctx.request_repaint_after(Duration::from_secs(4))
    }
    pub fn go(&mut self, page: Page) {
        self.solo = false;
        self.page = page;
        self.studio = false;
        self.focus_search = page == Page::Search
    }
    pub fn tracks(&self) -> Vec<Track> {
        match self.page {
            Page::Home => {
                let mut tracks = self.library.recent.clone();
                for t in suggestions() {
                    if !tracks.iter().any(|x| x.same(&t)) {
                        tracks.push(t)
                    }
                }
                tracks
            }
            Page::Search => self.results.clone(),
            Page::Liked => self.library.liked.clone(),
            Page::Files => self.library.files.clone(),
            Page::Queue => self.queue.clone(),
            Page::Connect => vec![],
            Page::List(i) => self
                .library
                .lists
                .get(i)
                .map(|p| p.tracks.clone())
                .unwrap_or_default(),
        }
    }
    pub fn search(&mut self) {
        let q = self.query.trim().to_string();
        self.go(Page::Search);
        self.focus_search = false;
        self.search_id += 1;
        let id = self.search_id;
        self.results.clear();
        self.searching = !q.is_empty();
        if q.is_empty() {
            return;
        }
        let source = self.library.source;
        self.job(move || Event::Results(id, catalog::search(&q, source)));
    }
    pub fn liked(&self, t: &Track) -> bool {
        self.library.liked.iter().any(|x| x.same(t))
    }
    pub fn like(&mut self, t: Track) {
        if self.liked(&t) {
            self.library.liked.retain(|x| !x.same(&t))
        } else {
            self.library.liked.insert(0, t)
        }
        self.dirty()
    }
    pub fn request_cover(&mut self, t: &Track) {
        if self.requested.insert(t.key()) {
            let _ = self
                .art_tx
                .send((t.clone(), self.library.custom_art.get(&t.key()).cloned()));
        }
    }
    pub fn choose_cover(&mut self, reset: bool) {
        let key = self.current.key();
        if reset {
            self.library.custom_art.remove(&key);
        } else if let Some(file) = rfd::FileDialog::new()
            .add_filter(crate::lang::tr("Обложка"), &["png", "jpg", "jpeg", "webp"])
            .pick_file()
        {
            self.library.custom_art.insert(key.clone(), file);
        } else {
            return;
        }
        self.covers.remove(&key);
        self.art_data.remove(&key);
        self.requested.remove(&key);
        self.big_art = None;
        self.request_cover(&self.current.clone());
        self.dirty();
    }
    pub fn load_lyrics(&mut self) {
        self.words_id += 1;
        let id = self.words_id;
        self.lyrics = Lyrics {
            source: "Ищем текст…".into(),
            ..Default::default()
        };
        let t = self.current.clone();
        let custom = self.library.custom_text.get(&t.key()).cloned();
        self.job(move || {
            Event::Words(
                id,
                match custom.filter(|p| p.is_file()) {
                    Some(p) => Lyrics::file(&p),
                    None => catalog::lyrics(&t),
                },
            )
        });
    }
    pub fn import_lyrics(&mut self) {
        if let Some(p) = rfd::FileDialog::new()
            .add_filter(crate::lang::tr("Тексты"), &["lrc", "txt"])
            .pick_file()
        {
            self.words_id += 1;
            match Lyrics::file(&p) {
                Ok(l) => {
                    self.library.custom_text.insert(self.current.key(), p);
                    self.lyrics = l;
                    self.dirty()
                }
                Err(msg) => self.notify(msg),
            }
        }
    }
    pub fn files(&mut self, paths: Vec<PathBuf>) {
        let mut added = vec![];
        for p in paths {
            let ext = p
                .extension()
                .unwrap_or_default()
                .to_string_lossy()
                .to_lowercase();
            if !["mp3", "flac", "m4a", "wav", "ogg", "aac"].contains(&ext.as_str()) {
                continue;
            }
            let t = Track::local(p);
            if !self.library.files.iter().any(|x| x.same(&t)) {
                self.library.files.push(t.clone())
            }
            added.push(t)
        }
        if let Some(t) = added.first() {
            self.go(Page::Files);
            self.play(t.clone(), self.library.files.clone());
            self.dirty()
        }
    }
    pub fn file_dialog(&mut self) {
        if let Some(paths) = rfd::FileDialog::new()
            .add_filter(
                crate::lang::tr("Музыка"),
                &["mp3", "flac", "wav", "ogg", "m4a", "aac"],
            )
            .pick_files()
        {
            self.files(paths)
        }
    }
    pub fn play(&mut self, t: Track, queue: Vec<Track>) {
        self.disconnect();
        self.deck.stop();
        self.audio_id += 1;
        let id = self.audio_id;
        self.queue = queue;
        self.current = t.clone();
        self.deck.duration = t.duration as f64;
        self.busy = true;
        self.error.clear();
        self.request_cover(&t);
        self.load_lyrics();
        self.job(move || Event::Audio(id, catalog::audio(&t)))
    }
    pub fn playing(&self) -> bool {
        self.remote.as_ref().map(|r| r.playing).unwrap_or_else(|| {
            self.deck
                .sink
                .as_ref()
                .is_some_and(|s| !s.is_paused() && !s.empty())
        })
    }
    pub fn pos(&self) -> f64 {
        if let Some(r) = &self.remote {
            return (r.pos
                + if r.playing {
                    self.last_poll.elapsed().as_secs_f64()
                } else {
                    0.
                })
            .min(self.deck.duration);
        }
        self.deck
            .sink
            .as_ref()
            .map(|s| s.get_pos().as_secs_f64())
            .unwrap_or(0.)
    }
    pub fn toggle(&mut self) {
        if self.remote.is_some() {
            return self.session(Action::Toggle);
        }
        if self.busy {
            self.audio_id += 1;
            self.busy = false;
            return;
        }
        if let Some(s) = &self.deck.sink {
            if s.is_paused() {
                s.play()
            } else {
                s.pause()
            }
        } else {
            self.play(self.current.clone(), self.queue.clone())
        }
    }
    pub fn seek(&mut self, pos: f64) {
        let time = pos.clamp(0., self.deck.duration);
        if self.remote.is_some() {
            self.session(Action::Seek(time))
        } else if !self.deck.seek(time) {
            self.notify("Сначала запустите трек")
        }
    }
    pub fn step(&mut self, by: isize) {
        if self.remote.is_some() {
            return self.session(if by > 0 { Action::Next } else { Action::Prev });
        }
        let n = self.queue.len() as isize;
        if n == 0 {
            return;
        }
        let i = self
            .queue
            .iter()
            .position(|t| t.same(&self.current))
            .map(|i| i as isize)
            .unwrap_or(-1);
        let step = if self.library.shuffle && n > 1 {
            1 + std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .subsec_nanos() as isize
                % (n - 1)
        } else {
            by
        };
        self.play(
            self.queue[(i + step).rem_euclid(n) as usize].clone(),
            self.queue.clone(),
        )
    }
    pub fn volume(&mut self, v: f32) {
        self.library.volume = v.clamp(0., 1.);
        if let Some(s) = &self.deck.sink {
            s.set_volume(self.library.volume)
        }
        self.dirty()
    }
    pub fn session(&mut self, a: Action) {
        self.remote_id += 1;
        let id = self.remote_id;
        self.remote_pending = true;
        self.job(move || Event::Remote(id, session(a).ok()))
    }
    pub fn disconnect(&mut self) {
        self.remote_id += 1;
        self.remote_pending = false;
        if self.remote.take().is_some() {
            self.current = self.library.last.clone();
            self.deck.duration = self.current.duration as f64;
            self.load_lyrics()
        }
    }
    pub fn update(&mut self) {
        while let Ok(event) = self.rx.try_recv() {
            match event {
                Event::Results(id, result) if id == self.search_id => {
                    self.searching = false;
                    match result {
                        Ok(list) => self.results = list,
                        Err(msg) => self.notify(msg),
                    }
                }
                Event::Audio(id, result) if id == self.audio_id => {
                    self.busy = false;
                    match result.and_then(|path| self.deck.open(&path, self.library.volume)) {
                        Ok(()) => {
                            self.current.duration = self.deck.duration.round() as u64;
                            if self.current.source == "file" {
                                for t in &mut self.library.files {
                                    if t.same(&self.current) {
                                        t.duration = self.current.duration
                                    }
                                }
                            }
                            self.library.last = self.current.clone();
                            self.library.recent.retain(|x| !x.same(&self.current));
                            self.library.recent.insert(0, self.current.clone());
                            self.library.recent.truncate(30);
                            self.dirty()
                        }
                        Err(msg) => {
                            self.error = msg.clone();
                            self.notify(msg)
                        }
                    }
                }
                Event::Words(id, result) if id == self.words_id => {
                    self.lyrics = result.unwrap_or_else(|msg| Lyrics {
                        source: msg,
                        ..Default::default()
                    });
                }
                Event::Cover(key, Some(img)) => {
                    if self.covers.len() >= 40 {
                        let keep = self.current.key();
                        self.art_data.retain(|k, _| k == &keep);
                        self.covers.retain(|k, _| k == &keep);
                        self.requested = self.covers.keys().cloned().collect()
                    }
                    let tex = self.ctx.load_texture(
                        &key,
                        egui::ColorImage::from_rgba_unmultiplied([400, 400], img.as_raw()),
                        egui::TextureOptions::LINEAR,
                    );
                    self.art_data.insert(key.clone(), img);
                    self.covers.insert(key, tex);
                }
                Event::Remote(id, remote) if id == self.remote_id => {
                    self.remote_pending = false;
                    if let Some(r) = remote.filter(|r| !r.track.title.is_empty()) {
                        if !self.current.same(&r.track) {
                            self.audio_id += 1;
                            self.busy = false;
                            self.deck.stop();
                            self.current = r.track.clone();
                            self.deck.duration = r.track.duration as f64;
                            self.load_lyrics()
                        }
                        self.last_poll = Instant::now();
                        self.remote = Some(r)
                    } else {
                        self.disconnect();
                        self.notify("Запустите музыку в браузере или другом плеере")
                    }
                }
                _ => {}
            }
        }
        if self.remote.is_some()
            && !self.remote_pending
            && self.last_poll.elapsed() > Duration::from_millis(950)
        {
            self.session(Action::Read)
        }
        if self.deck.sink.as_ref().is_some_and(|s| s.empty()) {
            self.deck.stop();
            if self.library.repeat {
                self.toggle()
            } else {
                self.step(1)
            }
        }
        if self
            .pending_save
            .is_some_and(|i| i.elapsed() > Duration::from_millis(300))
        {
            self.pending_save = None;
            if self.library.save().is_err() {
                self.notify("Не удалось сохранить медиатеку")
            }
        }
        if self
            .toast
            .as_ref()
            .is_some_and(|(_, time)| time.elapsed().as_secs() >= 4)
        {
            self.toast = None
        }
        if self.playing() || self.busy || self.searching {
            self.ctx
                .request_repaint_after(Duration::from_millis(if self.tray.hidden {
                    250
                } else if self.playing() {
                    45
                } else {
                    100
                }))
        } else if self.remote.is_some() {
            self.ctx.request_repaint_after(Duration::from_secs(1))
        }
    }
}
impl Drop for App {
    fn drop(&mut self) {
        let _ = self.library.save();
    }
}
