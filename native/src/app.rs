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
    #[serde(default)]
    history: ShuffleHistory,
    current: Track,
    position: f64,
}
pub enum Dialog {
    Accounts,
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
#[derive(Default)]
pub struct LyricFinder {
    pub title: String,
    pub artist: String,
    pub results: Vec<LyricChoice>,
    pub status: String,
    pub pending: bool,
}
enum Event {
    SavedRecordings(Vec<(String, String)>),
    Choices(u64, Res<Vec<LyricChoice>>),
    Probe(Res<Vec<(String, String)>>),
    Cached(Track, Res<PathBuf>),
    Results(u64, Res<Vec<Track>>),
    EarlyResults(u64, Vec<Track>),
    Audio(u64, Res<PathBuf>),
    Words(u64, bool, Res<Lyrics>),
    Cover(String, Option<image::RgbaImage>),
}
pub struct App {
    upcoming: Option<Upcoming>,
    automatic: bool,
    skipped: usize,
    idle_since: Option<Instant>,
    pub updates: crate::updates::Updates,
    resume: f64,
    pub proxy_input: String,
    pub checking: bool,
    pub report: Vec<(String, String)>,
    pub cache: Option<CacheJob>,
    pub solo: bool,
    pub narrow_cover: bool,
    pub zoom_pending: bool,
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
    replacement_seed: Option<Track>,
    pub deck: Deck,
    pub busy: bool,
    pub cursor: Option<usize>,
    pub shuffled: HashSet<usize>,
    history: ShuffleHistory,
    pub lyrics: Lyrics,
    pub finder: LyricFinder,
    finder_id: u64,
    pub toast: Option<(String, Instant)>,
    pub error: String,
    pub covers: HashMap<String, TextureHandle>,
    pub big_art: Option<(String, usize, TextureHandle)>,
    pub art_data: HashMap<String, image::RgbaImage>,
    pub ctx: Context,
    pub stored_volume: f32,
    pub focus: bool,
    pub studio: bool,
    pub studio_tab: usize,
    pub preset_name: Option<String>,
    pub lyric_tint: Option<(String, egui::Color32, egui::Color32)>,
    tx: Sender<Event>,
    rx: Receiver<Event>,
    art_tx: Sender<(Track, Option<PathBuf>)>,
    requested: HashSet<String>,
    failed_art: HashMap<String, Instant>,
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
            idle_since: None,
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
            narrow_cover: false,
            zoom_pending: true,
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
            replacement_seed: None,
            deck: Default::default(),
            busy: false,
            cursor: None,
            shuffled: HashSet::new(),
            history: Default::default(),
            lyrics: Default::default(),
            finder: Default::default(),
            finder_id: 0,
            toast: None,
            error: String::new(),
            covers: HashMap::new(),
            big_art: None,
            art_data: HashMap::new(),
            ctx,
            stored_volume: 0.65,
            focus: false,
            studio: false,
            studio_tab: 0,
            preset_name: None,
            lyric_tint: None,
            tx,
            rx,
            art_tx,
            requested: HashSet::new(),
            failed_art: HashMap::new(),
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
            app.history = session.history;
            app.history.back.retain(|&i| i < app.queue.len());
            app.history.forward.retain(|&i| i < app.queue.len());
            app.shuffled = session
                .shuffled
                .into_iter()
                .filter(|&i| i < app.queue.len())
                .collect();
            app.current = app
                .cursor
                .and_then(|i| app.queue.get(i))
                .map(|raw| app.library.selected(raw).clone())
                .unwrap_or_else(|| session.current.clone());
            if app.current.same(&session.current) {
                app.current = session.current;
                app.resume = session.position.clamp(0., app.current.duration as f64);
            }
        }
        let current = app.current.clone();
        if app.library.recordings.is_empty() {
            let keys: Vec<_> = app
                .library
                .liked
                .iter()
                .chain(app.library.lists.iter().flat_map(|l| &l.tracks))
                .filter(|t| matches!(t.source.as_str(), "sp" | "yt" | "bc" | "sc"))
                .map(Track::key)
                .collect();
            if !keys.is_empty() {
                app.job(move || Event::SavedRecordings(catalog::saved_recordings(keys)));
            }
        }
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
            history: self.history.clone(),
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
    pub fn save_choice(&mut self) {
        self.pending_save = None;
        if self.library.save().is_err() {
            self.notify("Не удалось сохранить медиатеку");
            self.dirty();
        } else {
            self.services.library_saved(&self.library);
        }
    }
    pub fn original(&self) -> &Track {
        self.cursor
            .and_then(|i| self.queue.get(i))
            .filter(|t| self.library.selected(t).same(&self.current))
            .unwrap_or(&self.current)
    }
    pub fn replacement_query(&self) -> &Track {
        self.replacement_seed
            .as_ref()
            .unwrap_or_else(|| self.original())
    }
    pub fn start_replacement(&mut self, track: Track, source: Track) {
        let seed = self.replacement_seed.take().unwrap_or(source);
        self.start_exact(track);
        self.replacement_seed = Some(seed);
    }
    pub fn notify(&mut self, text: impl Into<String>) {
        self.toast = Some((text.into(), Instant::now()));
        self.ctx.request_repaint_after(Duration::from_secs(4))
    }
    pub fn go(&mut self, page: Page) {
        self.narrow_cover = false;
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
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        self.job(move || {
            let early = |rows| {
                let _ = tx.send(Event::EarlyResults(id, rows));
                ctx.request_repaint();
            };
            let text = !q.contains("://") && !q.starts_with("spotify:");
            if source == ALL && text {
                return Event::Results(id, catalog::combined(&q, "", early));
            }
            let result = catalog::search(&q, source);
            if fallback
                && matches!(source, 0 | 2 | 5)
                && result.as_ref().map_or(true, |v| v.is_empty())
                && text
            {
                let exclude = match source {
                    0 => "yt",
                    2 => "sc",
                    _ => "bc",
                };
                let other = catalog::combined(&q, exclude, early);
                if other.as_ref().is_ok_and(|v| !v.is_empty()) || result.is_ok() {
                    return Event::Results(id, other);
                }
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
        self.library
            .liked
            .iter()
            .any(|x| x.same(t) || self.library.selected(x).same(t))
    }
    pub fn like(&mut self, t: Track) {
        if self.liked(&t) {
            let choices = &self.library.replacements;
            let local = &self.library.local_choices;
            self.library.liked.retain(|x| {
                !x.same(&t)
                    && !local
                        .get(&x.key())
                        .or_else(|| choices.get(&x.key()))
                        .is_some_and(|v| v.same(&t))
            })
        } else {
            self.library.liked.insert(0, t)
        }
        self.dirty()
    }
    pub fn request_cover(&mut self, t: &Track) {
        if let Some(at) = self.failed_art.get(&t.key()) {
            if at.elapsed() < Duration::from_secs(60) {
                return;
            }
            self.failed_art.remove(&t.key());
        }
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
        self.lyric_tint = None;
        self.requested.remove(&key);
        self.failed_art.remove(&key);
        self.big_art = None;
        self.request_cover(&self.current.clone());
        self.dirty();
    }
    pub fn load_lyrics(&mut self) {
        self.finder_id += 1;
        self.finder = LyricFinder {
            title: self.current.title.clone(),
            ..Default::default()
        };
        self.refresh_lyrics(false)
    }
    pub fn find_words(&mut self) {
        let title = self.finder.title.trim().to_owned();
        if title.is_empty() || self.finder.pending {
            return;
        }
        let artist = self.finder.artist.trim().to_owned();
        let duration = self.current.duration;
        self.finder.pending = true;
        self.finder.status = "Ищем текст…".into();
        self.finder.results.clear();
        self.finder_id += 1;
        let id = self.finder_id;
        self.job(move || Event::Choices(id, catalog::lyric_search(&title, &artist, duration)));
    }
    pub fn select_words(&mut self, index: usize) {
        let choice = &self.finder.results[index];
        let path = data().join(format!("selected-{:016x}.lrc", {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            self.current.key().hash(&mut h);
            h.finish()
        }));
        if std::fs::write(&path, &choice.text).is_err() {
            self.finder.status = "Ошибка кэша".into();
            return;
        }
        self.words_id += 1;
        self.lyrics = Lyrics::parse(&choice.text, "LRCLIB");
        self.library.custom_text.insert(self.current.key(), path);
        self.finder.results.clear();
        self.finder.status.clear();
        self.dirty();
    }
    pub fn refresh_lyrics(&mut self, refresh: bool) {
        self.words_id += 1;
        let id = self.words_id;
        if refresh {
            self.finder_id += 1;
            self.finder.results.clear();
            self.finder.pending = true;
            self.finder.status = "Ищем текст…".into();
        } else {
            self.lyrics = Lyrics {
                source: "Ищем текст…".into(),
                ..Default::default()
            };
        }
        let t = self.current.clone();
        let custom = self.library.custom_text.get(&t.key()).cloned();
        self.job(move || {
            Event::Words(
                id,
                refresh,
                match custom.filter(|p| !refresh && p.is_file()) {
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
            match Lyrics::file(&p) {
                Ok(l) => {
                    self.words_id += 1;
                    self.finder_id += 1;
                    self.finder.pending = false;
                    self.finder.status.clear();
                    self.finder.results.clear();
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
    pub fn reset_shuffle(&mut self) {
        self.history = Default::default();
        self.shuffled.clear();
        self.upcoming = None;
    }
    pub fn select_queue(&mut self, queue: Vec<Track>, index: usize) {
        let same_queue = self.library.shuffle
            && self.queue.len() == queue.len()
            && self.queue.iter().zip(&queue).all(|(a, b)| a.same(b));
        if same_queue {
            if self.cursor != Some(index) {
                self.history.forward.clear();
                self.history
                    .visit(self.cursor, 1, !self.busy && self.error.is_empty());
                self.shuffled.extend(self.cursor);
                self.shuffled.remove(&index);
                self.upcoming = None;
            }
        } else {
            self.reset_shuffle();
        }
        self.queue = queue;
        self.cursor = Some(index);
    }
    pub fn shuffle_play(&mut self) {
        let tracks = self.tracks();
        if let Some(index) = next_index(tracks.len(), None, 1, true, Some(&mut HashSet::new())) {
            self.library.shuffle = true;
            self.reset_shuffle();
            self.cursor = None;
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
        self.reset_shuffle();
        self.start(t)
    }
    pub fn start(&mut self, t: Track) {
        let selected = self.library.selected(&t).clone();
        self.start_exact(selected)
    }
    pub fn start_exact(&mut self, t: Track) {
        if !self.current.same(&t) {
            self.replacement_seed = None;
        }
        self.idle_since = None;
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
        let recording = self.library.recording(&t);
        let prepared = self.upcoming.take().filter(|p| {
            p.track.same(&t) && p.settings == PreloadSettings::new(&self.library, &recording)
        });
        self.job(move || {
            let result = prepared
                .and_then(|p| p.job.join().ok()?.ok())
                .filter(|path| path.metadata().is_ok_and(|m| m.is_file() && m.len() > 0))
                .map(Ok)
                .unwrap_or_else(|| catalog::download(&t, quality, &recording));
            Event::Audio(id, result)
        })
    }
    fn prepare_next(&mut self) {
        if self.upcoming.is_some()
            || !matches!(self.current.source.as_str(), "sp" | "yt" | "sc" | "bc")
            || self.queue.len() < 2
            || self.library.repeat == Repeat::One
            || self.cache.is_some()
            || !self.playing()
            || self.pos() < 2.
        {
            return;
        }
        let Some(cursor) = self.cursor else { return };
        let mut seen = self.shuffled.clone();
        let replay = self
            .library
            .shuffle
            .then(|| self.history.forward.last().copied())
            .flatten();
        let Some(index) = replay.or_else(|| {
            next_index(
                self.queue.len(),
                Some(cursor),
                1,
                self.library.repeat == Repeat::All,
                self.library.shuffle.then_some(&mut seen),
            )
        }) else {
            return;
        };
        let track = self.library.selected(&self.queue[index]).clone();
        if !matches!(track.source.as_str(), "sp" | "yt" | "sc" | "bc") {
            return;
        }
        let quality = self.library.quality;
        let next = track.clone();
        let recording = self.library.recording(&next);
        self.upcoming = Some(Upcoming {
            index,
            track,
            settings: PreloadSettings::new(&self.library, &recording),
            job: thread::spawn(move || catalog::download(&next, quality, &recording)),
        });
    }
    pub fn playing(&self) -> bool {
        if let Some(tab) = &self.deck.tab {
            return tab.playing;
        }
        self.deck
            .sink
            .as_ref()
            .is_some_and(|s| !s.is_paused() && !s.empty())
    }
    pub fn pos(&self) -> f64 {
        if let Some(tab) = &self.deck.tab {
            return tab.pos;
        }
        self.deck
            .sink
            .as_ref()
            .map(|s| s.get_pos().as_secs_f64())
            .unwrap_or(self.resume)
    }
    pub fn toggle(&mut self) {
        if self.deck.preview_key().is_some() {
            self.deck.end_preview();
            return;
        }
        if self.busy {
            self.deck.tab = None;
            self.audio_id += 1;
            self.busy = false;
            return;
        }
        if let Some(tab) = &mut self.deck.tab {
            tab.toggle();
        } else if let Some(s) = &self.deck.sink {
            if s.is_paused() {
                s.play()
            } else {
                s.pause()
            }
        } else {
            let selected = self
                .cursor
                .and_then(|i| self.queue.get(i))
                .map(|raw| self.library.selected(raw))
                .unwrap_or(&self.current)
                .clone();
            let resume = if selected.same(&self.current) {
                self.resume
            } else {
                0.
            };
            self.start_exact(selected);
            self.resume = resume;
        }
    }
    pub fn seek(&mut self, pos: f64) {
        let time = pos.clamp(0., self.deck.duration);
        if let Some(tab) = &mut self.deck.tab {
            tab.seek(time);
        } else if self.deck.sink.is_none() && self.deck.duration > 0. {
            self.resume = time;
        } else if !self.deck.seek(time) {
            self.notify("Сначала запустите трек")
        } else {
            self.presence.invalidate();
        }
    }
    pub fn step(&mut self, by: isize) {
        self.advance(by, false)
    }
    fn advance(&mut self, by: isize, automatic: bool) {
        self.advance_from(by, automatic, self.error.is_empty() && !self.busy)
    }
    fn advance_from(&mut self, by: isize, automatic: bool, played: bool) {
        if automatic && self.library.repeat == Repeat::One {
            self.start_exact(self.current.clone());
            return;
        }
        let cursor = self
            .cursor
            .or_else(|| self.queue.iter().position(|t| t.same(&self.current)));
        let random = self.library.shuffle;
        let visited = if random {
            self.history.visit(cursor, by, played)
        } else {
            None
        };
        let shuffle = (random && by > 0).then_some(&mut self.shuffled);
        if let Some(index) = visited.or_else(|| {
            next_index(
                self.queue.len(),
                cursor,
                by,
                !automatic || self.library.repeat == Repeat::All,
                shuffle,
            )
        }) {
            let index = self
                .upcoming
                .as_ref()
                .filter(|p| {
                    visited.is_none()
                        && by == 1
                        && self.library.shuffle
                        && !self.shuffled.contains(&p.index)
                        && self
                            .queue
                            .get(p.index)
                            .is_some_and(|t| self.library.selected(t).same(&p.track))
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
        if v <= 0. && self.library.volume > 0. {
            self.stored_volume = self.library.volume;
        }
        self.library.volume = (v.clamp(0., 1.) * 100.).round() / 100.;
        if let Some(tab) = &mut self.deck.tab {
            tab.volume(self.library.volume);
        }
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
            pending: tracks
                .iter()
                .map(|t| self.library.selected(t).clone())
                .collect(),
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
                let recording = self.library.recording(&t);
                self.job(move || {
                    let result = catalog::download(&t, quality, &recording);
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
    pub fn browser_play(&mut self) -> bool {
        let Some(url) = crate::browser::target(&self.current) else {
            return false;
        };
        let pos = self.pos();
        let Ok(tab) = crate::browser::Tab::open(self.ctx.clone(), url, pos, self.library.volume)
        else {
            self.notify("Не удалось запустить связь с браузером");
            return false;
        };
        self.audio_id += 1;
        self.deck.stop();
        self.deck.tab = Some(tab);
        self.busy = true;
        self.error.clear();
        true
    }
    fn poll_tab(&mut self) {
        use crate::browser::Status;
        let Some(tab) = &mut self.deck.tab else {
            return;
        };
        match tab.poll(&self.ctx, &mut self.deck.duration) {
            Status::Active => {
                if self.busy && tab.connected {
                    self.busy = false;
                    self.resume = 0.;
                    self.presence.invalidate();
                    if !tab.playing {
                        self.notify("Если звук не начался, нажмите ▶ во вкладке сайта");
                    }
                }
            }
            Status::Ended => {
                self.busy = false;
                self.deck.stop();
                self.advance(1, true);
            }
            Status::Lost => {
                let connected = tab.connected;
                let attached = tab.attached;
                self.resume = tab.pos;
                self.busy = false;
                self.deck.stop();
                if !attached {
                    self.library.browser_fallback = false;
                    self.dirty();
                }
                self.notify(if connected {
                    "Связь с вкладкой прервана"
                } else if attached {
                    "Сайт не начал воспроизведение. Проверьте вход и нажмите ▶ во вкладке."
                } else {
                    "Нет связи с расширением KiZplayer"
                });
            }
        }
    }
    fn can_skip(&self) -> bool {
        self.library.repeat != Repeat::One
            && self.skipped < 2
            && self.queue.len() > self.skipped + 1
            && self.cursor.is_some_and(|i| {
                i < self.queue.len()
                    && (self.library.repeat == Repeat::All
                        || if self.library.shuffle {
                            !self.history.forward.is_empty()
                                || self.shuffled.len() + 1 < self.queue.len()
                        } else {
                            i + 1 < self.queue.len()
                        })
            })
    }
    pub fn skip_seconds(&self) -> Option<u64> {
        self.idle_since
            .map(|since| 30u64.saturating_sub(since.elapsed().as_secs()))
    }
    fn check_idle(&mut self) {
        let waiting = match &self.dialog {
            Some(Dialog::Unavailable(t, _)) => t.same(&self.current),
            None => self.busy && self.deck.tab.is_none(),
            _ => false,
        };
        if !waiting || !self.can_skip() || self.deck.sink.is_some() {
            self.idle_since = None;
            return;
        }
        let active = self.ctx.input(|i| {
            i.pointer.any_down()
                || i.events.iter().any(|e| {
                    matches!(
                        e,
                        egui::Event::PointerMoved(_)
                            | egui::Event::PointerButton { .. }
                            | egui::Event::MouseWheel { .. }
                            | egui::Event::Key { .. }
                            | egui::Event::Text(_)
                    )
                })
        });
        if active || self.idle_since.is_none() {
            self.idle_since = Some(Instant::now());
        }
        if self.skip_seconds() == Some(0) {
            self.dialog = None;
            self.skip_failed();
        } else {
            self.ctx.request_repaint_after(Duration::from_secs(1));
        }
    }
    fn skip_failed(&mut self) {
        self.notify(format!(
            "{}: {}",
            crate::lang::tr("Пропущено"),
            self.current.title
        ));
        self.skipped += 1;
        self.advance_from(1, true, false);
    }
    pub fn update(&mut self) {
        self.poll_tab();
        if matches!(self.dialog, Some(Dialog::Replace(_))) {
            self.deck.poll_preview(self.library.volume);
            if self.deck.preview_key().is_some() {
                self.ctx.request_repaint_after(Duration::from_millis(80));
            }
        } else {
            self.deck.end_preview();
        }
        self.updates.poll(&self.ctx, self.library.auto_update);
        while let Ok(event) = self.rx.try_recv() {
            match event {
                Event::SavedRecordings(rows) => {
                    if !rows.is_empty() {
                        for (k, v) in rows {
                            self.library.recordings.entry(k).or_insert(v);
                        }
                        self.dirty();
                    }
                }
                Event::Probe(result) => {
                    self.checking = false;
                    self.report = result.unwrap_or_else(|e| vec![("Python".into(), e)]);
                }
                Event::Cached(t, result) => {
                    if let Ok(path) = &result {
                        if self.library.remember_audio(&t, path) {
                            self.dirty();
                        }
                    }
                    if let (Some(job), Err(reason)) = (&mut self.cache, result) {
                        job.failed.push((t, reason))
                    }
                    self.cache_next()
                }
                Event::EarlyResults(id, rows) if id == self.search_id && self.searching => {
                    self.results = rows;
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
                    let file = result.as_ref().ok().cloned();
                    let origin = file.as_deref().map(audio_origin);
                    match result
                        .and_then(|path| self.deck.open(&path, self.library.volume, self.resume))
                    {
                        Ok(()) => {
                            if let Some(path) = file {
                                self.library.remember_audio(&self.current, &path);
                            }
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
                            let need_duration = matches!(
                                self.current.source.as_str(),
                                "sp" | "yt" | "sc" | "bc" | "file" | "au"
                            ) && (self.current.duration == 0
                                || self
                                    .current
                                    .duration
                                    .abs_diff(self.deck.duration.round() as u64)
                                    > 3);
                            self.current.duration = self.deck.duration.round() as u64;
                            if need_duration && self.current.duration > 0 && !self.finder.pending {
                                self.refresh_lyrics(false);
                            }
                            if self.current.source == "file" {
                                for t in &mut self.library.files {
                                    if t.same(&self.current) {
                                        t.duration = self.current.duration
                                    }
                                }
                            }
                            self.library.last = self.current.clone();
                            let original = self.original().clone();
                            self.library
                                .recent
                                .retain(|x| !x.same(&original) && !x.same(&self.current));
                            self.library.recent.insert(0, original);
                            self.library.recent.truncate(30);
                            self.dirty()
                        }
                        Err(msg) => {
                            if self.library.browser_fallback
                                && msg != "Нет устройства воспроизведения"
                                && self.current.cached().is_none()
                                && self.browser_play()
                            {
                                continue;
                            }
                            if self.automatic
                                && matches!(self.current.source.as_str(), "sp" | "yt" | "sc" | "bc")
                                && self.can_skip()
                                && ![
                                    explanation("disk"),
                                    explanation("proxy"),
                                    explanation("ffmpeg"),
                                    explanation("dns"),
                                    explanation("tls"),
                                    explanation("tls-reset"),
                                    explanation("tls-protocol"),
                                    explanation("tls-date"),
                                    explanation("tls-host"),
                                    explanation("tls-trust"),
                                ]
                                .contains(&msg.as_str())
                                && msg != "Нет устройства воспроизведения"
                            {
                                self.skip_failed();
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
                Event::Choices(id, result) if id == self.finder_id => {
                    self.finder.pending = false;
                    match result {
                        Ok(rows) => {
                            self.finder.status = if rows.is_empty() {
                                "Нет результатов".into()
                            } else {
                                String::new()
                            };
                            self.finder.results = rows;
                        }
                        Err(msg) => self.finder.status = msg,
                    }
                }
                Event::Words(id, true, result) if id == self.words_id => {
                    self.finder.pending = false;
                    self.finder.status.clear();
                    match result {
                        Ok(words)
                            if !words.lines.is_empty() && words.lines != self.lyrics.lines =>
                        {
                            self.lyrics = words;
                            self.library.custom_text.remove(&self.current.key());
                            self.dirty();
                        }
                        other => {
                            let msg = other
                                .err()
                                .unwrap_or_else(|| "Другой текст не найден".into());
                            self.finder.status = msg.clone();
                            self.notify(msg);
                        }
                    }
                }
                Event::Words(id, false, result) if id == self.words_id => {
                    self.lyrics = result.unwrap_or_else(|msg| Lyrics {
                        source: msg,
                        ..Default::default()
                    });
                }
                Event::Cover(key, None) if key.starts_with("sc:") => {
                    self.requested.remove(&key);
                    self.failed_art
                        .retain(|_, at| at.elapsed() < Duration::from_secs(60));
                    self.failed_art.insert(key, Instant::now());
                }
                Event::Cover(key, Some(img)) => {
                    if key == self.current.key() && self.library.discord {
                        self.presence.cover_ready(&self.current);
                    }
                    if self.lyric_tint.as_ref().is_some_and(|(k, _, _)| k == &key) {
                        self.lyric_tint = None;
                    }
                    if self.covers.len() >= 40 {
                        let keep = self.current.key();
                        // Keep in-flight requests marked while evicting decoded images.
                        self.requested
                            .retain(|k| k == &keep || !self.covers.contains_key(k));
                        self.art_data.retain(|k, _| k == &keep);
                        self.covers.retain(|k, _| k == &keep);
                    }
                    let thumb = image::imageops::thumbnail(&img, 80, 80);
                    let tex = self.ctx.load_texture(
                        &key,
                        egui::ColorImage::from_rgba_unmultiplied([80, 80], thumb.as_raw()),
                        egui::TextureOptions::LINEAR,
                    );
                    self.art_data.insert(key.clone(), img);
                    self.covers.insert(key, tex);
                }
                _ => {}
            }
        }
        self.check_idle();
        self.prepare_next();
        if self.deck.sink.as_ref().is_some_and(|s| s.empty()) {
            self.deck.stop();
            self.advance(1, true)
        }
        if let Some(changed) = self.pending_save {
            let remaining = Duration::from_millis(300).saturating_sub(changed.elapsed());
            if remaining.is_zero() {
                self.pending_save = None;
                if self.library.save().is_err() {
                    self.notify("Не удалось сохранить медиатеку")
                } else {
                    self.services.library_saved(&self.library);
                }
            } else {
                // Early frames (e.g. cover loads) can consume a delayed repaint.
                self.ctx.request_repaint_after(remaining);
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
#[derive(PartialEq, Debug)]
struct PreloadSettings {
    quality: u8,
    recording: String,
    proxy: u16,
    direct: bool,
    fallback: bool,
}
impl PreloadSettings {
    fn new(l: &Library, recording: &str) -> Self {
        Self {
            quality: l.quality,
            recording: recording.into(),
            proxy: l.proxy_port,
            direct: l.direct,
            fallback: l.fallback,
        }
    }
}
struct Upcoming {
    index: usize,
    track: Track,
    settings: PreloadSettings,
    job: thread::JoinHandle<Res<PathBuf>>,
}
#[test]
fn preload_identity_includes_recording_and_network() {
    let mut l = Library::default();
    let first = PreloadSettings::new(&l, "sc:1");
    assert_ne!(first, PreloadSettings::new(&l, "sc:2"));
    l.direct = true;
    assert_ne!(first, PreloadSettings::new(&l, "sc:1"));
    l.direct = false;
    l.proxy_port = 8080;
    assert_ne!(first, PreloadSettings::new(&l, "sc:1"));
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
        #[cfg(not(windows))]
        if self.updates.restart {
            if let Some(image) = std::env::var_os("APPIMAGE") {
                let _ = std::process::Command::new(image).spawn();
            }
        }
    }
}

#[derive(Default, Clone, serde::Serialize, serde::Deserialize)]
struct ShuffleHistory {
    back: Vec<usize>,
    forward: Vec<usize>,
}

impl ShuffleHistory {
    fn visit(&mut self, current: Option<usize>, by: isize, played: bool) -> Option<usize> {
        let (from, to) = if by < 0 {
            (&mut self.back, &mut self.forward)
        } else {
            (&mut self.forward, &mut self.back)
        };
        // A stopped queue may still have the final row at the top of history.
        if current.is_some() && from.last().copied() == current {
            from.pop();
        }
        let previous = from.pop();
        if let Some(i) = current.filter(|_| played) {
            if to.last() != Some(&i) {
                if to.len() >= 512 {
                    to.remove(0);
                }
                to.push(i);
            }
        }
        previous
    }
}

#[test]
fn shuffle_retraces_played_rows_in_both_directions() {
    let mut history = ShuffleHistory::default();
    assert_eq!(history.visit(Some(3), 1, true), None);
    assert_eq!(history.visit(Some(8), 1, false), None);
    assert_eq!(history.visit(Some(5), 1, true), None);
    assert_eq!(history.visit(Some(1), -1, true), Some(5));
    let mut history: ShuffleHistory =
        serde_json::from_slice(&serde_json::to_vec(&history).unwrap()).unwrap();
    assert_eq!(history.visit(Some(5), -1, true), Some(3));
    assert_eq!(history.visit(Some(3), 1, true), Some(5));
    assert_eq!(history.visit(Some(5), 1, true), Some(1));
    assert_eq!(history.visit(Some(1), 1, true), None);
    assert_eq!(history.visit(Some(1), -1, true), Some(5));
    assert_eq!(
        next_index(6, Some(3), -1, true, Some(&mut HashSet::new())),
        Some(2)
    );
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
    if let Some(seen) = shuffled.filter(|_| by > 0) {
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
    let target = current
        .map(|i| i as isize)
        .unwrap_or(if by < 0 { 0 } else { -1 })
        + by;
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
