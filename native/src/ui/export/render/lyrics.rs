use super::{block, text, FontArc, Job, RgbImage, CENTER, DARK, WIDTH};
use crate::ui::terminal::{reveal, wrap};

pub(super) struct LyricLayout {
    top: u32,
    bottom: u32,
    pub(super) side: u32,
    font_size: f32,
    limit: usize,
    previous: Option<LyricState>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct LyricState {
    row: usize,
    visible_bytes: usize,
    cursor: bool,
}

impl LyricLayout {
    pub(super) fn new(top: u32, height: u32, side: u32, font_size: f32) -> Self {
        Self {
            top,
            bottom: top + height,
            side,
            font_size,
            limit: ((side - 40) as f32 / (font_size * 0.56)) as usize,
            previous: None,
        }
    }

    pub(super) fn draw(
        &mut self,
        job: &Job,
        canvas: &mut RgbImage,
        font: &FontArc,
        t: f64,
        dur: f64,
    ) {
        let rows = &job.words.lines;
        if rows.is_empty() {
            return;
        }
        let step = dur / rows.len() as f64;
        let current = if job.words.timed {
            rows.partition_point(|l| l.0 <= t).saturating_sub(1)
        } else {
            ((t / step) as usize).min(rows.len() - 1)
        };
        let time = |i: usize| {
            if job.words.timed {
                rows.get(i).map(|s| s.0).unwrap_or(dur)
            } else {
                i as f64 * step
            }
        };
        let fraction =
            (t - time(current)) / ((time(current + 1) - time(current)) * 0.82).clamp(0.15, 6.);
        let shown = reveal(&rows[current].1, fraction, job.mode);
        let state = LyricState {
            row: current,
            visible_bytes: shown.len(),
            cursor: t.fract() < 0.74,
        };
        if self.previous == Some(state) {
            return;
        }
        self.previous = Some(state);
        block(
            canvas,
            (WIDTH - self.side) / 2 + 3,
            self.top + 14,
            self.side - 6,
            self.bottom - self.top - 18,
            DARK,
        );
        let colors = job.lyric_colors.as_ref().unwrap_or(&job.colors);
        let sz = self.font_size;
        let mut y = self.bottom as f32 - sz * 0.88;
        for i in (0..=current).rev() {
            let s = if i == current { shown } else { &rows[i].1 };
            let parts = wrap(if s.is_empty() { "♪" } else { s }, self.limit);
            for (k, line) in parts.iter().rev().enumerate() {
                if y < self.top as f32 + 15. + sz * 0.45 {
                    return;
                }
                let w = line.chars().count() as f32 * sz * 0.55;
                let span = (self.side as f32 - w) * 0.5 - 18.;
                let cx = CENTER
                    + match job.align {
                        0 => -span,
                        2 => span,
                        _ => 0.,
                    };
                text(
                    canvas,
                    font,
                    line,
                    cx,
                    y,
                    sz,
                    if i == current {
                        colors.text
                    } else {
                        colors.dim
                    },
                );
                if i == current && k == 0 && state.cursor {
                    block(
                        canvas,
                        (cx + w / 2. + 1.) as u32,
                        (y - sz * 0.5) as u32,
                        (sz * 0.42) as u32,
                        sz as u32,
                        colors.accent,
                    )
                }
                y -= sz * 1.14;
            }
            if i == current {
                y -= sz * 0.55
            }
        }
    }
}
