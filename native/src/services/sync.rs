use super::{Services, Task};
use crate::{
    app::{App, Page},
    catalog::{data, Library, List, Res, Track},
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, HashMap, VecDeque},
    sync::Arc,
    time::{Duration, Instant},
};

const SYNC_INTERVAL: Duration = Duration::from_secs(180);
const CHANGE_DELAY: Duration = Duration::from_secs(4);

pub(super) fn linked() -> bool {
    data().join("telegram.bin").exists()
}

fn catalog_tracks(l: &Library) -> impl Iterator<Item = &Track> {
    l.liked
        .iter()
        .chain(l.lists.iter().flat_map(|list| &list.tracks))
        .chain(l.replacements.values())
}

pub(super) fn snapshot(l: &Library) -> Value {
    fn online(tracks: &[Track]) -> Vec<&Track> {
        tracks
            .iter()
            .filter(|t| !matches!(t.source.as_str(), "file" | "win"))
            .collect()
    }
    let mut doc = json!({"liked": online(&l.liked)});
    doc["lists"] = Value::Array(
        l.lists
            .iter()
            .map(|list| json!({"name": list.name, "tracks": online(&list.tracks)}))
            .collect(),
    );
    if !l.replacements.is_empty() {
        doc["replacements"] = json!(l.replacements);
    }
    if !l.recordings.is_empty() {
        let mut recordings = serde_json::Map::new();
        for t in
            catalog_tracks(l).filter(|t| matches!(t.source.as_str(), "yt" | "sc" | "bc" | "sp"))
        {
            let key = t.key();
            if let Some(id) = l.recordings.get(&key) {
                recordings.insert(key, Value::String(id.clone()));
            }
        }
        if !recordings.is_empty() {
            doc["recordings"] = Value::Object(recordings);
        }
    }
    doc
}

fn restore_files(from: &[Track], to: &mut Vec<Track>) {
    let count = from.iter().filter(|t| t.source == "file").count();
    if count == 0 {
        return;
    }
    let mut online = std::mem::take(to).into_iter();
    to.reserve(online.len() + count);
    for track in from {
        if track.source == "file" {
            to.push(track.clone());
        } else if let Some(next) = online.next() {
            to.push(next);
        }
    }
    to.extend(online);
}

fn restore_lists(from: &[List], to: &mut Vec<List>) {
    // Telegram distinguishes equal names by their occurrence in each library.
    let mut slots: HashMap<_, VecDeque<_>> = HashMap::new();
    for list in to.iter_mut() {
        slots
            .entry(list.name.as_str())
            .or_default()
            .push_back(&mut list.tracks);
    }
    let mut local_only = Vec::new();
    for item in from {
        if let Some(dest) = slots
            .get_mut(item.name.as_str())
            .and_then(VecDeque::pop_front)
        {
            restore_files(&item.tracks, dest);
        } else {
            let mut tracks = Vec::new();
            restore_files(&item.tracks, &mut tracks);
            if !tracks.is_empty() {
                local_only.push(List {
                    name: item.name.clone(),
                    tracks,
                });
            }
        }
    }
    to.extend(local_only);
}

fn apply_if_changed(
    l: &mut Library,
    sent: &Value,
    result: &Value,
    save: impl FnOnce(&Library) -> std::io::Result<()>,
) -> Res<bool> {
    if result == sent {
        return Ok(false);
    }
    #[derive(Deserialize)]
    struct Incoming {
        lists: Vec<List>,
        liked: Vec<Track>,
        #[serde(default)]
        replacements: BTreeMap<String, Track>,
        #[serde(default)]
        recordings: BTreeMap<String, String>,
    }

    let mut incoming = Incoming::deserialize(result).map_err(|_| "Ошибка синхронизации")?;
    restore_files(&l.liked, &mut incoming.liked);
    restore_lists(&l.lists, &mut incoming.lists);
    if !l.recordings.is_empty() {
        let mut recordings = l.recordings.clone();
        for t in catalog_tracks(l) {
            recordings.remove(&t.key());
        }
        recordings.append(&mut incoming.recordings);
        incoming.recordings = recordings;
    }
    let mut swap = |l: &mut Library| {
        std::mem::swap(&mut l.recordings, &mut incoming.recordings);
        std::mem::swap(&mut l.replacements, &mut incoming.replacements);
        std::mem::swap(&mut l.lists, &mut incoming.lists);
        std::mem::swap(&mut l.liked, &mut incoming.liked);
    };
    swap(l);
    if save(l).is_err() {
        swap(l);
        return Err("Не удалось сохранить медиатеку".into());
    }
    Ok(true)
}

impl Services {
    pub fn library_saved(&mut self, l: &Library) {
        if !self.linked || self.reauth {
            return;
        }
        let now = snapshot(l);
        if self.previous.as_deref() != Some(&now) {
            self.previous = Some(Arc::new(now));
            self.next_sync = Some(Instant::now() + CHANGE_DELAY)
        }
    }

    fn cloud_error(&mut self, action: &str, code: Option<&str>) -> &'static str {
        match code {
            Some("client") => "Не настроен Telegram API. См. «Настройка».",
            Some("private") => "Синхронизация остановлена: проверьте описание и участников группы.",
            Some("wait") => "Telegram просит повторить позже",
            Some("phone") => "Проверьте номер и код страны",
            Some("code") => "Проверьте код или пароль и войдите снова",
            Some("relogin") => {
                self.reauth = true;
                "Войдите в Telegram повторно"
            }
            _ if action == "link" => "Не удалось войти в Telegram",
            _ => "Ошибка синхронизации",
        }
    }
}

impl App {
    pub(super) fn sync_if_due(&mut self) {
        let s = &mut self.services;
        if !s.linked || s.reauth || s.task.is_some() {
            return;
        }
        let delay = s
            .next_sync
            .unwrap_or_else(Instant::now)
            .saturating_duration_since(Instant::now());
        if delay.is_zero() && self.dialog.is_none() {
            s.next_sync = Some(Instant::now() + SYNC_INTERVAL);
            s.start("sync", snapshot(&self.library));
        } else {
            self.ctx
                .request_repaint_after(delay.max(Duration::from_secs(1)));
        }
    }

    pub(super) fn finish_cloud(&mut self, task: &Task, mut value: Value) {
        let s = &mut self.services;
        s.prompt.clear();
        s.answer.clear();
        s.linked = linked();
        let result = value.get_mut("result");
        if task.action == "link" && result.is_some() {
            s.reauth = false;
            s.next_sync = None;
        } else if task.action == "sync" {
            s.next_sync = Some(Instant::now() + SYNC_INTERVAL);
        }
        self.ctx.request_repaint();
        let status = match (result, &task.snapshot) {
            (None, _) => s.cloud_error(task.action, value["error"].as_str()).into(),
            (Some(result), Some(sent)) => self.finish_sync(sent, result.take()),
            _ if s.linked => "Вход выполнен".into(),
            _ => "Сеанс завершён".into(),
        };
        self.services.cloud_status = status;
    }

    fn finish_sync(&mut self, sent: &Arc<Value>, result: Value) -> String {
        if self.dialog.is_some() || snapshot(&self.library) != **sent {
            self.services.next_sync = Some(Instant::now() + CHANGE_DELAY);
            return "Библиотека изменилась. Повторите синхронизацию.".into();
        }
        let changed = match apply_if_changed(&mut self.library, sent, &result, Library::save) {
            Ok(changed) => changed,
            Err(error) => return error,
        };
        if changed {
            self.library_view.invalidate();
            if matches!(self.page, Page::List(_)) {
                self.library_view.close_filter();
                self.page = Page::Liked;
            }
        }
        if crate::storage::json(&data().join("telegram-base.json"), &result).is_err() {
            return "Ошибка синхронизации".into();
        }
        self.services.previous = Some(if changed {
            Arc::new(result)
        } else {
            Arc::clone(sent)
        });
        "Синхронизировано".into()
    }
}

#[cfg(test)]
mod tests;
