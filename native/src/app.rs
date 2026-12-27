mod artwork;
mod audio;
mod cache;
mod library;
mod lyrics;
mod playback;
mod queue;
mod session;

use crate::lang::msg;
use crate::{catalog, catalog::*, player::*};
use cache::CacheJob;
use eframe::egui::{self, Context, TextureHandle};
use lyrics::LyricFinder;
use queue::{ShuffleHistory, Upcoming};
use std::{
    cell::OnceCell,
    collections::HashSet,
    path::PathBuf,
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Page {
    Home,
    Search,
    Liked,
    Files,
    List(usize),
    Queue,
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
enum Event {
    SavedRecordings(Vec<(String, String)>),
    Choices(u64, Res<Vec<LyricChoice>>),
    Probe(Res<Vec<(String, String)>>),
    Cached(Track, Res<PathBuf>),
    Results(u64, Res<Vec<Track>>),
    EarlyResults(u64, Vec<Track>),
    Audio(u64, Res<PathBuf>),
    Words(u64, bool, Res<Lyrics>),
    Cover(String, u64, Option<artwork::Cover>),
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
    pub library_view: crate::ui::library::LibraryView,
    home: OnceCell<Vec<Track>>,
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
    shuffled: HashSet<usize>,
    history: ShuffleHistory,
    pub lyrics: Lyrics,
    pub finder: LyricFinder,
    finder_id: u64,
    pub toast: Option<(String, Instant)>,
    pub error: String,
    pub artwork_cache: artwork::Artwork,
    pub big_art: Option<(String, usize, TextureHandle)>,
    pub ctx: Context,
    pub stored_volume: f32,
    pub focus: bool,
    pub studio: bool,
    pub studio_tab: usize,
    pub preset_name: Option<String>,
    pub lyric_tint: Option<(String, egui::Color32, egui::Color32)>,
    tx: Sender<Event>,
    rx: Receiver<Event>,
    audio_id: u64,
    pub search_id: u64,
    words_id: u64,
    pending_save: Option<Instant>,
}
impl App {
    pub fn new(ctx: Context) -> Self {
        let (tx, rx) = mpsc::channel();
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
            library_view: Default::default(),
            home: OnceCell::new(),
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
            artwork_cache: artwork::Artwork::new(&ctx, &tx),
            big_art: None,
            ctx,
            stored_volume: 0.65,
            focus: false,
            studio: false,
            studio_tab: 0,
            preset_name: None,
            lyric_tint: None,
            tx,
            rx,
            audio_id: 0,
            search_id: 0,
            words_id: 0,
            pending_save: None,
        };
        app.restore_session();
        let current = app.current.clone();
        if app.library.recordings.is_empty() {
            let keys: Vec<_> = app
                .library
                .liked
                .iter()
                .chain(app.library.lists.iter().flat_map(|l| &l.tracks))
                .filter(|t| uses_resolver(&t.source))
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
        self.library_view.invalidate();
        self.pending_save = None;
        if self.library.save().is_err() {
            self.notify(msg::LIBRARY_SAVE_ERROR);
            self.dirty();
        } else {
            self.services.library_saved(&self.library);
        }
    }
    pub fn notify(&mut self, text: impl Into<String>) {
        self.toast = Some((text.into(), Instant::now()));
        self.ctx.request_repaint_after(Duration::from_secs(4))
    }
    pub fn check_network(&mut self) {
        if self.checking {
            return;
        }
        self.checking = true;
        self.report.clear();
        self.job(|| Event::Probe(catalog::probe()))
    }
    pub fn choose_cover(&mut self, reset: bool) {
        let key = self.current.key();
        if reset {
            self.library.custom_art.remove(&key);
        } else if let Some(file) = rfd::FileDialog::new()
            .add_filter(crate::lang::tr(msg::COVER), &["png", "jpg", "jpeg", "webp"])
            .pick_file()
        {
            self.library.custom_art.insert(key.clone(), file);
        } else {
            return;
        }
        self.artwork_cache.invalidate(&key);
        self.lyric_tint = None;
        self.big_art = None;
        self.request_cover(&self.current.clone());
        self.dirty();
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
                Event::Cached(track, result) => self.cache_result(track, result),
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
                Event::Audio(id, result) if id == self.audio_id => self.audio_result(result),
                Event::Choices(id, result) if id == self.finder_id => self.show_choices(result),
                Event::Words(id, true, result) if id == self.words_id => {
                    self.finish_lyric_refresh(result)
                }
                Event::Words(id, false, result) if id == self.words_id => {
                    self.lyrics = result.unwrap_or_else(|msg| Lyrics {
                        source: msg,
                        ..Default::default()
                    });
                }
                Event::Cover(key, version, cover) => {
                    let current = self.current.key();
                    let active = key == current;
                    if self.artwork_cache.finish(key, version, cover, &current) && active {
                        self.lyric_tint = None;
                        self.big_art = None;
                        if self.library.discord {
                            self.presence.cover_ready(&self.current);
                        }
                    }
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
                    self.notify(msg::LIBRARY_SAVE_ERROR)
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
