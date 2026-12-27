use super::{App, Page};
use crate::catalog::{self, Library, Repeat, Res, Track};
use crate::lang::msg;
use std::{
    collections::HashSet,
    hash::{BuildHasher, RandomState},
    path::PathBuf,
    thread,
};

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
    pub fn select_row(&mut self, index: usize) {
        let same_queue = self.library.shuffle
            && (self.page == Page::Queue
                || self.queue.len() == self.tracks().len()
                    && self.queue.iter().zip(self.tracks()).all(|(a, b)| a.same(b)));
        if same_queue {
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
        if self.page != Page::Queue {
            self.queue = self.tracks().to_vec();
        }
        self.cursor = Some(index);
    }
    pub fn shuffle_play(&mut self) {
        if let Some(index) = next_index(self.tracks().len(), None, 1, true, Some(&HashSet::new())) {
            self.library.shuffle = true;
            self.reset_shuffle();
            self.cursor = None;
            if self.library.repeat == Repeat::One {
                self.library.repeat = Repeat::Off;
            }
            self.select_row(index);
            self.start(self.queue[index].clone());
            self.dirty();
        } else {
            self.notify(msg::EMPTY_LIST)
        }
    }
    pub(super) fn prepare_next(&mut self) {
        if self.upcoming.is_some()
            || !matches!(self.current.source.as_str(), "sp" | "yt" | "sc" | "bc")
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
        let replay = self
            .history
            .forward
            .last()
            .copied()
            .filter(|&i| shuffle && i != cursor);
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
            self.cursor = Some(index);
            let skipped = self.skipped;
            self.start(self.queue[index].clone());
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
    if !matches!(track.source.as_str(), "sp" | "yt" | "sc" | "bc") {
        return None;
    }
    let quality = library.quality;
    let next = track.clone();
    let recording = library.recording(&next);
    Some(Preload {
        track: track.clone(),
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
    track: Track,
    settings: PreloadSettings,
    job: thread::JoinHandle<Res<PathBuf>>,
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
#[derive(Default, Clone, serde::Serialize, serde::Deserialize)]
pub(super) struct ShuffleHistory {
    pub(super) back: Vec<usize>,
    pub(super) forward: Vec<usize>,
}

impl ShuffleHistory {
    fn visit(&mut self, current: Option<usize>, by: isize, played: bool) -> Option<usize> {
        let (from, to) = if by < 0 {
            (&mut self.back, &mut self.forward)
        } else {
            (&mut self.forward, &mut self.back)
        };
        // После остановки текущий трек может остаться на вершине истории.
        if current.is_some() && from.last().copied() == current {
            from.pop();
        }
        let previous = from.pop();
        if let Some(i) = current.filter(|_| played) {
            if to.last() != Some(&i) {
                if to.len() >= 512 {
                    to.remove(0);
                }
                to.push(i);
            }
        }
        previous
    }
}

#[test]
fn shuffle_retraces_played_rows_in_both_directions() {
    let mut history = ShuffleHistory::default();
    assert_eq!(history.visit(Some(3), 1, true), None);
    assert_eq!(history.visit(Some(8), 1, false), None);
    assert_eq!(history.visit(Some(5), 1, true), None);
    assert_eq!(history.visit(Some(1), -1, true), Some(5));
    let mut history: ShuffleHistory =
        serde_json::from_slice(&serde_json::to_vec(&history).unwrap()).unwrap();
    assert_eq!(history.visit(Some(5), -1, true), Some(3));
    assert_eq!(history.visit(Some(3), 1, true), Some(5));
    assert_eq!(history.visit(Some(5), 1, true), Some(1));
    assert_eq!(history.visit(Some(1), 1, true), None);
    assert_eq!(history.visit(Some(1), -1, true), Some(5));
    assert_eq!(
        next_index(6, Some(3), -1, true, Some(&HashSet::new())),
        Some(2)
    );
}

fn advance_shuffled(
    n: usize,
    current: Option<usize>,
    wrap: bool,
    seen: &mut HashSet<usize>,
    planned: Option<usize>,
) -> Option<usize> {
    let choice = planned.or_else(|| next_index(n, current, 1, wrap, Some(seen)));
    seen.extend(current);
    if seen.len() >= n {
        seen.clear();
        if choice.is_some() && n > 1 {
            seen.extend(current);
        }
    }
    choice
}

fn next_index(
    n: usize,
    current: Option<usize>,
    by: isize,
    wrap: bool,
    shuffled: Option<&HashSet<usize>>,
) -> Option<usize> {
    if n == 0 {
        return None;
    }
    if let Some(seen) = shuffled.filter(|_| by > 0) {
        let used = seen.len() + usize::from(current.is_some_and(|i| !seen.contains(&i)));
        let restart = used >= n;
        if restart && !wrap {
            return None;
        }
        let remaining = if restart {
            n - usize::from(n > 1 && current.is_some())
        } else {
            n - used
        };
        let eligible =
            |i: &usize| (n == 1 || Some(*i) != current) && (restart || !seen.contains(i));
        let rng = RandomState::new();
        // Пока свободных строк много, обычно достаточно одной пробы без обхода очереди.
        for trial in 0..4 {
            let i = rng.hash_one(trial) as usize % n;
            if eligible(&i) {
                return Some(i);
            }
        }
        return (0..n)
            .filter(eligible)
            .nth(rng.hash_one(4) as usize % remaining);
    }
    let target = current
        .map(|i| i as isize)
        .unwrap_or(if by < 0 { 0 } else { -1 })
        + by;
    if !wrap && target >= n as isize {
        return None;
    }
    Some(target.rem_euclid(n as isize) as usize)
}

#[test]
fn playlist_boundaries() {
    assert_eq!(next_index(2, Some(1), 1, false, None), None);
    assert_eq!(next_index(2, Some(1), 1, true, None), Some(0));
    let mut seen = HashSet::new();
    let mut i = Some(0);
    for _ in 1..5 {
        i = advance_shuffled(5, i, false, &mut seen, None);
        assert!(!seen.contains(&i.unwrap()));
    }
    assert_eq!(advance_shuffled(5, i, false, &mut seen, None), None);
    assert_ne!(advance_shuffled(5, i, true, &mut seen, None), i);
    let old: Library = serde_json::from_str(r#"{"repeat":true}"#).unwrap();
    assert_eq!(old.repeat, Repeat::One);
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

#[test]
fn peeking_is_read_only_even_at_repeat_boundary() {
    for n in 1..=16 {
        let mut seen: HashSet<usize> = (1..n).collect();
        assert_eq!(next_index(n, Some(0), 1, false, Some(&seen)), None);
        let plan = next_index(n, Some(0), 1, true, Some(&seen));
        assert!(plan.is_some_and(|index| index < n && (n == 1 || index != 0)));
        assert_eq!(seen.len(), n - 1);
        assert_eq!(advance_shuffled(n, Some(0), true, &mut seen, plan), plan);
        assert_eq!(seen.len(), usize::from(n > 1));
    }
}

#[test]
fn shuffle_visits_every_row_once_with_or_without_preload() {
    for n in [2, 3, 7, 30, 512] {
        let mut current = Some(n / 2);
        let mut seen = HashSet::new();
        let mut played = HashSet::from([n / 2]);
        for i in 1..n {
            let plan = if i % 2 == 0 {
                next_index(n, current, 1, false, Some(&seen))
            } else {
                None
            };
            current = advance_shuffled(n, current, false, &mut seen, plan);
            assert!(played.insert(current.unwrap()));
        }
        assert_eq!(played.len(), n);
        assert_eq!(advance_shuffled(n, current, false, &mut seen, None), None);
        assert!(seen.is_empty());
    }
}
