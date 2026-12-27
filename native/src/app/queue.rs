mod order;

use super::{App, Page};
use crate::catalog::{self, uses_resolver, Library, Repeat, Res, Track};
use crate::lang::msg;
pub(super) use order::ShuffleHistory;
use order::{advance_shuffled, next_index};
use std::{collections::HashSet, path::PathBuf, sync::Arc, thread};

fn refresh_queue(queue: &mut Vec<Track>, rows: &[Track]) -> bool {
    let mut same_order = queue.len() == rows.len();
    queue.truncate(rows.len());
    for (old, row) in queue.iter_mut().zip(rows) {
        if old != row {
            same_order &= old.same(row);
            *old = row.clone();
        }
    }
    queue.extend_from_slice(&rows[queue.len()..]);
    same_order
}

impl App {
    pub fn enqueue(&mut self, track: Track) {
        self.queue.push(track);
        self.upcoming = None;
    }

    pub fn cycle_repeat(&mut self) {
        self.library.repeat = self.library.repeat.next();
        self.upcoming = None;
        self.dirty();
    }

    pub fn reset_shuffle(&mut self) {
        self.history = Default::default();
        self.shuffled.clear();
        self.upcoming = None;
    }
    fn sync_queue(&mut self) -> bool {
        if self.page == Page::Queue {
            return true;
        }
        let mut queue = std::mem::take(&mut self.queue);
        let same_order = refresh_queue(&mut queue, self.tracks());
        self.queue = queue;
        same_order
    }

    pub fn play_row(&mut self, index: usize) {
        if self.sync_queue() && self.library.shuffle {
            if self.cursor != Some(index) {
                self.history.forward.clear();
                self.history
                    .visit(self.cursor, 1, !self.busy && self.error.is_empty());
                self.shuffled.extend(self.cursor);
                self.shuffled.remove(&index);
                self.upcoming = None;
            }
        } else {
            self.reset_shuffle();
        }
        self.cursor = Some(index);
        let selected = self.library.selected(&self.queue[index]);
        if self.current.same(selected) && self.deck.active() {
            self.toggle();
        } else {
            self.start_exact(selected.clone());
        }
    }

    pub(super) fn start_list(&mut self, index: usize) {
        self.reset_shuffle();
        self.sync_queue();
        self.start_row(index);
    }

    fn start_row(&mut self, index: usize) {
        self.cursor = Some(index);
        self.start_exact(self.library.selected(&self.queue[index]).clone());
    }

    pub fn shuffle_play(&mut self) {
        if let Some(index) = next_index(self.tracks().len(), None, 1, true, Some(&HashSet::new())) {
            self.library.shuffle = true;
            if self.library.repeat == Repeat::One {
                self.library.repeat = Repeat::Off;
            }
            self.start_list(index);
            self.dirty();
        } else {
            self.notify(msg::EMPTY_LIST)
        }
    }
    pub(super) fn prepare_next(&mut self) {
        if self.upcoming.is_some()
            || !uses_resolver(&self.current.source)
            || self.queue.len() < 2
            || self.library.repeat == Repeat::One
            || self.cache.is_some()
            || !self.playing()
            || self.pos() < 2.
        {
            return;
        }
        let Some(cursor) = self.cursor else { return };

        let shuffle = self.library.shuffle;
        let replay = if shuffle {
            self.history.peek_forward(cursor)
        } else {
            None
        };
        let index = replay.or_else(|| {
            next_index(
                self.queue.len(),
                Some(cursor),
                1,
                self.library.repeat == Repeat::All,
                shuffle.then_some(&self.shuffled),
            )
        });
        self.upcoming = Some(Upcoming::new(index, &self.queue, &self.library));
    }

    pub(super) fn take_preload(
        &mut self,
        track: &Track,
        recording: &str,
    ) -> Option<thread::JoinHandle<Res<PathBuf>>> {
        let prepared = self.upcoming.take()?.download?;
        (prepared.track.same(track)
            && prepared.settings == PreloadSettings::new(&self.library, recording))
        .then_some(prepared.job)
    }

    pub fn step(&mut self, by: isize) {
        self.advance(by, false)
    }
    pub(super) fn advance(&mut self, by: isize, automatic: bool) {
        self.advance_from(by, automatic, self.error.is_empty() && !self.busy)
    }
    pub(super) fn advance_from(&mut self, by: isize, automatic: bool, played: bool) {
        if automatic && self.library.repeat == Repeat::One {
            self.start_exact(self.current.clone());
            return;
        }
        let cursor = self
            .cursor
            .or_else(|| self.queue.iter().position(|t| t.same(&self.current)));
        let random = self.library.shuffle;
        let visited = if random {
            self.history.visit(cursor, by, played)
        } else {
            None
        };
        let wrap = !automatic || self.library.repeat == Repeat::All;
        let index = visited.or_else(|| {
            if random && by == 1 {
                let planned = self.upcoming.as_ref().and_then(|p| p.index);
                advance_shuffled(self.queue.len(), cursor, wrap, &mut self.shuffled, planned)
            } else {
                next_index(self.queue.len(), cursor, by, wrap, None)
            }
        });
        if let Some(index) = index {
            let skipped = self.skipped;
            self.start_row(index);
            self.automatic = automatic;
            if automatic {
                self.skipped = skipped;
            }
        } else {
            self.upcoming = None;
            self.shuffled.clear()
        }
    }
}

fn preload(library: &Library, raw: &Track) -> Option<Preload> {
    let track = library.selected(raw);
    if !uses_resolver(&track.source) {
        return None;
    }
    let quality = library.quality;
    let recording = library.recording(track);
    let next = Arc::new(track.clone());
    Some(Preload {
        track: Arc::clone(&next),
        settings: PreloadSettings::new(library, &recording),
        job: thread::spawn(move || catalog::download(&next, quality, &recording)),
    })
}

#[derive(PartialEq, Debug)]
struct PreloadSettings {
    quality: u8,
    recording: String,
    proxy: u16,
    direct: bool,
    fallback: bool,
}
impl PreloadSettings {
    fn new(l: &Library, recording: &str) -> Self {
        Self {
            quality: l.quality,
            recording: recording.into(),
            proxy: l.proxy_port,
            direct: l.direct,
            fallback: l.fallback,
        }
    }
}
pub(super) struct Upcoming {
    index: Option<usize>,
    download: Option<Preload>,
}
impl Upcoming {
    fn new(index: Option<usize>, queue: &[Track], library: &Library) -> Self {
        let download = index.and_then(|i| preload(library, &queue[i]));
        Self { index, download }
    }
}

struct Preload {
    track: Arc<Track>,
    settings: PreloadSettings,
    job: thread::JoinHandle<Res<PathBuf>>,
}
#[test]
fn queue_reuses_unchanged_rows_and_preserves_history_on_metadata_edits() {
    let mut rows = vec![
        Track::demo(),
        Track::local("example.mp3".into()),
        Track::demo(),
    ];
    let mut queue = Vec::new();
    assert!(!refresh_queue(&mut queue, &rows));
    let title = queue[0].title.as_ptr();
    assert!(refresh_queue(&mut queue, &rows));
    rows[1].image = "new.jpg".into();
    assert!(refresh_queue(&mut queue, &rows));
    assert_eq!(queue, rows);
    assert_eq!(queue[0].title.as_ptr(), title);
    rows.swap(0, 1);
    assert!(!refresh_queue(&mut queue, &rows));
    assert_eq!(queue, rows);
    assert!(!refresh_queue(&mut queue, &rows[..1]));
    assert_eq!(queue, &rows[..1]);
    assert!(!refresh_queue(&mut queue, &[]));
    assert!(queue.is_empty());
}

#[test]
fn preload_identity_includes_recording_and_network() {
    let mut l = Library::default();
    let first = PreloadSettings::new(&l, "sc:1");
    assert_ne!(first, PreloadSettings::new(&l, "sc:2"));
    l.direct = true;
    assert_ne!(first, PreloadSettings::new(&l, "sc:1"));
    l.direct = false;
    l.proxy_port = 8080;
    assert_ne!(first, PreloadSettings::new(&l, "sc:1"));
}

#[test]
fn planned_local_row_wins_even_without_preload() {
    let library = Library::default();
    let queue = [
        Track::demo(),
        Track::local("example.mp3".into()),
        Track::demo(),
    ];
    let planned = Upcoming::new(Some(1), &queue, &library);
    assert!(planned.download.is_none());
    let mut seen = HashSet::new();
    assert_eq!(
        advance_shuffled(3, Some(0), false, &mut seen, planned.index),
        Some(1)
    );
    assert_eq!(seen, HashSet::from([0]));
    assert_eq!(
        advance_shuffled(3, Some(1), false, &mut seen, None),
        Some(2)
    );
}
