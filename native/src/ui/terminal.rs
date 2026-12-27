mod artwork;
mod lyrics;

use super::*;
pub(super) use artwork::raster;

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

pub(super) fn captions(enabled: bool) -> (&'static str, &'static str) {
    if enabled {
        ("COVER", "LYRICS")
    } else {
        ("", "")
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

fn regions(outer: Rect, h: f32, collapsed: bool, focused: bool) -> (Rect, Option<Rect>, Rect) {
    let (x, y) = (outer.left(), outer.top());
    let (width, height) = (outer.width(), outer.height());
    let info_h = info_height(h);
    let mut info = rect(x, outer.bottom() - info_h, width, info_h);
    let available = info.top() - y - 13.;
    let right = |side, gap, h| rect(x + side + gap, y, width - side - gap, h);
    if collapsed {
        if h < 320. {
            let side = height.min((width - 13.) / 2.);
            return (rect(x, y, side, height), None, right(side, 13., height));
        }
        return (rect(x, y, width, available), None, info);
    }
    let spread = width >= 360.
        && (focused && width >= height * 0.84 || width >= 465. && width >= height * 1.12);
    let (cover, lyric) = if spread {
        let side = available.clamp(150., width * 0.46);
        info.set_width(side);
        (rect(x, y, side, available), right(side, 13., height))
    } else if compact(h) {
        let side = available.min(width - 150.);
        (
            rect(x, y + (available - side) / 2., side, side),
            right(side, 10., available),
        )
    } else {
        let cover = rect(x, y, width, width.min(info.top() - y - 90.));
        let lyric = rect(
            x,
            cover.bottom() + 13.,
            width,
            info.top() - cover.bottom() - 26.,
        );
        (cover, lyric)
    };
    (cover, Some(lyric), info)
}

impl App {
    pub(super) fn terminal(&mut self, ui: &mut Ui, panel: Rect, focused: bool) {
        let a = self.accent();
        if !self.solo {
            fill(ui, panel, 16, panel_color(ui));
        }
        let screen = panel.shrink(RIM);
        let background = terminal_color(ui);
        fill(ui, screen, 0, background);
        let outer = screen.shrink(INSET);
        let text_size = (outer.width() * 0.036).clamp(12.5, 14.);
        let missing = self.lyrics.missing();
        let hidden = self.library.hide_lyrics;
        let (cover, lyric, info) = regions(outer, panel.height(), hidden || missing, focused);
        let (cover_label, lyric_label) = captions(self.library.captions);
        frame(ui, cover, cover_label, text_size, a);
        let size = (cover.height() - 13.).min(cover.width() - 13.);
        self.artwork(ui, at(cover.center(), size, size), a);
        if let Some(lyric) = lyric {
            let a = self.lyric_accent(background);
            frame(ui, lyric, lyric_label, text_size, a);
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
        let search = missing && !hidden;
        let (label, hint) = if search {
            (tr(msg::FIND), msg::FIND_LYRICS_MANUALLY)
        } else if hidden {
            ("+ LRC", msg::SHOW_LYRICS)
        } else {
            ("− LRC", msg::HIDE_LYRICS)
        };
        let button = hit(ui, toggle).on_hover_text(tr(hint));
        fill(ui, toggle, 0, background);
        ui.painter().text(
            toggle.center(),
            Align2::CENTER_CENTER,
            label,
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
        let title = self.current.display_title();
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
            crate::APP_NAME,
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
