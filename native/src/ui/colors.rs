use super::*;

const PRESETS: [&str; 3] = [msg::TERMINAL, msg::PORCELAIN, msg::LINEN];

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Colors {
    pub background: C,
    text: C,
    pub accent: C,
}

pub(super) fn mix(a: C, b: C, t: f32) -> C {
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    C::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
}
fn luminance(c: C) -> f32 {
    let linear = |v: u8| {
        let x = v as f32 / 255.;
        if x <= 0.04045 {
            x / 12.92
        } else {
            ((x + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(c.r()) + 0.7152 * linear(c.g()) + 0.0722 * linear(c.b())
}
fn contrast(a: C, b: C) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}
pub(super) fn readable_tint(tint: C, background: C) -> C {
    let target = if luminance(background) > 0.179 {
        C::BLACK
    } else {
        C::WHITE
    };
    for step in 0..=20 {
        let c = mix(tint, target, step as f32 / 20.);
        if contrast(c, background) >= 4.5 {
            return c;
        }
    }
    target
}
#[test]
fn lyric_contrast_on_both_themes() {
    for bg in [C::WHITE, C::BLACK, C::from_gray(116)] {
        for color in [C::RED, C::YELLOW, C::BLUE] {
            assert!(contrast(readable_tint(color, bg), bg) >= 4.5);
        }
    }
}
pub(super) fn export_ink(c: C) -> C {
    if luminance(c) < 0.35 {
        mix(c, C::WHITE, 0.55)
    } else {
        c
    }
}
pub(super) fn fg(ui: &Ui) -> C {
    ui.visuals().text_color()
}
pub(super) fn bg(ui: &Ui) -> C {
    ui.visuals().panel_fill
}
pub(super) fn panel_color(ui: &Ui) -> C {
    ui.visuals().window_fill
}
pub(super) fn soft(ui: &Ui) -> C {
    ui.visuals().extreme_bg_color
}
pub(super) fn hover(ui: &Ui) -> C {
    ui.visuals().widgets.hovered.weak_bg_fill
}
pub(super) fn muted(ui: &Ui) -> C {
    mix(panel_color(ui), fg(ui), 0.74)
}
pub(super) fn rail(ui: &Ui) -> C {
    mix(panel_color(ui), fg(ui), 0.26)
}
pub(super) fn terminal_color(ui: &Ui) -> C {
    mix(
        bg(ui),
        if ui.visuals().dark_mode {
            C::BLACK
        } else {
            C::WHITE
        },
        0.55,
    )
}
fn rgb([r, g, b]: [u8; 3]) -> C {
    C::from_rgb(r, g, b)
}
fn channels(c: C) -> [u8; 3] {
    [c.r(), c.g(), c.b()]
}
impl From<&CustomTheme> for Colors {
    fn from(t: &CustomTheme) -> Self {
        Self {
            background: rgb(t.background),
            text: rgb(t.text),
            accent: rgb(t.accent),
        }
    }
}
impl Colors {
    fn panel(self) -> C {
        mix(self.background, self.text, 0.045)
    }
    pub fn selection(self) -> C {
        mix(self.panel(), self.accent, 0.19)
    }
    fn readable(self) -> bool {
        contrast(self.text, self.panel()) >= 5.5 && contrast(self.accent, self.panel()) >= 4.5
    }
    pub fn apply(self, ctx: &Context) {
        let id = Id::new("active-palette");
        if ctx.data_mut(|d| d.get_temp::<Self>(id)) == Some(self) {
            return;
        }
        ctx.data_mut(|d| d.insert_temp(id, self));
        let mut v = if luminance(self.background) > 0.179 {
            Visuals::light()
        } else {
            Visuals::dark()
        };
        v.panel_fill = self.background;
        v.window_fill = self.panel();
        v.extreme_bg_color = mix(self.panel(), self.text, 0.065);
        v.override_text_color = Some(self.text);
        v.hyperlink_color = self.accent;
        v.selection.bg_fill = self.selection();
        v.selection.stroke = Stroke::new(1.5_f32, self.text);
        v.text_cursor.stroke = v.selection.stroke;
        v.menu_corner_radius = 14.into();
        v.window_corner_radius = 16.into();
        v.window_stroke = Stroke::new(1_f32, mix(self.panel(), self.text, 0.22));
        let over = mix(self.panel(), self.accent, 0.14);
        for (w, color) in [
            (&mut v.widgets.inactive, v.extreme_bg_color),
            (&mut v.widgets.hovered, over),
            (&mut v.widgets.open, over),
            (&mut v.widgets.active, self.selection()),
        ] {
            w.corner_radius = 15.into();
            w.bg_stroke = Stroke::NONE;
            w.bg_fill = color;
            w.weak_bg_fill = color;
            w.fg_stroke.color = self.text;
        }
        ctx.set_visuals(v);
    }
}

#[derive(Clone)]
struct Draft {
    index: Option<usize>,
    theme: CustomTheme,
}
impl App {
    pub(super) fn colors(&self) -> Colors {
        match self.library.theme {
            1 => Colors {
                background: rgb([230, 235, 248]),
                text: rgb([26, 35, 63]),
                accent: rgb([69, 62, 161]),
            },
            2 => Colors {
                background: rgb([249, 242, 225]),
                text: rgb([55, 43, 33]),
                accent: rgb([14, 94, 83]),
            },
            i => {
                if let Some(t) = i
                    .checked_sub(PRESETS.len())
                    .and_then(|n| self.library.themes.get(n))
                {
                    return t.into();
                }
                let accent = ACCENTS[self.library.tint % ACCENTS.len()];
                let low = accent.r().min(accent.g()).min(accent.b());
                Colors {
                    background: rgb(channels(accent).map(|v| 14 + (v - low) / 10)),
                    text: rgb([240, 240, 251]),
                    accent,
                }
            }
        }
    }
    pub(super) fn theme_settings(&mut self, ui: &mut Ui) {
        ui.heading(tr(msg::THEMES));
        let id = ui.id().with("theme-draft");
        let mut draft = ui.data_mut(|d| d.get_temp::<Draft>(id));
        let before = self.colors();
        if draft.is_none() {
            ui.horizontal_wrapped(|ui| {
                for (i, name) in PRESETS
                    .iter()
                    .map(|n| tr(n))
                    .chain(self.library.themes.iter().map(|t| t.name.as_str()))
                    .enumerate()
                {
                    ui.selectable_value(&mut self.library.theme, i, name);
                }
            });
            if self.library.theme == 0 {
                ui.horizontal_wrapped(|ui| {
                    for (i, c) in ACCENTS.iter().enumerate() {
                        let mark = if self.accent() == *c { "•" } else { " " };
                        if ui
                            .add(
                                Button::new(RichText::new(mark).color(C::BLACK))
                                    .min_size(vec2(32., 32.))
                                    .corner_radius(16)
                                    .fill(*c),
                            )
                            .clicked()
                        {
                            self.library.tint = i;
                        }
                    }
                });
            }
            ui.horizontal_wrapped(|ui| {
                if ui.button(tr(msg::NEW_THEME)).clicked() {
                    let c = self.colors();
                    draft = Some(Draft {
                        index: None,
                        theme: CustomTheme {
                            name: String::new(),
                            background: channels(c.background),
                            text: channels(c.text),
                            accent: channels(c.accent),
                        },
                    });
                }
                if let Some(i) = self.library.theme.checked_sub(PRESETS.len()) {
                    if let Some(t) = self.library.themes.get(i) {
                        if ui.button(tr(msg::EDIT_THEME)).clicked() {
                            draft = Some(Draft {
                                index: Some(i),
                                theme: t.clone(),
                            });
                        }
                    }
                }
            });
        } else if let Some(mut edit) = draft.take() {
            let t = &mut edit.theme;
            ui.add(
                TextEdit::singleline(&mut t.name)
                    .char_limit(26)
                    .hint_text(tr(msg::NAME)),
            );
            ui.horizontal_wrapped(|ui| {
                for (name, value) in [
                    (msg::BACKGROUND, &mut t.background),
                    (msg::TEXT_COLOR, &mut t.text),
                    (msg::ACCENT, &mut t.accent),
                ] {
                    ui.horizontal(|ui| {
                        ui.color_edit_button_srgb(value);
                        ui.label(tr(name));
                    });
                }
            });
            let c = Colors::from(&*t);
            Frame::NONE
                .fill(c.background)
                .corner_radius(8)
                .inner_margin(10.)
                .show(ui, |ui| {
                    ui.set_min_width((ui.available_width() - 2.).max(0.));
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(40., 18.), Sense::hover());
                        for (i, h) in [5., 12., 16., 8., 14., 6., 10.].into_iter().enumerate() {
                            let p = r.left_bottom() + vec2(i as f32 * 6., -h);
                            ui.painter().rect_filled(
                                Rect::from_min_size(p, vec2(4., h)),
                                0,
                                c.accent,
                            );
                        }
                        ui.colored_label(c.accent, RichText::new("KiZplayer").monospace());
                    });
                    ui.colored_label(
                        c.text,
                        format!("{} — {}", self.current.artist, self.current.title),
                    );
                });
            if !c.readable() {
                ui.label(tr(msg::LOW_CONTRAST));
            }
            let mut close = false;
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(
                        c.readable() && !t.name.trim().is_empty(),
                        Button::new(tr(msg::SAVE)),
                    )
                    .clicked()
                {
                    let i = edit.index.unwrap_or(self.library.themes.len());
                    if i == self.library.themes.len() {
                        self.library.themes.push(t.clone())
                    } else {
                        self.library.themes[i] = t.clone()
                    }
                    self.library.theme = PRESETS.len() + i;
                    close = true;
                }
                if ui.button(tr(msg::CANCEL)).clicked() {
                    close = true
                }
                if let Some(i) = edit.index {
                    if ui.button(tr(msg::DELETE_THEME)).clicked() {
                        self.library.themes.remove(i);
                        self.library.theme = 0;
                        close = true;
                    }
                }
            });
            if !close {
                draft = Some(edit)
            }
        }
        ui.data_mut(|d| {
            if let Some(edit) = draft {
                d.insert_temp(id, edit)
            } else {
                d.remove::<Draft>(id)
            }
        });
        if before != self.colors() {
            self.big_art = None;
            self.dirty();
            ui.ctx().request_repaint();
        }
    }
}
