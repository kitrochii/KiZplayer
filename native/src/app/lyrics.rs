use super::{App, Event};
use crate::{
    catalog::{self, data, LyricChoice, LyricLookup, Lyrics, Res},
    lang::{msg, tr},
};
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    path::PathBuf,
};

#[derive(Default)]
pub struct LyricFinder {
    pub title: String,
    pub artist: String,
    pub results: Vec<LyricChoice>,
    pub status: String,
    pub pending: bool,
}

fn selected_file(key: &str) -> PathBuf {
    let mut hash = DefaultHasher::new();
    key.hash(&mut hash);
    data().join(format!("selected-{:016x}.lrc", hash.finish()))
}

impl App {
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
        self.finder.status = msg::LOOKING_FOR_LYRICS.into();
        self.finder.results.clear();
        self.finder_id += 1;
        let id = self.finder_id;
        self.job(move || Event::Choices(id, catalog::lyric_search(&title, &artist, duration)));
    }
    pub fn select_words(&mut self, index: usize) {
        let Some(choice) = self.finder.results.get(index) else {
            return;
        };
        let key = self.current.key();
        let path = selected_file(&key);
        if crate::storage::bytes(&path, &choice.text).is_err() {
            self.finder.status = msg::CACHE_ERROR.into();
            return;
        }
        self.words_id += 1;
        self.lyrics = Lyrics::parse(&choice.text, "LRCLIB");
        self.library.custom_text.insert(key, path);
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
            self.finder.status = msg::LOOKING_FOR_LYRICS.into();
        } else {
            self.lyrics = Lyrics {
                source: msg::LOOKING_FOR_LYRICS.into(),
                ..Default::default()
            };
        }
        let t = self.current.clone();
        let custom = self.library.custom_text.get(&t.key()).cloned();
        let mode = if refresh {
            LyricLookup::Refresh
        } else if !self.library.auto_lyrics || (self.busy && t.source == "file" && t.duration == 0)
        {
            LyricLookup::Offline
        } else {
            LyricLookup::Automatic
        };
        self.job(move || {
            Event::Words(
                id,
                refresh,
                match custom.filter(|p| !refresh && p.is_file()) {
                    Some(p) => Lyrics::file(&p),
                    None => catalog::lyrics(&t, mode),
                },
            )
        });
    }
    pub fn import_lyrics(&mut self) {
        if let Some(p) = rfd::FileDialog::new()
            .add_filter(tr(msg::LYRIC_FILES), &["lrc", "txt"])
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

    pub(super) fn show_choices(&mut self, result: Res<Vec<LyricChoice>>) {
        self.finder.pending = false;
        match result {
            Ok(rows) => {
                self.finder.status = if rows.is_empty() {
                    msg::NO_MATCHES.into()
                } else {
                    String::new()
                };
                self.finder.results = rows;
            }
            Err(msg) => self.finder.status = msg,
        }
    }

    pub(super) fn finish_lyric_refresh(&mut self, result: Res<Lyrics>) {
        self.finder.pending = false;
        self.finder.status.clear();
        match result {
            Ok(words) if !words.lines.is_empty() && words.lines != self.lyrics.lines => {
                self.lyrics = words;
                self.library.custom_text.remove(&self.current.key());
                self.dirty();
            }
            other => {
                let msg = other.err().unwrap_or_else(|| msg::NO_OTHER_LYRICS.into());
                self.finder.status = msg.clone();
                self.notify(msg);
            }
        }
    }
}
