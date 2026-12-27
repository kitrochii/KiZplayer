use super::{App, Dialog, Event};
use crate::catalog::{self, Library, Res, Track};
use crate::lang::msg;
use std::{collections::VecDeque, path::PathBuf};

pub struct CacheJob {
    pub finished: bool,
    pub total: usize,
    pub pending: VecDeque<Track>,
    pub failed: Vec<(Track, String)>,
    quality: u8,
    pub cancel: bool,
}

impl CacheJob {
    fn new<'a>(library: &Library, tracks: impl Iterator<Item = &'a Track>) -> Self {
        let pending: VecDeque<_> = tracks.map(|t| library.selected(t).clone()).collect();
        Self {
            total: pending.len(),
            pending,
            failed: Vec::new(),
            quality: library.quality,
            cancel: false,
            finished: false,
        }
    }
}

impl App {
    pub fn cache_tracks(&mut self) {
        if self.cache.is_some() || self.tracks().is_empty() {
            return;
        }
        self.cache = Some(CacheJob::new(&self.library, self.tracks().iter()));
        self.cache_next();
    }

    pub fn retry_cache(&mut self) {
        let Some(job) = self
            .cache
            .as_ref()
            .filter(|j| j.finished && !j.failed.is_empty())
        else {
            return;
        };
        let tracks = job.failed.iter().map(|(track, _)| track);
        self.cache = Some(CacheJob::new(&self.library, tracks));
        self.cache_next();
    }

    pub(super) fn cache_result(&mut self, track: Track, result: Res<PathBuf>) {
        match result {
            Ok(path) => {
                if self.library.remember_audio(&track, &path) {
                    self.dirty();
                }
            }
            Err(reason) => {
                if let Some(job) = &mut self.cache {
                    job.failed.push((track, reason));
                }
            }
        }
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
            msg::CACHE_STOPPED
        } else {
            msg::CACHE_FINISHED
        };
        self.cache = None;
        self.notify(msg)
    }
}

#[test]
fn cache_keeps_order_and_resolves_replacements_once() {
    let mut library = Library::default();
    let track = |id: &str| Track {
        source: "sp".into(),
        id: id.into(),
        ..Default::default()
    };
    let raw = [track("one"), track("two"), track("one")];
    library.remember(&raw[0], track("changed"));
    library.remember(&track("changed"), track("other"));
    let job = CacheJob::new(&library, raw.iter());
    assert_eq!(job.total, 3);
    assert_eq!(
        job.pending
            .iter()
            .map(|t| t.id.as_str())
            .collect::<Vec<_>>(),
        ["changed", "two", "changed"]
    );
}
