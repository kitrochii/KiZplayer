use super::*;
use crate::ui::karaoke::{active_line, wrap};
use egui::cache::{ComputerMut, FrameCache};
use std::sync::Arc;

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
        if !self.lyrics.timed && !rows.is_empty() {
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
        let playing = self.playing();
        let mode = if !playing && pos == 0. {
            2
        } else {
            self.library.reveal
        };
        let Some((current, active)) = active_line(&self.lyrics, pos, self.deck.duration, mode)
        else {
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
}
