use super::{App, Event};
use crate::catalog::{self, Track};
use eframe::egui::{ColorImage, Context, TextureHandle, TextureOptions};
use image::RgbaImage;
use std::{
    cell::Cell,
    collections::HashMap,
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
    track: Track,
    custom: Option<PathBuf>,
}

pub struct Artwork {
    entries: HashMap<String, Cover>,
    pending: HashMap<String, u64>,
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
                    track,
                    custom,
                }) = item
                else {
                    break;
                };
                let key = track.key();
                let image = catalog::cover(&track, custom).map(|img| Cover::new(&ctx, &key, img));
                if tx.send(Event::Cover(key, version, image)).is_err() {
                    break;
                }
                ctx.request_repaint();
            });
        }
        Self {
            entries: HashMap::new(),
            pending: HashMap::new(),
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
        (current || self.pending.len() < WORKERS * 2)
            && !self.pending.contains_key(key)
            && !self.entries.contains_key(key)
            && self.failed.get(key).is_none_or(|at| at.elapsed() >= RETRY)
    }

    pub(super) fn invalidate(&mut self, key: &str) {
        self.entries.remove(key);
        self.pending.remove(key);
        self.failed.remove(key);
    }

    pub(super) fn finish(
        &mut self,
        key: String,
        version: u64,
        cover: Option<Cover>,
        current: &str,
    ) -> bool {
        // Ответ от прежней обложки может прийти уже после ручной замены.
        if self.pending.get(&key) != Some(&version) {
            return false;
        }
        self.pending.remove(&key);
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
    pub fn needs_cover(&self, t: &Track, key: &str) -> bool {
        (!t.image.is_empty()
            || matches!(t.source.as_str(), "sc" | "sp" | "demo")
            || self.library.custom_art.contains_key(key))
            && self.artwork_cache.needed(key, t.same(&self.current))
    }

    pub fn request_cover(&mut self, t: &Track) {
        let key = t.key();
        if !self.needs_cover(t, &key) {
            return;
        }
        let custom = self.library.custom_art.get(&key).cloned();
        let cache = &mut self.artwork_cache;
        cache.version += 1;
        let request = Request {
            version: cache.version,
            track: t.clone(),
            custom,
        };
        if cache.tx.send(request).is_ok() {
            cache.failed.remove(&key);
            cache.pending.insert(key, cache.version);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replacement_ignores_old_jobs_and_evicts_only_the_coldest_thumbnail() {
        let ctx = Context::default();
        let (tx, _rx) = mpsc::channel();
        let mut cache = Artwork::new(&ctx, &tx);
        let make = || Some(Cover::new(&ctx, "test", RgbaImage::new(4, 4)));
        for i in 0..CAPACITY {
            cache.pending.insert(i.to_string(), 1);
            assert!(cache.finish(i.to_string(), 1, make(), "0"));
        }
        let old = Instant::now() - Duration::from_secs(10);
        for key in ["0", "1", "2"] {
            cache.entries[key].used.set(old);
        }
        assert!(cache.get("1").is_some());
        cache.pending.insert("new".into(), 2);
        cache.invalidate("new");
        cache.pending.insert("new".into(), 3);
        assert!(!cache.finish("new".into(), 2, None, "0"));
        assert!(cache.finish("new".into(), 3, make(), "0"));
        assert_eq!(cache.entries.len(), CAPACITY);
        for key in ["0", "1", "new"] {
            assert!(cache.get(key).is_some());
        }
        assert!(cache.get("2").is_none());
    }

    #[test]
    fn backlog_reserves_playback_and_failures_can_retry() {
        let (tx, _rx) = mpsc::channel();
        let mut cache = Artwork::new(&Context::default(), &tx);
        for i in 0..WORKERS * 2 {
            cache.pending.insert(i.to_string(), 1);
        }
        assert!(!cache.needed("next", false));
        assert!(cache.needed("next", true));
        assert!(!cache.needed("0", true));
        assert!(!cache.finish("0".into(), 1, None, "next"));
        assert!(!cache.needed("0", false));
        cache.failed.insert("0".into(), Instant::now() - RETRY);
        assert!(cache.needed("0", false));
    }
}
