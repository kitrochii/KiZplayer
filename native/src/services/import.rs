use super::{playlist_file, Services, ADAPTER_ERROR};
use crate::{
    app::{App, Dialog},
    catalog::{List, Track},
    lang::tr,
};
use serde::Deserialize;
use serde_json::Value;
use std::{path::PathBuf, sync::mpsc};

pub(super) const PLAYLIST_EXTENSIONS: &[&str] = &["csv", "json", "m3u", "m3u8"];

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
        Some("vk") => "VK не открыл список треков. Нужна публичная ссылка с ключом доступа.",
        Some("engine") => "Не удалось загрузить модуль Spotify. Проверьте сеть и место на диске или откройте JSON.",
        Some("launch" | "adapter") => "Модуль импорта Spotify не запустился. Распакуйте сборку целиком.",
        Some("incomplete" | "changed") => "Spotify не отдал весь список. Повторите импорт или откройте CSV / JSON.",
        Some("spotify") => "Не удалось открыть список Spotify. Для закрытого плейлиста используйте CSV / JSON.",
        Some("empty") => "Список пуст",
        None => ADAPTER_ERROR,
        _ => "Не удалось прочитать плейлист. Проверьте ссылку и открытый доступ.",
    }
}

impl Services {
    pub(super) fn select_export(&mut self, index: usize) {
        let selected = self.choices.swap_remove(index);
        self.choices.clear();
        self.preview = Some(selected.list);
        self.missing = selected.missing;
        self.import_status = if selected.skipped > 0 {
            format!("{}: {}", tr("Пропущено"), selected.skipped)
        } else {
            String::new()
        };
    }

    pub(super) fn open_export(&mut self, path: PathBuf) {
        self.preview = None;
        self.choices.clear();
        self.missing.clear();
        self.link.clear();
        let (tx, rx) = mpsc::channel();
        self.reading = Some(rx);
        self.import_status = "Загрузка…".into();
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
                self.import_status.clear();
                if self.choices.len() == 1 {
                    self.select_export(0);
                }
            }
            Ok(Err(message)) => self.import_status = message.into(),
            Err(_) => self.import_status = "Не удалось открыть файл".into(),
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
            // Earlier unresolved rows are not in the compact preview yet.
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
            Some("read") => "Загрузка…",
            Some("engine") => "Загрузка модуля Spotify (≈130 МБ)",
            _ => "Сопоставление",
        };
        let progress = &event["progress"];
        self.import_status = format!("{}  {} / {}", tr(phase), progress[0], progress[1]);
    }

    pub(super) fn finish_import(&mut self, value: &Value) -> &'static str {
        let result = &value["result"];
        self.preview = List::deserialize(result).ok();
        self.missing = Vec::deserialize(&result["missing"]).unwrap_or_default();
        if self.preview.is_some() {
            self.import_status.clear();
            "Импорт завершён"
        } else {
            self.import_status = import_error(value["error"].as_str()).into();
            "Ошибка импорта"
        }
    }

    pub(super) fn finish_replacements(&mut self, success: bool) -> &'static str {
        self.import_status = if success {
            String::new()
        } else {
            "Ошибка поиска SoundCloud".into()
        };
        "Подбор завершён"
    }
}

impl App {
    pub fn dropped_files(&mut self, mut paths: Vec<PathBuf>) {
        if !is_playlist_drop(&paths) {
            self.files(paths);
            return;
        }
        if self.services.task.is_some() || self.services.reading.is_some() {
            self.notify("Дождитесь завершения операции");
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
        assert_eq!(s.finish_import(&reply), "Импорт завершён");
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
        assert_eq!(s.finish_import(&json!({"error":"empty"})), "Ошибка импорта");
        assert!(s.preview.is_none() && s.missing.is_empty());
        assert_eq!(s.import_status, "Список пуст");
    }
}
