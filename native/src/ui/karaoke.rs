use crate::catalog::Lyrics;

pub(super) fn active_line(
    words: &Lyrics,
    pos: f64,
    duration: f64,
    mode: usize,
) -> Option<(usize, &str)> {
    let rows = &words.lines;
    let last = rows.len().checked_sub(1)?;
    let (index, start, end) = if words.timed {
        let i = rows.partition_point(|line| line.0 <= pos).saturating_sub(1);
        (
            i,
            rows[i].0,
            rows.get(i + 1).map_or(duration, |line| line.0),
        )
    } else {
        let step = duration / rows.len() as f64;
        let i = ((pos / step) as usize).min(last);
        (i, i as f64 * step, (i + 1) as f64 * step)
    };
    let fraction = (pos - start) / ((end - start) * 0.82).clamp(0.15, 6.);
    Some((index, reveal(&rows[index].1, fraction, mode)))
}

fn reveal(line: &str, fraction: f64, mode: usize) -> &str {
    if mode == 2 || fraction >= 1. {
        return line;
    }
    let count = ((fraction.max(0.) * line.chars().count() as f64).ceil() as usize).max(1);
    let mut chars = line.chars();
    let Some(last) = chars.nth(count - 1) else {
        return line;
    };
    let rest = chars.as_str();
    let mut end = line.len() - rest.len();
    if mode == 1 && !last.is_whitespace() {
        end += rest.find(char::is_whitespace).unwrap_or(rest.len());
    }
    &line[..end]
}

pub(super) fn wrap(s: &str, limit: usize) -> Vec<String> {
    let mut rows = Vec::new();
    let mut current = String::new();
    let mut width = 0;
    let limit = limit.max(1);
    for word in s.split_whitespace() {
        if width > 0 && width + word.chars().count() + 1 > limit {
            rows.push(std::mem::take(&mut current));
            width = 0;
        }
        if width > 0 {
            current.push(' ');
            width += 1;
        }
        for ch in word.chars() {
            if width == limit {
                rows.push(std::mem::take(&mut current));
                width = 0;
            }
            current.push(ch);
            width += 1;
        }
    }
    if !current.is_empty() {
        rows.push(current)
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timing_respects_timestamps_and_evenly_spaces_plain_text() {
        let mut words = Lyrics::default();
        assert_eq!(active_line(&words, 0., 8., 0), None);
        words.lines = vec![(1., "ночь".into()), (3., "день".into())];
        assert_eq!(active_line(&words, 3., 8., 0), Some((0, "ночь")));
        words.timed = true;
        assert_eq!(active_line(&words, 0., 8., 0), Some((0, "н")));
        assert_eq!(active_line(&words, 3., 8., 0), Some((1, "д")));
        assert_eq!(active_line(&words, 8., 8., 0), Some((1, "день")));
    }

    #[test]
    fn visible_prefix_borrows_unicode_without_splitting_words() {
        let text = "🦀А  Б\t題";
        for (fraction, mode, expected) in [
            (-0.1, 0, "🦀"),
            (0., 1, "🦀А"),
            (0.32, 1, "🦀А "),
            (0.65, 1, "🦀А  Б"),
            (1., 0, text),
            (0.1, 2, text),
        ] {
            let part = reveal(text, fraction, mode);
            assert_eq!(part, expected);
            assert_eq!(part.as_ptr(), text.as_ptr());
        }
        assert_eq!(reveal("", 0., 1), "");
    }

    #[test]
    fn karaoke_keeps_unicode_and_word_boundaries() {
        assert_eq!(reveal("ночь в мае", 0.2, 0), "но");
        assert_eq!(reveal("ночь в мае", 0.2, 1), "ночь");
        assert_eq!(reveal("ночь в мае", 0.2, 2), "ночь в мае");
        assert_eq!(wrap("ночь в мае", 6), ["ночь в", "мае"]);
        assert_eq!(
            wrap("   мир  длинноеслово  я", 4),
            ["мир", "длин", "ноес", "лово", "я"]
        );
        assert_eq!(wrap("а🦀б", 1), ["а", "🦀", "б"]);
        assert!(wrap("   ", 0).is_empty());
    }
}
