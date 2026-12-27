use super::{playlist_file, Services, ADAPTER_ERROR};
use crate::{
    app::{App, Dialog},
    catalog::{List, Track},
    lang::{msg, tr},
};
use serde::Deserialize;
use serde_json::Value;
use std::{borrow::Cow, path::PathBuf, sync::mpsc};

pub(super) const PLAYLIST_EXTENSIONS: &[&str] = &["csv", "json", "m3u", "m3u8"];

#[derive(Default, Debug, PartialEq, Eq)]
pub(super) enum ImportStatus {
    #[default]
    Idle,
    Message(&'static str),
    Skipped(usize),
    Progress(&'static str, u64, u64),
}

impl ImportStatus {
    pub(super) fn label(&self) -> Cow<'static, str> {
        match self {
            Self::Idle => "".into(),
            Self::Message(message) => tr(message).into(),
            Self::Skipped(count) => format!("{}: {count}", tr(msg::SKIPPED)).into(),
            Self::Progress(phase, done, total) => format!("{}  {done} / {total}", tr(phase)).into(),
        }
    }
}

fn is_playlist_drop(paths: &[PathBuf]) -> bool {
    let [path] = paths else {
        return false;
    };
    path.extension().is_some_and(|ext| {
        PLAYLIST_EXTENSIONS
            .iter()
            .any(|e| ext.eq_ignore_ascii_case(e))
    })
}

fn import_error(code: Option<&str>) -> &'static str {
    match code {
        Some("vk") => msg::VK_IMPORT_ERROR,
        Some("engine") => msg::SPOTIFY_ENGINE_ERROR,
        Some("launch" | "adapter") => msg::SPOTIFY_ADAPTER_ERROR,
        Some("incomplete" | "changed") => msg::SPOTIFY_INCOMPLETE,
        Some("spotify") => msg::SPOTIFY_PRIVATE,
        Some("empty") => msg::EMPTY_LIST,
        None => ADAPTER_ERROR,
        _ => msg::PLAYLIST_LINK_ERROR,
    }
}

impl Services {
    pub(super) fn select_export(&mut self, index: usize) {
        let selected = self.choices.swap_remove(index);
        self.choices.clear();
        self.preview = Some(selected.list);
        self.missing = selected.missing;
        self.import_status = if selected.skipped > 0 {
            ImportStatus::Skipped(selected.skipped)
        } else {
            ImportStatus::Idle
        };
    }

    pub(super) fn open_export(&mut self, path: PathBuf) {
        self.preview = None;
        self.choices.clear();
        self.missing.clear();
        self.link.clear();
        let (tx, rx) = mpsc::channel();
        self.reading = Some(rx);
        self.import_status = ImportStatus::Message(msg::LOADING);
        std::thread::spawn(move || {
            let _ = tx.send(playlist_file::read(&path));
        });
    }

    pub(super) fn poll_export(&mut self) {
        let Some(rx) = &self.reading else { return };
        match rx.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return,
            Ok(Ok(groups)) => {
                self.choices = groups;
                self.import_status = ImportStatus::Idle;
                if self.choices.len() == 1 {
                    self.select_export(0);
                }
            }
            Ok(Err(message)) => self.import_status = ImportStatus::Message(message),
            Err(_) => self.import_status = ImportStatus::Message(msg::FILE_OPEN_ERROR),
        }
        self.reading = None;
    }

    pub(super) fn skip_missing(&mut self, index: usize) {
        self.missing.remove(index);
        for (position, ..) in &mut self.missing[index..] {
            *position -= 1;
        }
    }

    pub fn fill_missing(&mut self, index: usize, t: Track) {
        if let Some(list) = &mut self.preview {
            let (original, ..) = self.missing.remove(index);
            list.tracks.insert(original - index, t);
        }
    }

    pub(super) fn accept_replacement(&mut self, position: usize, track: &Value) {
        let Ok(index) = self.missing.binary_search_by_key(&position, |row| row.0) else {
            return;
        };
        if let Ok(t) = Track::deserialize(track) {
            if t.source == "sc" {
                self.fill_missing(index, t);
            }
        }
    }

    pub(super) fn import_progress(&mut self, event: &Value) {
        let phase = match event["phase"].as_str() {
            Some("read") => msg::LOADING,
            Some("engine") => msg::SPOTIFY_ENGINE_DOWNLOAD,
            _ => msg::MATCHING,
        };
        let progress = &event["progress"];
        self.import_status = match (progress[0].as_u64(), progress[1].as_u64()) {
            (Some(done), Some(total)) => ImportStatus::Progress(phase, done, total),
            _ => ImportStatus::Message(phase),
        };
    }

    pub(super) fn finish_import(&mut self, value: &Value) -> &'static str {
        let result = &value["result"];
        self.preview = List::deserialize(result).ok();
        self.missing = Vec::deserialize(&result["missing"]).unwrap_or_default();
        if self.preview.is_some() {
            self.import_status = ImportStatus::Idle;
            msg::IMPORT_DONE
        } else {
            self.import_status = ImportStatus::Message(import_error(value["error"].as_str()));
            msg::IMPORT_ERROR
        }
    }

    pub(super) fn finish_replacements(&mut self, success: bool) -> &'static str {
        self.import_status = if success {
            ImportStatus::Idle
        } else {
            ImportStatus::Message(msg::SOUNDCLOUD_SEARCH_ERROR)
        };
        msg::MATCH_COMPLETE
    }
}

impl App {
    pub fn dropped_files(&mut self, mut paths: Vec<PathBuf>) {
        if !is_playlist_drop(&paths) {
            self.files(paths);
            return;
        }
        if self.services.task.is_some() || self.services.reading.is_some() {
            self.notify(msg::WAIT_FOR_TASK);
            return;
        }
        if self.dialog.is_none() || matches!(self.dialog, Some(Dialog::Import)) {
            self.services.open_export(paths.remove(0));
            self.dialog = Some(Dialog::Import);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn import_keeps_counts_separate_from_translations() {
        let mut s = Services::default();
        s.choices.push(playlist_file::Preview {
            list: List {
                name: "Mix".into(),
                tracks: vec![],
            },
            skipped: 3,
            missing: vec![],
        });
        s.select_export(0);
        assert_eq!(s.import_status, ImportStatus::Skipped(3));
        assert!(s.import_status.label().ends_with(": 3"));
        s.import_progress(&json!({"phase":"read", "progress":[5,8]}));
        assert_eq!(s.import_status, ImportStatus::Progress(msg::LOADING, 5, 8));
        assert!(s.import_status.label().ends_with("  5 / 8"));
        s.import_progress(&json!({"phase":"read", "progress":[]}));
        assert_eq!(s.import_status, ImportStatus::Message(msg::LOADING));
    }

    #[test]
    fn single_playlist_drop_opens_import_only_for_supported_extensions() {
        for name in ["tracks.JSON", "export.CsV", "местный.m3u", "local.M3U8"] {
            assert!(is_playlist_drop(&[name.into()]));
        }
        assert!(!is_playlist_drop(&["song.MP3".into()]));
        assert!(!is_playlist_drop(&["list.m3u".into(), "song.wav".into()]));
        assert!(!is_playlist_drop(&[]));
    }

    #[test]
    fn import_replacements_keep_original_positions() {
        let track = |id: &str| Track {
            id: id.into(),
            ..Default::default()
        };
        let mut s = Services {
            preview: Some(List {
                name: "mix".into(),
                tracks: vec![track("b"), track("d")],
            }),
            missing: vec![(0, "a".into(), 0), (2, "c".into(), 0), (4, "e".into(), 0)],
            ..Default::default()
        };
        let mut skipped = Services {
            preview: s.preview.clone(),
            missing: s.missing.clone(),
            ..Default::default()
        };
        skipped.skip_missing(0);
        skipped.fill_missing(1, track("e"));
        skipped.fill_missing(0, track("c"));
        assert!(skipped.missing.is_empty());
        assert_eq!(
            skipped
                .preview
                .unwrap()
                .tracks
                .into_iter()
                .map(|t| t.id)
                .collect::<Vec<_>>(),
            ["b", "c", "d", "e"]
        );
        s.fill_missing(2, track("e"));
        s.fill_missing(0, track("a"));
        s.fill_missing(0, track("c"));
        assert_eq!(
            s.preview
                .unwrap()
                .tracks
                .iter()
                .map(|t| t.id.as_str())
                .collect::<Vec<_>>(),
            ["a", "b", "c", "d", "e"]
        );
    }

    #[test]
    fn import_reply_updates_only_requested_rows() {
        let mut s = Services::default();
        let reply =
            json!({"result":{"name":"Mix","tracks":[],"missing":[[0,"One",1],[1,"Two",2]]}});
        assert_eq!(s.finish_import(&reply), msg::IMPORT_DONE);
        let mut track = Track {
            source: "yt".into(),
            id: "a".into(),
            ..Default::default()
        };
        s.accept_replacement(1, &json!(track));
        assert_eq!(s.missing.len(), 2);
        track.source = "sc".into();
        s.accept_replacement(1, &json!(track));
        s.accept_replacement(1, &json!(track));
        assert_eq!(s.missing.len(), 1);
        assert_eq!(s.preview.as_ref().unwrap().tracks.len(), 1);
        assert_eq!(
            s.finish_import(&json!({"error":"empty"})),
            msg::IMPORT_ERROR
        );
        assert!(s.preview.is_none() && s.missing.is_empty());
        assert_eq!(s.import_status, ImportStatus::Message(msg::EMPTY_LIST));
    }
}
