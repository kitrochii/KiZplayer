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
}
pub enum Dialog {
    Replace(Box<crate::ui::replace::Picker>),
    Login(Track),
    CacheReport,
    Create(Option<Track>),
    Rename(usize),
    Delete(usize),
    Add(Track),
    Lyrics,
    Import,
}
enum Event {
    Cached(Track, Res<PathBuf>),
    Results(u64, Res<Vec<Track>>),
    Audio(u64, Res<PathBuf>),
    Words(u64, Res<Lyrics>),
    Cover(String, Option<image::RgbaImage>),
}
pub struct App {
    pub cache: Option<CacheJob>,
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
    pub cursor: Option<usize>,
    pub shuffled: HashSet<usize>,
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
    pending_save: Option<Instant>,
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
            cache: None,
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
            cursor: None,
            shuffled: HashSet::new(),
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
            pending_save: None,
        };
        app.queue = app.tracks();
        app.deck.spectrum.eq.set(app.library.eq);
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
    pub fn select_queue(&mut self, queue: Vec<Track>, index: usize) {
        self.queue = queue;
        self.cursor = Some(index);
        self.shuffled.clear();
    }
    pub fn play(&mut self, t: Track, queue: Vec<Track>) {
        self.cursor = queue.iter().position(|item| item.same(&t));
        self.queue = queue;
        self.shuffled.clear();
        self.start(t)
    }
    pub fn start(&mut self, t: Track) {
        self.deck.stop();
        self.audio_id += 1;
        let id = self.audio_id;
        self.current = t.clone();
        self.deck.duration = t.duration as f64;
        self.busy = true;
        self.error.clear();
        self.request_cover(&t);
        self.load_lyrics();
        let quality = self.library.quality;
        self.job(move || Event::Audio(id, catalog::download(&t, quality)))
    }
    pub fn playing(&self) -> bool {
        self.deck
            .sink
            .as_ref()
            .is_some_and(|s| !s.is_paused() && !s.empty())
    }
    pub fn pos(&self) -> f64 {
        self.deck
            .sink
            .as_ref()
            .map(|s| s.get_pos().as_secs_f64())
            .unwrap_or(0.)
    }
    pub fn toggle(&mut self) {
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
            self.start(self.current.clone())
        }
    }
    pub fn seek(&mut self, pos: f64) {
        let time = pos.clamp(0., self.deck.duration);
        if !self.deck.seek(time) {
            self.notify("Сначала запустите трек")
        }
    }
    pub fn step(&mut self, by: isize) {
        self.advance(by, false)
    }
    fn advance(&mut self, by: isize, automatic: bool) {
        if automatic && self.library.repeat == Repeat::One {
            self.start(self.current.clone());
            return;
        }
        let cursor = self
            .cursor
            .or_else(|| self.queue.iter().position(|t| t.same(&self.current)));
        let shuffle = self.library.shuffle.then_some(&mut self.shuffled);
        if let Some(index) = next_index(
            self.queue.len(),
            cursor,
            by,
            !automatic || self.library.repeat == Repeat::All,
            shuffle,
        ) {
            self.cursor = Some(index);
            self.start(self.queue[index].clone())
        } else {
            self.shuffled.clear()
        }
    }
    pub fn volume(&mut self, v: f32) {
        self.library.volume = v.clamp(0., 1.);
        if let Some(s) = &self.deck.sink {
            s.set_volume(self.library.volume)
        }
        self.dirty()
    }
    pub fn cache_tracks(&mut self, tracks: Vec<Track>) {
        if self.cache.is_some() || tracks.is_empty() {
            return;
        }
        self.cache = Some(CacheJob {
            total: tracks.len(),
            pending: tracks.into(),
            failed: vec![],
            quality: self.library.quality,
            cancel: false,
            finished: false,
        });
        self.cache_next();
    }
    fn cache_next(&mut self) {
        let Some(job) = &mut self.cache else { return };
        if !job.cancel {
            if let Some(t) = job.pending.pop_front() {
                let quality = job.quality;
                self.job(move || {
                    let result = catalog::download(&t, quality);
                    Event::Cached(t, result)
                });
                return;
            }
        }
        if !job.failed.is_empty() {
            job.finished = true;
            if self.dialog.is_none() {
                self.dialog = Some(Dialog::CacheReport)
            }
            return;
        }
        let msg = if job.cancel {
            "Кэширование остановлено"
        } else {
            "Плейлист в кэше"
        };
        self.cache = None;
        self.notify(msg)
    }
    pub fn update(&mut self) {
        while let Ok(event) = self.rx.try_recv() {
            match event {
                Event::Cached(t, result) => {
                    if let (Some(job), Err(reason)) = (&mut self.cache, result) {
                        job.failed.push((t, reason))
                    }
                    self.cache_next()
                }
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
                            if msg == "YouTube требует входа для этой записи."
                                && self.dialog.is_none()
                            {
                                self.dialog = Some(Dialog::Login(self.current.clone()))
                            } else {
                                self.notify(msg)
                            }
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
                _ => {}
            }
        }
        if self.deck.sink.as_ref().is_some_and(|s| s.empty()) {
            self.deck.stop();
            self.advance(1, true)
        }
        if self
            .pending_save
            .is_some_and(|i| i.elapsed() > Duration::from_millis(300))
        {
            self.pending_save = None;
            if self.library.save().is_err() {
                self.notify("Не удалось сохранить медиатеку")
            } else {
                self.services.library_saved(&self.library);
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
        }
    }
}
pub struct CacheJob {
    pub finished: bool,
    pub total: usize,
    pub pending: std::collections::VecDeque<Track>,
    pub failed: Vec<(Track, String)>,
    quality: u8,
    pub cancel: bool,
}
impl Drop for App {
    fn drop(&mut self) {
        let _ = self.library.save();
    }
}

fn next_index(
    n: usize,
    current: Option<usize>,
    by: isize,
    wrap: bool,
    shuffled: Option<&mut HashSet<usize>>,
) -> Option<usize> {
    if n == 0 {
        return None;
    }
    if let Some(seen) = shuffled {
        if let Some(i) = current {
            seen.insert(i);
        }
        if seen.len() >= n {
            if !wrap {
                return None;
            }
            seen.clear();
            if n > 1 {
                if let Some(i) = current {
                    seen.insert(i);
                }
            }
        }
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .subsec_nanos() as usize;
        return (0..n)
            .filter(|i| !seen.contains(i))
            .nth(seed % (n - seen.len()));
    }
    let target = current.map(|i| i as isize).unwrap_or(-1) + by;
    if !wrap && target >= n as isize {
        return None;
    }
    Some(target.rem_euclid(n as isize) as usize)
}
#[test]
fn playlist_boundaries() {
    assert_eq!(next_index(2, Some(1), 1, false, None), None);
    assert_eq!(next_index(2, Some(1), 1, true, None), Some(0));
    let mut seen = HashSet::new();
    let mut i = Some(0);
    for _ in 1..5 {
        i = next_index(5, i, 1, false, Some(&mut seen));
        assert!(!seen.contains(&i.unwrap()));
    }
    assert_eq!(next_index(5, i, 1, false, Some(&mut seen)), None);
    assert_ne!(next_index(5, i, 1, true, Some(&mut seen)), i);
    let old: Library = serde_json::from_str(r#"{"repeat":true}"#).unwrap();
    assert_eq!(old.repeat, Repeat::One);
}
