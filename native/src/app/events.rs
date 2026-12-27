use super::{artwork, App};
use crate::catalog::{LyricChoice, Lyrics, Res, Track};
use std::{path::PathBuf, thread};

pub(super) enum Event {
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

impl App {
    pub(super) fn job(&self, f: impl FnOnce() -> Event + Send + 'static) {
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        thread::spawn(move || {
            let _ = tx.send(f());
            ctx.request_repaint()
        });
    }

    pub(super) fn poll_events(&mut self) {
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
                    self.report = result.unwrap_or_else(|e| vec![("Node.js".into(), e)]);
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
    }
}
