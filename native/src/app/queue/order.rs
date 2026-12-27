use std::{
    collections::HashSet,
    hash::{BuildHasher, RandomState},
};

#[derive(Default, Clone, serde::Serialize, serde::Deserialize)]
pub(in crate::app) struct ShuffleHistory {
    pub(in crate::app) back: Vec<usize>,
    pub(in crate::app) forward: Vec<usize>,
}

impl ShuffleHistory {
    pub(super) fn peek_forward(&self, current: usize) -> Option<usize> {
        self.forward.iter().rev().copied().find(|&i| i != current)
    }

    pub(super) fn visit(
        &mut self,
        current: Option<usize>,
        by: isize,
        played: bool,
    ) -> Option<usize> {
        let (from, to) = if by < 0 {
            (&mut self.back, &mut self.forward)
        } else {
            (&mut self.forward, &mut self.back)
        };
        // После остановки текущий трек может остаться на вершине истории.
        while current.is_some() && from.last().copied() == current {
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
fn preload_and_skip_agree_when_history_ends_on_current_row() {
    let mut history = ShuffleHistory {
        forward: vec![7, 5, 5],
        ..Default::default()
    };
    assert_eq!(history.peek_forward(5), Some(7));
    assert_eq!(history.forward, [7, 5, 5]);
    assert_eq!(history.visit(Some(5), 1, true), Some(7));
    assert_eq!(history.peek_forward(7), None);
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

pub(super) fn advance_shuffled(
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

pub(super) fn next_index(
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
