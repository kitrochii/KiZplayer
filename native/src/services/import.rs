use super::{
    playlist_file::{self, Preview},
    Services, ADAPTER_ERROR,
};
use crate::{
    app::{App, Dialog},
    catalog::{List, Track},
    lang::{msg, tr},
};
use eframe::egui::Context;
use serde::Deserialize;
use serde_json::Value;
use std::{borrow::Cow, path::PathBuf, sync::mpsc};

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
    matches!(paths, [path] if playlist_file::extension(path).is_some())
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

impl Preview {
    fn from_response(value: &Value) -> Option<Self> {
        let list = List::deserialize(value).ok()?;
        let missing: Vec<(usize, String, u64)> = match value.get("missing") {
            Some(rows) => Vec::deserialize(rows).ok()?,
            None => Vec::new(),
        };
        let count = list.tracks.len() + missing.len();
        if missing.last().is_some_and(|row| row.0 >= count)
            || missing.windows(2).any(|pair| pair[0].0 >= pair[1].0)
        {
            return None;
        }
        Some(Self {
            list,
            missing,
            skipped: 0,
        })
    }

    pub(super) fn skip_missing(&mut self, index: usize) {
        self.missing.remove(index);
        for (position, ..) in &mut self.missing[index..] {
            *position -= 1;
        }
    }

    fn fill_missing(&mut self, index: usize, track: Track) {
        let (original, ..) = self.missing.remove(index);
        self.list.tracks.insert(original - index, track);
    }
}

impl Services {
    pub(super) fn select_export(&mut self, index: usize) {
        self.previews.swap(0, index);
        self.previews.truncate(1);
        let skipped = self.previews[0].skipped;
        self.import_status = if skipped > 0 {
            ImportStatus::Skipped(skipped)
        } else {
            ImportStatus::Idle
        };
    }

    pub(super) fn reset_import(&mut self) {
        self.previews.clear();
        self.import_status = ImportStatus::Idle;
    }

    pub(super) fn open_export(&mut self, path: PathBuf, ctx: &Context) {
        self.reset_import();
        self.link.clear();
        self.import_status = ImportStatus::Message(msg::LOADING);
        self.reading = Some(crate::background::Pending::new(ctx, move |cancel| {
            playlist_file::read(&path, cancel)
        }));
    }

    pub(super) fn poll_export(&mut self) {
        let Some(job) = &self.reading else { return };
        match job.result.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return,
            Ok(Ok(groups)) => {
                self.previews = groups;
                self.import_status = ImportStatus::Idle;
                if self.previews.len() == 1 {
                    self.select_export(0);
                }
            }
            Ok(Err(message)) => self.import_status = ImportStatus::Message(message),
            Err(_) => self.import_status = ImportStatus::Message(msg::FILE_OPEN_ERROR),
        }
        self.reading = None;
    }

    pub fn fill_missing(&mut self, index: usize, t: Track) {
        if let [preview] = self.previews.as_mut_slice() {
            if index < preview.missing.len() {
                preview.fill_missing(index, t);
            }
        }
    }

    pub(super) fn accept_replacement(&mut self, position: usize, track: &Value) {
        let [preview] = self.previews.as_mut_slice() else {
            return;
        };
        let Ok(index) = preview.missing.binary_search_by_key(&position, |row| row.0) else {
            return;
        };
        if let Ok(t) = Track::deserialize(track) {
            if t.source == "sc" {
                preview.fill_missing(index, t);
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
        self.reset_import();
        if let Some(preview) = Preview::from_response(&value["result"]) {
            self.previews.push(preview);
            msg::IMPORT_DONE
        } else {
            self.import_status = ImportStatus::Message(import_error(value["error"].as_str()));
            msg::IMPORT_ERROR
        }
    }

    pub(super) fn finish_replacements(&mut self, success: bool) -> &'static str {
        if success {
            self.import_status = ImportStatus::Idle;
            msg::MATCH_COMPLETE
        } else {
            self.import_status = ImportStatus::Message(msg::SOUNDCLOUD_SEARCH_ERROR);
            msg::SOUNDCLOUD_SEARCH_ERROR
        }
    }
}

impl App {
    pub fn dropped_files(&mut self, mut paths: Vec<PathBuf>) {
        if !is_playlist_drop(&paths) {
            self.files(paths);
            return;
        }
        if self.services.busy() {
            self.notify(msg::WAIT_FOR_TASK);
            return;
        }
        if self.dialog.is_none() || matches!(self.dialog, Some(Dialog::Import)) {
            self.services.open_export(paths.remove(0), &self.ctx);
            self.dialog = Some(Dialog::Import);
        }
    }
}

#[cfg(test)]
mod tests;
