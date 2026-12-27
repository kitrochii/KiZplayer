use super::{App, Event};
use crate::catalog::{self, Track};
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

    fn enqueue(&mut self, key: String, track: &Track, custom: Option<&PathBuf>, current: bool) {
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
            track: track.clone(),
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
        // Устаревший запрос по-прежнему занимает рабочий поток до его ответа.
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

    pub fn request_cover(&mut self, t: &Track) {
        let key = t.key();
        if !self.has_cover_source(t, &key) {
            return;
        }
        let custom = self.library.custom_art.get(&key);
        self.artwork_cache
            .enqueue(key, t, custom, t.same(&self.current));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> (Artwork, mpsc::Receiver<Request>) {
        let (tx, rx) = mpsc::channel();
        (Artwork::with_sender(tx), rx)
    }

    fn request(cache: &mut Artwork, key: &str, current: bool) {
        assert!(cache.needed(key, current));
        cache.enqueue(key.to_owned(), &Track::default(), None, current);
    }

    #[test]
    fn replacement_ignores_old_jobs_and_evicts_only_the_coldest_thumbnail() {
        let ctx = Context::default();
        let (mut cache, rx) = setup();
        let make = || Some(Cover::new(&ctx, "test", RgbaImage::new(4, 4)));
        for i in 0..CAPACITY {
            request(&mut cache, &i.to_string(), false);
            let job = rx.try_recv().unwrap();
            assert!(cache.finish(job.key, job.version, make(), "0"));
        }
        let old = Instant::now() - Duration::from_secs(10);
        for key in ["0", "1", "2"] {
            cache.entries[key].used.set(old);
        }
        assert!(cache.get("1").is_some());
        request(&mut cache, "new", true);
        let first = rx.try_recv().unwrap();
        cache.invalidate("new");
        request(&mut cache, "new", true);
        let second = rx.try_recv().unwrap();
        assert!(!cache.finish(first.key, first.version, None, "0"));
        assert!(cache.finish(second.key, second.version, make(), "0"));
        assert_eq!(cache.entries.len(), CAPACITY);
        for key in ["0", "1", "new"] {
            assert!(cache.get(key).is_some());
        }
        assert!(cache.get("2").is_none());
    }

    #[test]
    fn backlog_reserves_playback_and_failures_can_retry() {
        let (mut cache, rx) = setup();
        for i in 0..WORKERS * 2 {
            request(&mut cache, &i.to_string(), false);
        }
        assert!(!cache.needed("next", false));
        cache.enqueue("next".into(), &Track::default(), None, false);
        assert_eq!(cache.waiting.len(), WORKERS);
        assert!(cache.needed("next", true));
        assert!(!cache.needed("0", true));
        let job = rx.try_recv().unwrap();
        assert!(!cache.finish(job.key, job.version, None, "next"));
        assert!(!cache.needed("0", false));
        cache.failed.insert("0".into(), Instant::now() - RETRY);
        assert!(cache.needed("0", false));
    }

    #[test]
    fn rapid_switches_keep_only_a_bounded_backlog_and_prioritize_the_latest() {
        let (mut cache, rx) = setup();
        for i in 0..1000 {
            request(&mut cache, &i.to_string(), true);
            assert!(cache.running.len() <= WORKERS);
            assert!(cache.waiting.len() <= WORKERS);
        }
        let running: Vec<_> = rx.try_iter().collect();
        assert_eq!(running.len(), WORKERS);
        let first = &running[0];
        assert!(!cache.finish(first.key.clone(), first.version, None, "999"));
        assert_eq!(rx.try_recv().unwrap().key, "999");
        assert!(cache.needed("4", false));
    }

    #[test]
    fn queued_thumbnail_can_be_promoted_and_a_stale_reply_releases_its_slot() {
        let (mut cache, rx) = setup();
        for i in 0..WORKERS {
            request(&mut cache, &i.to_string(), false);
        }
        let running: Vec<_> = rx.try_iter().collect();
        request(&mut cache, "row", false);
        request(&mut cache, "selected", false);
        request(&mut cache, "selected", true);
        assert_eq!(cache.waiting.len(), 2);
        assert!(!cache.needed("selected", true));
        cache.invalidate("0");
        assert!(rx.try_recv().is_err());
        assert!(!cache.finish("0".into(), running[0].version, None, "selected"));
        assert_eq!(rx.try_recv().unwrap().key, "selected");
        assert!(cache.needed("0", false));
        cache.invalidate("row");
        assert!(cache.waiting.is_empty());
    }
}
