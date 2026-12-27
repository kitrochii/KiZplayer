use super::{App, Page, ShuffleHistory};
use crate::catalog::{data, Track};
use std::{borrow::Cow, collections::HashSet, fs};

#[derive(serde::Serialize, serde::Deserialize)]
struct LocalSession<'a> {
    page: Page,
    solo: bool,
    studio: bool,
    query: Cow<'a, str>,
    results: Cow<'a, [Track]>,
    queue: Cow<'a, [Track]>,
    cursor: Option<usize>,
    shuffled: Cow<'a, HashSet<usize>>,
    #[serde(default)]
    history: Cow<'a, ShuffleHistory>,
    current: Cow<'a, Track>,
    position: f64,
}

impl App {
    pub(super) fn restore_session(&mut self) {
        let session = fs::read(data().join("session.json"))
            .ok()
            .and_then(|b| serde_json::from_slice::<LocalSession>(&b).ok());
        let Some(session) = session else {
            self.queue = self.tracks().to_vec();
            return;
        };
        self.page = match session.page {
            Page::List(n) if n >= self.library.lists.len() => Page::Liked,
            page => page,
        };
        self.studio = session.studio;
        self.solo = session.solo;
        self.query = session.query.into_owned();
        self.results = session.results.into_owned();
        self.queue = session.queue.into_owned();
        let len = self.queue.len();
        self.cursor = session.cursor.filter(|&i| i < len);
        self.history = session.history.into_owned();
        self.history.back.retain(|&i| i < len);
        self.history.forward.retain(|&i| i < len);
        self.shuffled = session.shuffled.into_owned();
        self.shuffled.retain(|&i| i < len);
        let selected = self.cursor.map(|i| self.library.selected(&self.queue[i]));
        if let Some(track) = selected.filter(|t| !t.same(&session.current)) {
            self.current = track.clone();
        } else {
            self.current = session.current.into_owned();
            self.resume = session.position.clamp(0., self.current.duration as f64);
        }
    }

    pub fn save_session(&self) -> bool {
        let state = LocalSession {
            page: self.page,
            solo: self.solo,
            studio: self.studio,
            query: Cow::Borrowed(&self.query),
            results: Cow::Borrowed(&self.results),
            queue: Cow::Borrowed(&self.queue),
            cursor: self.cursor,
            shuffled: Cow::Borrowed(&self.shuffled),
            history: Cow::Borrowed(&self.history),
            current: Cow::Borrowed(&self.current),
            position: self.pos(),
        };
        crate::storage::json(&data().join("session.json"), &state).is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn legacy_queue_roundtrips_without_history() {
        let track = Track::demo();
        let old = json!({
            "page": "Queue", "solo": true, "studio": false,
            "query": "Музыка", "results": [track], "queue": [track,track],
            "cursor": 1, "shuffled": [0], "current": track, "position": 3.25
        });
        let mut state: LocalSession =
            serde_json::from_slice(&serde_json::to_vec(&old).unwrap()).unwrap();
        assert_eq!(state.queue.len(), 2);
        assert!(state.history.back.is_empty());
        let queue = state.queue.into_owned();
        state.queue = Cow::Borrowed(&queue);
        let mut saved = serde_json::to_value(state).unwrap();
        let history = saved.as_object_mut().unwrap().remove("history").unwrap();
        assert_eq!(history, json!({"back":[],"forward":[]}));
        assert_eq!(saved, old);
    }
}
