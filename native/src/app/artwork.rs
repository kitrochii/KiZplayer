use super::{App, Event};
use crate::catalog::{self, Track};
use crate::lang::{msg, tr};
use eframe::egui::{ColorImage, Context, TextureHandle, TextureOptions};
use image::RgbaImage;
use std::{
    cell::Cell,
    collections::{HashMap, VecDeque},
    path::PathBuf,
    sync::{mpsc, Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

const CAPACITY: usize = 40;
const WORKERS: usize = 3;
const RETRY: Duration = Duration::from_secs(60);

pub struct Cover {
    pub image: RgbaImage,
    pub thumbnail: TextureHandle,
    used: Cell<Instant>,
}

impl Cover {
    fn new(ctx: &Context, key: &str, image: RgbaImage) -> Self {
        let thumb = image::imageops::thumbnail(&image, 80, 80);
        let thumbnail = ctx.load_texture(
            key,
            ColorImage::from_rgba_unmultiplied([80, 80], thumb.as_raw()),
            TextureOptions::LINEAR,
        );
        Self {
            image,
            thumbnail,
            used: Cell::new(Instant::now()),
        }
    }
}

struct Request {
    version: u64,
    key: String,
    track: Track,
    custom: Option<PathBuf>,
}

pub struct Artwork {
    entries: HashMap<String, Cover>,
    running: HashMap<u64, Option<String>>,
    waiting: VecDeque<Request>,
    failed: HashMap<String, Instant>,
    version: u64,
    tx: mpsc::Sender<Request>,
}

impl Artwork {
    pub(super) fn new(ctx: &Context, events: &mpsc::Sender<Event>) -> Self {
        let (tx, rx) = mpsc::channel::<Request>();
        let rx = Arc::new(Mutex::new(rx));
        for _ in 0..WORKERS {
            let tx = events.clone();
            let rx = rx.clone();
            let ctx = ctx.clone();
            thread::spawn(move || loop {
                let item = rx.lock().unwrap().recv();
                let Ok(Request {
                    version,
                    key,
                    track,
                    custom,
                }) = item
                else {
                    break;
                };
                let image = catalog::cover(&track, custom).map(|img| Cover::new(&ctx, &key, img));
                if tx.send(Event::Cover(key, version, image)).is_err() {
                    break;
                }
                ctx.request_repaint();
            });
        }
        Self::with_sender(tx)
    }

    fn with_sender(tx: mpsc::Sender<Request>) -> Self {
        Self {
            entries: HashMap::new(),
            running: HashMap::new(),
            waiting: VecDeque::with_capacity(WORKERS),
            failed: HashMap::new(),
            version: 0,
            tx,
        }
    }

    pub fn get(&self, key: &str) -> Option<&Cover> {
        let entry = self.entries.get(key)?;
        entry.used.set(Instant::now());
        Some(entry)
    }

    pub fn needed(&self, key: &str, current: bool) -> bool {
        if (!current && self.waiting.len() >= WORKERS)
            || self.entries.contains_key(key)
            || self.failed.get(key).is_some_and(|at| at.elapsed() < RETRY)
            || self.running.values().any(|k| k.as_deref() == Some(key))
        {
            return false;
        }
        match self.waiting.iter().position(|job| job.key == key) {
            Some(index) => current && index > 0,
            None => true,
        }
    }

    fn enqueue(&mut self, key: String, track: Track, custom: Option<&PathBuf>, current: bool) {
        if !self.needed(&key, current) {
            return;
        }
        if current {
            if let Some(index) = self.waiting.iter().position(|job| job.key == key) {
                let job = self.waiting.remove(index).unwrap();
                self.waiting.push_front(job);
                return;
            }
            if self.waiting.len() == WORKERS {
                self.waiting.pop_back();
            }
        }
        self.failed.remove(&key);
        self.version += 1;
        let job = Request {
            version: self.version,
            key,
            track,
            custom: custom.cloned(),
        };
        if current {
            self.waiting.push_front(job);
        } else {
            self.waiting.push_back(job);
        }
        self.dispatch();
    }

    fn dispatch(&mut self) {
        while self.running.len() < WORKERS {
            let Some(job) = self.waiting.pop_front() else {
                break;
            };
            self.running.insert(job.version, Some(job.key.clone()));
            if let Err(err) = self.tx.send(job) {
                self.running.remove(&err.0.version);
            }
        }
    }

    pub(super) fn invalidate(&mut self, key: &str) {
        self.entries.remove(key);
        self.failed.remove(key);
        self.waiting.retain(|job| job.key != key);
        for active in self.running.values_mut() {
            if active.as_deref() == Some(key) {
                *active = None;
            }
        }
    }

    pub(super) fn finish(
        &mut self,
        key: String,
        version: u64,
        cover: Option<Cover>,
        current: &str,
    ) -> bool {
        let expected = self.running.remove(&version).flatten();
        self.dispatch();
        if expected.as_deref() != Some(&key) {
            return false;
        }
        let Some(cover) = cover else {
            self.failed.retain(|_, at| at.elapsed() < RETRY);
            self.failed.insert(key, Instant::now());
            return false;
        };
        if self.entries.len() >= CAPACITY {
            let oldest = self
                .entries
                .iter()
                .filter(|(k, _)| k.as_str() != current)
                .min_by_key(|(_, entry)| entry.used.get())
                .map(|(k, _)| k.clone());
            if let Some(k) = oldest {
                self.entries.remove(&k);
            }
        }
        self.entries.insert(key, cover);
        true
    }
}

impl App {
    fn has_cover_source(&self, t: &Track, key: &str) -> bool {
        !t.image.is_empty()
            || matches!(t.source.as_str(), "sc" | "sp" | "demo")
            || self.library.custom_art.contains_key(key)
    }

    pub fn needs_cover(&self, t: &Track, key: &str) -> bool {
        self.has_cover_source(t, key) && self.artwork_cache.needed(key, t.same(&self.current))
    }

    pub fn request_current_cover(&mut self) {
        let key = self.current.key();
        if self.needs_cover(&self.current, &key) {
            let custom = self.library.custom_art.get(&key);
            self.artwork_cache
                .enqueue(key, self.current.clone(), custom, true);
        }
    }

    pub fn request_row_cover(&mut self, index: usize, key: String) {
        let t = self.library.selected(&self.tracks()[index]);
        let current = t.same(&self.current);
        if !self.artwork_cache.needed(&key, current) {
            return;
        }
        let track = t.clone();
        let custom = self.library.custom_art.get(&key);
        self.artwork_cache.enqueue(key, track, custom, current);
    }

    pub fn choose_cover(&mut self, reset: bool) {
        let key = self.current.key();
        if reset {
            self.library.custom_art.remove(&key);
        } else if let Some(file) = rfd::FileDialog::new()
            .add_filter(tr(msg::COVER), &["png", "jpg", "jpeg", "webp"])
            .pick_file()
        {
            self.library.custom_art.insert(key.clone(), file);
        } else {
            return;
        }
        self.artwork_cache.invalidate(&key);
        self.lyric_tint = None;
        self.big_art = None;
        self.request_current_cover();
        self.dirty();
    }
}

#[cfg(test)]
mod tests;
