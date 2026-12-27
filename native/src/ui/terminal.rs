use super::*;

const ICE: C = C::from_rgb(197, 219, 255);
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

// Build the cell grid once per artwork, density and style. Reuse the texture for every frame.
pub(super) fn raster(src: &image::RgbaImage, style: usize, n: u32) -> ColorImage {
    use image::imageops::{resize, FilterType};
    if style == 6 {
        return ColorImage::from_rgba_unmultiplied(
            [src.width() as usize, src.height() as usize],
            src.as_raw(),
        );
    }
    let side = if style == 1 { n / 2 } else { n };
    let grid = resize(src, side, side, FilterType::Triangle);
    if style == 0 {
        return ColorImage::from_rgba_unmultiplied([side as usize; 2], grid.as_raw());
    }
    const GLYPHS: [[u8; 7]; 8] = [
        [0, 0, 0, 0, 0, 4, 0],
        [0, 4, 4, 0, 4, 4, 0],
        [0, 0, 0, 31, 0, 0, 0],
        [0, 0, 31, 0, 31, 0, 0],
        [0, 4, 4, 31, 4, 4, 0],
        [0, 17, 10, 4, 10, 17, 0],
        [10, 10, 31, 10, 31, 10, 10],
        [14, 17, 23, 21, 23, 16, 15],
    ];
    let mut out = ColorImage::new([side as usize * 8; 2], C::BLACK);
    let luminance = |x: u32, y: u32| {
        let [r, g, b, _] = grid.get_pixel(x.min(side - 1), y.min(side - 1)).0;
        (r as i32 * 3 + g as i32 * 6 + b as i32) / 10
    };
    for (x, y, p) in grid.enumerate_pixels() {
        let [r, g, b, _] = p.0;
        let l = luminance(x, y);
        let edge = ((l - luminance(x + 1, y)).abs() + (l - luminance(x, y + 1)).abs()).min(255);
        let bright = |v: u8| (v as f32 * 1.3 + 12.) as u8;
        let color = C::from_rgb(bright(r), bright(g), bright(b));
        for j in 0..8usize {
            for i in 0..8usize {
                let value = match style {
                    1 if i < 7 && j < 7 => C::from_rgb(r & 0xe0, g & 0xe0, b & 0xe0),
                    2 if j < 7 && i < 7 && GLYPHS[l as usize / 32][j] & (64 >> i) != 0 => color,
                    3 if (i as i32 - 3).pow(2) + (j as i32 - 3).pow(2) <= 3 + l / 22 => color,
                    4 if (((i + j) % 8) as i32) < l / 33 || l > 165 && (i + 8 - j) % 4 == 0 => ICE,
                    5 => {
                        let tone = |v: u8| {
                            ((v as i32 * 2 - l).clamp(0, 255) / 2 + edge * 2).clamp(0, 255) as u8
                        };
                        C::from_rgb(tone(r), tone(g), tone(b))
                    }
                    _ => C::BLACK,
                };
                out[(x as usize * 8 + i, y as usize * 8 + j)] = value
            }
        }
    }
    out
}

pub(super) fn reveal(line: &str, fraction: f64, mode: usize) -> String {
    if mode == 2 || fraction >= 1. {
        return line.into();
    }
    let n = line.chars().count();
    let count = ((fraction.max(0.) * n as f64).ceil() as usize).max(1);
    let mut visible: String = line.chars().take(count).collect();
    if mode == 1 && !visible.ends_with(char::is_whitespace) {
        visible.extend(line.chars().skip(count).take_while(|c| !c.is_whitespace()))
    }
    visible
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
impl App {
    fn artwork(&mut self, ui: &mut Ui, r: Rect) {
        let key = self.current.key();
        let style = self.library.art % ART.len();
        let n = self.library.density.clamp(22, 94);
        let tag = style * 1000 + n as usize;
        if let Some(img) = self.artwork_cache.get(&key).map(|c| &c.image) {
            if !self
                .big_art
                .as_ref()
                .is_some_and(|(k, t, _)| k == &key && *t == tag)
            {
                let mut pixels = raster(img, style, n);
                if style == 4 {
                    let color = export_ink(self.accent());
                    for pixel in &mut pixels.pixels {
                        if *pixel == ICE {
                            *pixel = color;
                        }
                    }
                }
                let options = if style < 2 {
                    TextureOptions::NEAREST
                } else {
                    TextureOptions::LINEAR
                };
                self.big_art = Some((
                    key,
                    tag,
                    self.ctx.load_texture("terminal-art", pixels, options),
                ))
            }
            Image::from_texture(&self.big_art.as_ref().unwrap().2).paint_at(ui, r)
        } else {
            if self.needs_cover(&self.current, &key) {
                self.request_cover(&self.current.clone());
            }
            for j in 0..25 {
                let d = r.width() / 35.;
                let dot = (d - 2.).max(d * 0.6);
                let height = (j as f32 * 0.61).sin() * 0.38 + 0.55;
                for k in 0..(height * 12.) as i32 {
                    let offset = vec2((j - 12) as f32 * d, (k as f32 - height * 6.) * d);
                    fill(ui, at(r.center() + offset, dot, dot), 0, self.accent());
                }
            }
        }
        if hit(ui, r)
            .on_hover_text(format!("{} · {}", tr(ART[style]), tr(msg::CHANGE_STYLE)))
            .clicked()
        {
            self.cycle()
        }
    }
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
        // A wide, manually expanded pane needs the same side-by-side layout as focus mode.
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
            // Timed lines retain their own seek targets above the background.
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
    pub(super) fn lyric_accent(&mut self, background: C) -> C {
        let theme = self.accent();
        if !self.library.adaptive_lyrics {
            return theme;
        }
        let key = self.current.key();
        let Some(art) = self.artwork_cache.get(&key).map(|c| &c.image) else {
            return theme;
        };
        if let Some((id, base, tint)) = &self.lyric_tint {
            if *id == key && *base == theme {
                return readable_tint(*tint, background);
            }
        }
        let tint = export::artwork_accent(art).unwrap_or(theme);
        self.lyric_tint = Some((key, theme, tint));
        readable_tint(tint, background)
    }
    fn terminal_lines(&mut self, ui: &mut Ui, r: Rect, size: f32, focused: bool, a: C) {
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
        let active = if !self.playing() && pos == 0. {
            text.clone()
        } else {
            reveal(text, (pos - start) / duration, self.library.reveal)
        };
        let mut y = r.bottom() - pitch * 0.55;
        // Fill the focus pane with context on both sides, including at the first line.
        let mut last = current;
        if focused {
            let capacity = ((r.height() / pitch - 1.).floor() as usize).max(1);
            let active_lines = wrap(text, limit).len().max(1);
            let mut above = active_lines;
            for (_, line) in rows[..current].iter().rev() {
                if above >= capacity / 2 {
                    break;
                }
                above += wrap(line, limit).len().max(1);
            }
            let mut below = 0;
            for (_, line) in &rows[current + 1..] {
                let n = wrap(line, limit).len().max(1);
                if above + below + n > capacity {
                    break;
                }
                last += 1;
                below += n;
            }
            if current < capacity && last == rows.len() - 1 {
                let lines = rows[..current]
                    .iter()
                    .map(|(_, s)| wrap(s, limit).len().max(1))
                    .sum::<usize>()
                    + active_lines
                    + below;
                y -= (capacity.saturating_sub(lines) as f32 * 0.5).floor() * pitch;
            }
        }
        let mut jump = None;
        let mut cursor = true;
        let painter = ui.painter().with_clip_rect(r);
        for i in (0..=last).rev() {
            let selected = i == current;
            if selected && last > current {
                y -= pitch * 0.4;
            }
            let text = if selected { &active } else { &rows[i].1 };
            let text = if text.trim().is_empty() { "♪" } else { text };
            let wrapped = wrap(text, limit);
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
                    if !self.playing() || pos.fract() < 0.74 {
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
