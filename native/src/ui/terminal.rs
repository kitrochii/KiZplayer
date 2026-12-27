mod artwork;
mod lyrics;

use super::*;
pub(super) use artwork::raster;
pub(super) use lyrics::{reveal, wrap};

const RIM: f32 = 8.;
const INSET: f32 = 8.;
const PAD: f32 = RIM + INSET;

fn info_height(h: f32) -> f32 {
    (h * 0.155).max(74.)
}

fn compact(h: f32) -> bool {
    h < 425.
}

pub(super) fn panel_width(limit: f32, h: f32, hidden: bool) -> f32 {
    let remaining = h - 2. * PAD - info_height(h) - 13.;
    let width = if hidden && h < 320. {
        2. * (h - 2. * PAD) + 13.
    } else if hidden {
        remaining.max(245.)
    } else if compact(h) {
        (remaining * 2.6 + 10.).max(330.)
    } else {
        remaining - (h * 0.16).max(69.) - 13.
    };
    (width + 2. * PAD).min(limit)
}

fn ink(ui: &Ui, a: C, k: f32) -> C {
    mix(fg(ui), a, k)
}

fn mono(size: f32, strong: bool) -> FontId {
    if strong {
        FontId::new(size, FontFamily::Name("strong".into()))
    } else {
        FontId::monospace(size)
    }
}

fn frame(ui: &Ui, r: Rect, name: &str, size: f32, a: C) {
    ui.painter().rect_stroke(
        r,
        5,
        Stroke::new(1_f32, a.gamma_multiply(0.39)),
        StrokeKind::Inside,
    );
    if !name.is_empty() {
        let p = r.center_top();
        fill(
            ui,
            at(p, name.len() as f32 * size * 0.56 + 14., size + 1.),
            0,
            terminal_color(ui),
        );
        ui.painter().text(
            p,
            Align2::CENTER_CENTER,
            name,
            mono(size, true),
            ink(ui, a, 0.72),
        );
    }
}

impl App {
    pub(super) fn terminal(&mut self, ui: &mut Ui, panel: Rect, focused: bool) {
        let a = self.accent();
        if !self.solo {
            fill(ui, panel, 16, panel_color(ui));
        }
        let h = panel.height();
        let compact = compact(h);
        let info_h = info_height(h);
        let screen = panel.shrink(RIM);
        fill(ui, screen, 0, terminal_color(ui));
        let outer = screen.shrink(INSET);
        let width = outer.width();
        let text_size = (width * 0.036).clamp(12.5, 14.);
        let mut info = rect(outer.left(), outer.bottom() - info_h, width, info_h);
        // Вручную расширенная панель использует ту же раскладку, что и режим фокуса.
        let missing = self.lyrics.missing();
        let collapsed = self.library.hide_lyrics || missing;
        let spread = !collapsed
            && width >= 360.
            && (focused && width >= outer.height() * 0.84
                || width >= 465. && width >= outer.height() * 1.12);
        let (cover, lyric) = if spread {
            let side = (info.top() - outer.top() - 13.).clamp(150., width * 0.46);
            info.set_width(side);
            (
                rect(
                    outer.left(),
                    outer.top(),
                    side,
                    info.top() - outer.top() - 13.,
                ),
                rect(
                    outer.left() + side + 13.,
                    outer.top(),
                    width - side - 13.,
                    outer.height(),
                ),
            )
        } else if collapsed && h < 320. {
            let side = outer.height().min((width - 13.) / 2.);
            info = rect(
                outer.left() + side + 13.,
                outer.top(),
                width - side - 13.,
                outer.height(),
            );
            (
                rect(outer.left(), outer.top(), side, outer.height()),
                Rect::NOTHING,
            )
        } else if collapsed {
            (
                rect(
                    outer.left(),
                    outer.top(),
                    width,
                    info.top() - outer.top() - 13.,
                ),
                Rect::NOTHING,
            )
        } else if compact {
            let height = info.top() - outer.top() - 13.;
            let side = height.min(width - 150.);
            (
                rect(outer.left(), outer.top() + (height - side) / 2., side, side),
                rect(
                    outer.left() + side + 10.,
                    outer.top(),
                    width - side - 10.,
                    height,
                ),
            )
        } else {
            let cover = rect(
                outer.left(),
                outer.top(),
                width,
                width.min(info.top() - outer.top() - 90.),
            );
            let lyric = rect(
                outer.left(),
                cover.bottom() + 13.,
                width,
                info.top() - cover.bottom() - 26.,
            );
            (cover, lyric)
        };
        frame(
            ui,
            cover,
            if self.library.captions { "COVER" } else { "" },
            text_size,
            a,
        );
        let size = (cover.height() - 13.).min(cover.width() - 13.);
        self.artwork(ui, at(cover.center(), size, size));
        if !collapsed {
            let a = self.lyric_accent(terminal_color(ui));
            frame(
                ui,
                lyric,
                if self.library.captions { "LYRICS" } else { "" },
                text_size,
                a,
            );
            // Строки с тайм-кодами обрабатывают нажатие поверх фона.
            if hit(ui, lyric.expand(3.))
                .on_hover_text(tr(msg::MANAGE_LYRICS))
                .clicked()
            {
                self.dialog = Some(Dialog::Lyrics);
            }
            self.terminal_lines(ui, lyric.shrink2(vec2(8., 6.)), text_size, focused, a);
        }
        let anchor = if cover.width() < 150. {
            cover.center_bottom()
        } else {
            cover.right_top() - vec2(30., 0.)
        };
        let toggle = at(anchor, 48., 18.);
        let hidden = self.library.hide_lyrics;
        let search = missing && !hidden;
        let button = hit(ui, toggle).on_hover_text(tr(if search {
            msg::FIND_LYRICS_MANUALLY
        } else if hidden {
            msg::SHOW_LYRICS
        } else {
            msg::HIDE_LYRICS
        }));
        fill(ui, toggle, 0, terminal_color(ui));
        ui.painter().text(
            toggle.center(),
            Align2::CENTER_CENTER,
            if search {
                tr(msg::FIND)
            } else if hidden {
                "+ LRC"
            } else {
                "− LRC"
            },
            mono(11., true),
            if button.hovered() { fg(ui) } else { a },
        );
        if button.clicked() && search {
            self.dialog = Some(Dialog::Lyrics);
        } else if button.clicked() {
            self.library.hide_lyrics = !hidden;
            self.dirty();
        }
        self.track_info(ui, info, text_size, a);
    }

    fn track_info(&mut self, ui: &mut Ui, info: Rect, text_size: f32, a: C) {
        frame(ui, info, "", text_size, a);
        let width = info.width();
        let title = format!("{} — {}", self.current.artist, self.current.title);
        let title_size = text_size
            .min((width - 12.) / (title.chars().count().max(1) as f32 * 0.56))
            .max(9.);
        ui.painter().with_clip_rect(info.shrink(3.)).text(
            info.center_top() + vec2(0., text_size * 0.99),
            Align2::CENTER_CENTER,
            title,
            mono(title_size, true),
            ink(ui, a, 0.28),
        );
        let bars = rect(
            info.left() + width * 0.09,
            info.top() + text_size * 1.85,
            width * 0.82,
            info.height() - text_size * 4.75,
        );
        let levels = self.deck.spectrum.bands(self.playing());
        let d = bars.width() / levels.len() as f32;
        let pos = self.pos();
        for (i, amp) in levels.iter().enumerate() {
            let height = *amp;
            let px = (height * bars.height()).round().max(1.);
            fill(
                ui,
                rect(bars.left() + i as f32 * d, bars.bottom() - px, d + 0.1, px),
                0,
                a,
            );
        }
        let ts = text_size;
        let y = info.bottom() - ts * 1.96;
        let times = format!("{}  /  {}", clock(pos), clock(self.deck.duration));
        ui.painter().text(
            pos2(info.center().x, y),
            Align2::CENTER_CENTER,
            times,
            mono(ts, true),
            ink(ui, a, 0.65),
        );
        ui.painter().text(
            info.center_bottom() - vec2(0., ts * 0.8),
            Align2::CENTER_CENTER,
            "KiZplayer",
            mono(ts, true),
            a,
        );
        if hit(ui, info)
            .on_hover_text(tr(msg::REPLACE_TRACK))
            .clicked()
        {
            self.dialog = Some(replace::Picker::alternate(
                &self.current,
                self.replacement_query(),
                &self.ctx,
            ))
        }
    }
}
