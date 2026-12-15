use crate::{catalog, catalog::*, player::*};
use eframe::egui::{self, Context, TextureHandle};
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Page {
    Home,
    Search,
    Liked,
    Files,
    List(usize),
    Queue,
}
#[derive(serde::Serialize, serde::Deserialize)]
struct LocalSession {
    page: Page,
    solo: bool,
    studio: bool,
    query: String,
    results: Vec<Track>,
    queue: Vec<Track>,
    cursor: Option<usize>,
    shuffled: HashSet<usize>,
    current: Track,
    position: f64,
}
pub enum Dialog {
    Replace(Box<crate::ui::replace::Picker>),
    Network,
    Unavailable(Track, String),
    CacheReport,
    Create(Option<Track>),
    Rename(usize),
    Delete(usize),
    Add(Track),
    Lyrics,
    Import,
}
enum Event {
    Probe(Res<Vec<(String, String)>>),
    Cached(Track, Res<PathBuf>),
    Results(u64, Res<Vec<Track>>),
    Audio(u64, Res<PathBuf>),
    Words(u64, Res<Lyrics>),
    Cover(String, Option<image::RgbaImage>),
}
pub struct App {
    upcoming: Option<Upcoming>,
    automatic: bool,
    skipped: usize,
    pub updates: crate::updates::Updates,
    resume: f64,
    pub proxy_input: String,
    pub checking: bool,
    pub report: Vec<(String, String)>,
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
        network(library.proxy_port, library.fallback, library.direct);
        crate::lang::set(library.english);
        let current = library.last.clone();
        let mut app = Self {
            upcoming: None,
            automatic: false,
            skipped: 0,
            updates: Default::default(),
            resume: 0.,
            proxy_input: if library.proxy_port == 0 {
                String::new()
            } else {
                library.proxy_port.to_string()
            },
            checking: false,
            report: vec![],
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
        if let Some(session) = std::fs::read(data().join("session.json"))
            .ok()
            .and_then(|b| serde_json::from_slice::<LocalSession>(&b).ok())
        {
            app.page = match session.page {
                Page::List(n) if n >= app.library.lists.len() => Page::Liked,
                page => page,
            };
            app.studio = session.studio;
            app.solo = session.solo;
            app.query = session.query;
            app.results = session.results;
            app.queue = session.queue;
            app.cursor = session.cursor.filter(|&i| i < app.queue.len());
            app.shuffled = session
                .shuffled
                .into_iter()
                .filter(|&i| i < app.queue.len())
                .collect();
            app.current = session.current;
            app.resume = session.position.clamp(0., app.current.duration as f64);
        }
        let current = app.current.clone();
        app.deck.spectrum.eq.set(app.library.eq);
        app.deck.duration = current.duration as f64;
        app.request_cover(&current);
        app.load_lyrics();
        app
    }
    pub fn save_session(&self) {
        let state = LocalSession {
            page: self.page,
            solo: self.solo,
            studio: self.studio,
            query: self.query.clone(),
            results: self.results.clone(),
            queue: self.queue.clone(),
            cursor: self.cursor,
            shuffled: self.shuffled.clone(),
            current: self.current.clone(),
            position: self.pos(),
        };
        let folder = data();
        let temp = folder.join(format!("session-{}.tmp", std::process::id()));
        if let Ok(bytes) = serde_json::to_vec(&state) {
            if std::fs::write(&temp, bytes).is_ok() {
                let _ = std::fs::rename(temp, folder.join("session.json"));
            }
        }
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
        let fallback = self.library.fallback;
        self.job(move || {
            let result = catalog::search(&q, source);
            if fallback
                && matches!(source, 0 | 2 | 5)
                && result.as_ref().map_or(true, |v| v.is_empty())
                && !q.contains("://")
            {
                return Event::Results(id, catalog::search(&q, ALL));
            }
            Event::Results(id, result)
        });
    }
    pub fn check_network(&mut self) {
        if self.checking {
            return;
        }
        self.checking = true;
        self.report.clear();
        self.job(|| Event::Probe(catalog::probe()))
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
        self.refresh_lyrics(false)
    }
    pub fn refresh_lyrics(&mut self, refresh: bool) {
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
                    None => catalog::lyrics(&t, refresh),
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
    pub fn shuffle_play(&mut self) {
        let tracks = self.tracks();
        if let Some(index) = next_index(tracks.len(), None, 1, true, Some(&mut HashSet::new())) {
            self.library.shuffle = true;
            if self.library.repeat == Repeat::One {
                self.library.repeat = Repeat::Off;
            }
            self.select_queue(tracks, index);
            self.start(self.queue[index].clone());
            self.dirty();
        } else {
            self.notify("Список пуст")
        }
    }
    pub fn play(&mut self, t: Track, queue: Vec<Track>) {
        self.cursor = queue.iter().position(|item| item.same(&t));
        self.queue = queue;
        self.shuffled.clear();
        self.start(t)
    }
    pub fn start(&mut self, t: Track) {
        self.automatic = false;
        self.skipped = 0;
        self.resume = 0.;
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
        let prepared = self
            .upcoming
            .take()
            .filter(|p| p.track.same(&t) && quality == p.quality);
        self.job(move || {
            let result = prepared
                .and_then(|p| p.job.join().ok())
                .unwrap_or_else(|| catalog::download(&t, quality));
            Event::Audio(id, result)
        })
    }
    fn prepare_next(&mut self) {
        if self.upcoming.is_some()
            || self.current.source != "sp"
            || self.queue.len() < 2
            || self.library.repeat == Repeat::One
            || self.cache.is_some()
            || !self.playing()
            || self.pos() < 5.
        {
            return;
        }
        let Some(cursor) = self.cursor else { return };
        let mut seen = self.shuffled.clone();
        let Some(index) = next_index(
            self.queue.len(),
            Some(cursor),
            1,
            self.library.repeat == Repeat::All,
            self.library.shuffle.then_some(&mut seen),
        ) else {
            return;
        };
        let track = self.queue[index].clone();
        if track.source != "sp" {
            return;
        }
        let quality = self.library.quality;
        let next = track.clone();
        self.upcoming = Some(Upcoming {
            index,
            track,
            quality,
            job: thread::spawn(move || catalog::download(&next, quality)),
        });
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
            .unwrap_or(self.resume)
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
            let resume = self.resume;
            self.start(self.current.clone());
            self.resume = resume;
        }
    }
    pub fn seek(&mut self, pos: f64) {
        let time = pos.clamp(0., self.deck.duration);
        if self.deck.sink.is_none() && self.deck.duration > 0. {
            self.resume = time;
        } else if !self.deck.seek(time) {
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
            let index = self
                .upcoming
                .as_ref()
                .filter(|p| {
                    by == 1
                        && self.library.shuffle
                        && !self.shuffled.contains(&p.index)
                        && self.queue.get(p.index).is_some_and(|t| t.same(&p.track))
                })
                .map_or(index, |p| p.index);
            self.cursor = Some(index);
            let skipped = self.skipped;
            self.start(self.queue[index].clone());
            self.automatic = automatic;
            if automatic {
                self.skipped = skipped;
            }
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
        self.updates.poll(&self.ctx, self.library.auto_update);
        while let Ok(event) = self.rx.try_recv() {
            match event {
                Event::Probe(result) => {
                    self.checking = false;
                    self.report = result.unwrap_or_else(|e| vec![("Python".into(), e)]);
                }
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
                    let origin = result.as_ref().ok().map(|p| audio_origin(p));
                    match result
                        .and_then(|path| self.deck.open(&path, self.library.volume, self.resume))
                    {
                        Ok(()) => {
                            self.skipped = 0;
                            self.presence.invalidate();
                            self.resume = 0.;
                            if matches!(self.current.source.as_str(), "yt" | "sc" | "bc") {
                                if let Some(other) = origin.filter(|s| *s != self.current.origin())
                                {
                                    self.notify(format!(
                                        "{}: {other}",
                                        crate::lang::tr("Резервный источник")
                                    ))
                                }
                            }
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
                            if self.automatic
                                && self.current.source == "sp"
                                && self.skipped < 2
                                && self.library.repeat != Repeat::One
                                && self.queue.len() > self.skipped + 1
                                && (self.library.repeat == Repeat::All
                                    || if self.library.shuffle {
                                        self.shuffled.len() + 1 < self.queue.len()
                                    } else {
                                        self.cursor.is_some_and(|i| i + 1 < self.queue.len())
                                    })
                                && msg != "Нет устройства воспроизведения"
                            {
                                self.notify(format!(
                                    "{}: {}",
                                    crate::lang::tr("Пропущено"),
                                    self.current.title
                                ));
                                self.skipped += 1;
                                self.advance(1, true);
                                continue;
                            }
                            self.error = msg.clone();
                            if matches!(self.current.source.as_str(), "yt" | "sc" | "bc" | "sp")
                                && self.dialog.is_none()
                                && msg != "Нет устройства воспроизведения"
                            {
                                self.dialog = Some(Dialog::Unavailable(self.current.clone(), msg))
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
        self.prepare_next();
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
struct Upcoming {
    index: usize,
    track: Track,
    quality: u8,
    job: thread::JoinHandle<Res<PathBuf>>,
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
        self.save_session();
        let _ = self.library.save();
        self.updates.install();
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
        // Windows clock ticks can all be multiples of the playlist length.
        use std::hash::{BuildHasher, RandomState};
        let seed = RandomState::new().hash_one(n) as usize;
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
