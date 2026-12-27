use super::{Action, Services, Task, LINK_ERROR};
use crate::lang::msg;
use crate::{
    app::{App, Page},
    catalog::{data, uses_resolver, Library, List, Res, Track},
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::{btree_map::Entry, BTreeMap, HashMap, VecDeque},
    sync::Arc,
    time::{Duration, Instant},
};

const SYNC_INTERVAL: Duration = Duration::from_secs(180);
const CHANGE_DELAY: Duration = Duration::from_secs(4);

pub(super) fn linked() -> bool {
    data().join("telegram.bin").exists()
}

fn device_key(key: &str) -> bool {
    key.starts_with("file:") || key.starts_with("win:")
}

fn shared_replacement(key: &str, track: &Track) -> bool {
    !device_key(key) && !track.is_device_only()
}

pub(super) fn snapshot(l: &Library) -> Value {
    fn online(tracks: &[Track]) -> Vec<&Track> {
        tracks.iter().filter(|t| !t.is_device_only()).collect()
    }
    let mut doc = json!({"liked": online(&l.liked)});
    doc["lists"] = Value::Array(
        l.lists
            .iter()
            .map(|list| json!({"name": list.name, "tracks": online(&list.tracks)}))
            .collect(),
    );
    let shared = l
        .replacements
        .iter()
        .filter(|(key, t)| shared_replacement(key, t));
    let replacements: serde_json::Map<_, _> = shared
        .clone()
        .map(|(key, t)| (key.clone(), json!(t)))
        .collect();
    if !replacements.is_empty() {
        doc["replacements"] = Value::Object(replacements);
    }
    if !l.recordings.is_empty() {
        let mut recordings = serde_json::Map::new();
        let tracks = l.tracks().chain(shared.map(|(_, t)| t));
        for t in tracks.filter(|t| uses_resolver(&t.source)) {
            let key = t.key();
            if let Some(id) = l.recordings.get(&key).filter(|id| !device_key(id)) {
                recordings
                    .entry(key)
                    .or_insert_with(|| Value::String(id.clone()));
                if recordings.len() == l.recordings.len() {
                    break;
                }
            }
        }
        if !recordings.is_empty() {
            doc["recordings"] = Value::Object(recordings);
        }
    }
    doc
}

fn restore_files(from: &[Track], to: &mut Vec<Track>) {
    let count = from.iter().filter(|t| t.is_device_only()).count();
    if count == 0 {
        return;
    }
    let mut online = std::mem::take(to).into_iter();
    to.reserve(online.len() + count);
    for track in from {
        if track.is_device_only() {
            to.push(track.clone());
        } else if let Some(next) = online.next() {
            to.push(next);
        }
    }
    to.extend(online);
}

fn restore_lists(from: &[List], to: &mut Vec<List>) {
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

    let mut incoming = Incoming::deserialize(result).map_err(|_| msg::SYNC_ERROR)?;
    restore_files(&l.liked, &mut incoming.liked);
    restore_lists(&l.lists, &mut incoming.lists);
    incoming
        .replacements
        .retain(|key, track| shared_replacement(key, track));
    incoming
        .recordings
        .retain(|key, id| !device_key(key) && !device_key(id));
    let mut migrated = Vec::new();
    for (key, track) in &l.replacements {
        if shared_replacement(key, track) {
            continue;
        }
        if !incoming.replacements.contains_key(key) {
            incoming.replacements.insert(key.clone(), track.clone());
        } else if let Entry::Vacant(slot) = l.local_choices.entry(key.clone()) {
            slot.insert(track.clone());
            migrated.push(key.clone());
        }
    }
    let sent_recordings = &sent["recordings"];
    for (key, id) in &l.recordings {
        if sent_recordings.get(key).is_none() {
            incoming
                .recordings
                .entry(key.clone())
                .or_insert_with(|| id.clone());
        }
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
        for key in migrated {
            l.local_choices.remove(&key);
        }
        return Err(msg::LIBRARY_SAVE_ERROR.into());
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

    fn cloud_error(&mut self, action: Action, code: Option<&str>) -> &'static str {
        match code {
            Some("client") => msg::TELEGRAM_SETUP_REQUIRED,
            Some("private") => msg::SYNC_STOPPED,
            Some("wait") => msg::TELEGRAM_RETRY,
            Some("phone") => msg::PHONE_ERROR,
            Some("code") => msg::LOGIN_ERROR,
            Some("relogin") => {
                self.reauth = true;
                msg::TELEGRAM_RELOGIN
            }
            _ if action == Action::Link => LINK_ERROR,
            _ => msg::SYNC_ERROR,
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
            s.start(&self.ctx, Action::Sync, snapshot(&self.library));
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
        if task.action == Action::Link && result.is_some() {
            s.reauth = false;
            s.next_sync = None;
        } else if task.action == Action::Sync {
            s.next_sync = Some(Instant::now() + SYNC_INTERVAL);
        }
        self.ctx.request_repaint();
        let status = match (result, &task.snapshot) {
            (None, _) => s.cloud_error(task.action, value["error"].as_str()).into(),
            (Some(result), Some(sent)) => self.finish_sync(sent, result.take()),
            _ if s.linked => msg::SIGNED_IN.into(),
            _ => msg::SIGNED_OUT.into(),
        };
        self.services.cloud_status = status;
    }

    fn finish_sync(&mut self, sent: &Arc<Value>, result: Value) -> String {
        if self.dialog.is_some() || snapshot(&self.library) != **sent {
            self.services.next_sync = Some(Instant::now() + CHANGE_DELAY);
            return msg::LIBRARY_CHANGED.into();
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
            return msg::SYNC_ERROR.into();
        }
        self.services.previous = Some(if changed {
            Arc::new(result)
        } else {
            Arc::clone(sent)
        });
        msg::SYNCED.into()
    }
}

#[cfg(test)]
mod tests;
