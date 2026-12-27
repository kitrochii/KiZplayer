use super::*;

impl App {
    fn eq_presets(&mut self, ui: &mut Ui) {
        use crate::equalizer::PRESETS;
        let eq = self.library.eq;
        let custom = self
            .library
            .active_preset
            .clone()
            .filter(|name| self.library.eq_presets.get(name) == Some(&eq));
        let title = custom.as_deref().unwrap_or_else(|| {
            PRESETS
                .iter()
                .find(|(_, gains)| *gains == eq)
                .map_or(tr("Вручную"), |(name, _)| tr(name))
        });
        ui.horizontal_wrapped(|ui| {
            ComboBox::from_id_salt("eq-presets")
                .width((ui.available_width() - 140.).clamp(130., 240.))
                .height(350.)
                .selected_text(title)
                .show_ui(ui, |ui| {
                    for &(name, gains) in PRESETS {
                        if ui
                            .selectable_label(custom.is_none() && eq == gains, tr(name))
                            .clicked()
                        {
                            self.library.eq = gains;
                            self.library.active_preset = None;
                        }
                    }
                    if !self.library.eq_presets.is_empty() {
                        ui.separator();
                        for (name, gains) in &self.library.eq_presets {
                            if ui
                                .selectable_label(custom.as_ref() == Some(name), name.as_str())
                                .clicked()
                            {
                                self.library.eq = *gains;
                                self.library.active_preset = Some(name.clone());
                            }
                        }
                    }
                });
            if ui.button(tr("Сохранить как…")).clicked() {
                self.preset_name = Some(String::new());
            }
            if let Some(name) = &custom {
                if ui.button(tr("Удалить")).clicked() {
                    self.library.eq_presets.remove(name);
                    self.library.active_preset = None;
                    self.dirty();
                }
            }
        });
        if let Some(mut name) = self.preset_name.take() {
            let mut close = false;
            ui.horizontal_wrapped(|ui| {
                ui.add(
                    TextEdit::singleline(&mut name)
                        .desired_width(135.)
                        .char_limit(26)
                        .hint_text(tr("Название")),
                );
                let key = name.trim();
                let allowed = !key.is_empty()
                    && !PRESETS.iter().any(|(n, _)| {
                        n.eq_ignore_ascii_case(key) || tr(n).eq_ignore_ascii_case(key)
                    });
                let label = if self.library.eq_presets.contains_key(key) {
                    "Перезаписать"
                } else {
                    "Сохранить"
                };
                if ui.add_enabled(allowed, Button::new(tr(label))).clicked() {
                    self.library.eq_presets.insert(key.into(), self.library.eq);
                    self.library.active_preset = Some(key.into());
                    self.dirty();
                    close = true;
                }
                close |= ui.button(tr("Отменить")).clicked();
            });
            if !close {
                self.preset_name = Some(name);
            }
        }
    }

    pub(super) fn sound_settings(&mut self, ui: &mut Ui) {
        let a = self.accent();
        ui.horizontal(|ui| {
            ui.heading(tr("Эквалайзер"));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button(tr("Сброс")).clicked() {
                    self.library.active_preset = None;
                    self.library.eq = [0; 5]
                }
            });
        });
        self.eq_presets(ui);
        ui.horizontal(|ui| {
            let w = (ui.available_width() - 32.) / 5.;
            for (i, hz) in crate::equalizer::HZ.into_iter().enumerate() {
                ui.allocate_ui_with_layout(vec2(w, 130.), Layout::top_down(Align::Center), |ui| {
                    let (r, b) = ui.allocate_exact_size(vec2(w, 130.), Sense::click_and_drag());
                    let b = b.on_hover_cursor(CursorIcon::ResizeVertical);
                    let c = r.center();
                    let gain = &mut self.library.eq[i];
                    if b.double_clicked() {
                        *gain = 0
                    } else if let Some(p) = b.interact_pointer_pos() {
                        *gain = ((c.y - p.y) * 12. / 39.).round().clamp(-12., 12.) as i8;
                    }
                    let dy = -(*gain as f32) * 39. / 12.;
                    fill(ui, at(c, 5., 83.), 3, rail(ui));
                    fill(ui, at(c + vec2(0., dy / 2.), 5., dy.abs() + 1.), 3, a);
                    fill(
                        ui,
                        at(c + vec2(0., dy), 24., 9.),
                        5,
                        if b.hovered() || b.dragged() {
                            fg(ui)
                        } else {
                            a
                        },
                    );
                    center(ui, c - vec2(0., 57.), &format!("{gain:+} dB"), 12., a);
                    let freq = if hz < 1000 {
                        format!("{hz} Hz")
                    } else {
                        format!("{} kHz", hz / 1000)
                    };
                    center(ui, c + vec2(0., 57.), &freq, 12., muted(ui));
                });
            }
        });
        self.deck.spectrum.eq.set(self.library.eq);
        ui.separator();
        ui.heading(tr("Качество загрузки"));
        ui.horizontal_wrapped(|ui| {
            for (i, name) in [tr("Лучшее"), "96 kbps", "64 kbps"].into_iter().enumerate() {
                ui.selectable_value(&mut self.library.quality, i as u8, name);
            }
        });
        ui.small(tr(
            "Для новых загрузок YouTube Music, SoundCloud и Bandcamp.",
        ));
    }
}
