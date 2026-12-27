use super::*;
use egui::cache::{ComputerMut, FrameCache};
use std::sync::Arc;

pub(in crate::ui) fn reveal(line: &str, fraction: f64, mode: usize) -> String {
    revealed(line, fraction, mode).to_owned()
}

fn revealed(line: &str, fraction: f64, mode: usize) -> &str {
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

pub(in crate::ui) fn wrap(s: &str, limit: usize) -> Vec<String> {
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

#[derive(Default)]
struct Wrapper;

type WrapCache = FrameCache<Arc<[String]>, Wrapper>;

impl ComputerMut<(&str, usize), Arc<[String]>> for Wrapper {
    fn compute(&mut self, (text, limit): (&str, usize)) -> Arc<[String]> {
        wrap(text, limit).into()
    }
}

fn focus_context(
    cache: &mut WrapCache,
    rows: &[(f64, String)],
    current: usize,
    limit: usize,
    capacity: usize,
) -> (usize, usize) {
    let mut height = |row: &(f64, String)| cache.get((row.1.as_str(), limit)).len().max(1);
    let mut first = current;
    let mut used = height(&rows[current]);
    while first > 0 && used < capacity / 2 {
        first -= 1;
        used += height(&rows[first]);
    }
    let mut last = current;
    for row in &rows[current + 1..] {
        let n = height(row);
        if used + n > capacity {
            break;
        }
        last += 1;
        used += n;
    }
    let offset = if current < capacity && last == rows.len() - 1 {
        let lines = used + rows[..first].iter().map(height).sum::<usize>();
        capacity.saturating_sub(lines) / 2
    } else {
        0
    };
    (last, offset)
}

impl App {
    pub(super) fn terminal_lines(&mut self, ui: &mut Ui, r: Rect, size: f32, focused: bool, a: C) {
        let active_ink = if self.library.adaptive_lyrics {
            a
        } else {
            ink(ui, a, 0.34)
        };
        let past = ink(ui, a, 0.66).gamma_multiply(0.80);
        let pos = self.pos();
        let size = (size * self.library.scale).clamp(9., 18.);
        let pitch = size * 1.14;
        let limit = ((r.width() - size) / (size * 0.56)).floor() as usize;
        let rows = &self.lyrics.lines;
        if rows.is_empty() {
            let msg = if self.lyrics.source.is_empty() {
                msg::FIND_MISSING_LYRICS
            } else {
                &self.lyrics.source
            };
            ui.painter().with_clip_rect(r).text(
                r.center(),
                Align2::CENTER_CENTER,
                wrap(tr(msg), limit).join("\n"),
                mono(size, false),
                past,
            );
            return;
        }
        if !self.lyrics.timed {
            let mut area = child(ui, r, "plain");
            ScrollArea::vertical()
                .id_salt(self.current.key())
                .show(&mut area, |ui| {
                    ui.vertical_centered(|ui| {
                        for (_, line) in rows {
                            ui.label(
                                RichText::new(line)
                                    .font(mono(size, false))
                                    .color(ink(ui, a, 0.55)),
                            );
                        }
                    });
                });
            return;
        }
        let current = rows.partition_point(|line| line.0 <= pos).saturating_sub(1);
        let (start, text) = &rows[current];
        let end = rows
            .get(current + 1)
            .map(|s| s.0)
            .unwrap_or(self.deck.duration);
        let duration = ((end - start) * 0.82).clamp(0.15, 6.);

        let playing = self.playing();
        let active = if !playing && pos == 0. {
            text.as_str()
        } else {
            revealed(text, (pos - start) / duration, self.library.reveal)
        };
        let mut y = r.bottom() - pitch * 0.55;
        let mut last = current;
        if focused {
            let capacity = ((r.height() / pitch - 1.).floor() as usize).max(1);
            let (end, offset) = ui.ctx().memory_mut(|mem| {
                focus_context(
                    mem.caches.cache::<WrapCache>(),
                    rows,
                    current,
                    limit,
                    capacity,
                )
            });
            last = end;
            y -= offset as f32 * pitch;
        }
        let mut jump = None;
        let mut cursor = true;
        let painter = ui.painter().with_clip_rect(r);
        for i in (0..=last).rev() {
            let selected = i == current;
            if selected && last > current {
                y -= pitch * 0.4;
            }
            let text = if selected { active } else { &rows[i].1 };
            let text = if text.trim().is_empty() { "♪" } else { text };
            let wrapped = ui
                .ctx()
                .memory_mut(|mem| mem.caches.cache::<WrapCache>().get((text, limit)));
            for part in wrapped.iter().rev() {
                if y < r.top() + size * 0.32 {
                    break;
                }
                let width = (part.chars().count() as f32
                    + if selected && cursor { 1. } else { 0. })
                    * size
                    * 0.55;
                let x = match self.library.align {
                    0 => r.left(),
                    2 => r.right() - width,
                    _ => r.center().x - width / 2.,
                };
                let line = at(pos2(r.center().x, y), r.width(), pitch);
                let b = ui
                    .interact(
                        line,
                        ui.id().with(("lyric", i, y.to_bits())),
                        Sense::click(),
                    )
                    .on_hover_cursor(CursorIcon::PointingHand);
                let bounds = painter.text(
                    pos2(x, y),
                    Align2::LEFT_CENTER,
                    part,
                    mono(size, selected),
                    if selected || b.hovered() {
                        active_ink
                    } else {
                        past
                    },
                );
                if selected && cursor {
                    if !playing || pos.fract() < 0.74 {
                        painter.rect_filled(
                            at(
                                pos2(bounds.right() + size * 0.29, y),
                                size * 0.46,
                                size * 0.96,
                            ),
                            0,
                            a,
                        );
                    }
                    cursor = false;
                }
                if b.clicked() {
                    jump = Some(rows[i].0)
                }
                y -= pitch;
            }
            if selected {
                y -= pitch * 0.55
            }
            if y < r.top() {
                break;
            }
        }
        if let Some(t) = jump {
            self.seek(t)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
            let part = revealed(text, fraction, mode);
            assert_eq!(part, expected);
            assert_eq!(part.as_ptr(), text.as_ptr());
        }
        assert_eq!(revealed("", 0., 1), "");
    }

    #[test]
    fn wrapping_is_shared_across_frames_until_unused() {
        let mut cache = WrapCache::default();
        let key = ("два слова", 6);
        let first = cache.get(key);
        assert_eq!(&*first, ["два", "слова"]);
        cache.evict_cache();
        assert!(Arc::ptr_eq(&first, &cache.get(key)));
        assert_eq!(&*cache.get((key.0, 10)), ["два слова"]);
        assert_eq!(&*cache.get(("другой текст", 6)), ["другой", "текст"]);
        cache.evict_cache();
        cache.evict_cache();
        assert!(!Arc::ptr_eq(&first, &cache.get(key)));
    }

    #[test]
    fn focus_accounts_for_multiline_and_blank_rows() {
        let rows = ["два слова", "", "три", "четыре", "пять"].map(|s| (0., s.to_owned()));
        let mut cache = WrapCache::default();
        assert_eq!(focus_context(&mut cache, &rows, 0, 6, 3), (1, 0));
        assert_eq!(focus_context(&mut cache, &rows, 2, 6, 4), (4, 0));
        assert_eq!(focus_context(&mut cache, &rows, 4, 6, 10), (4, 2));
        assert_eq!(focus_context(&mut cache, &rows, 1, 6, 10), (4, 2));
        assert_eq!(focus_context(&mut cache, &rows, 4, 6, 2), (4, 0));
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
