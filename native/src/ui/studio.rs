use super::*;

mod sound;

impl App {
    pub(super) fn studio_panel(&mut self, ui: &mut Ui, r: Rect) {
        let mut area = child(ui, r, "studio");
        let names = [
            msg::SOUND,
            msg::STYLE,
            msg::LYRICS,
            msg::VIDEO,
            msg::SERVICES,
            msg::SYSTEM,
        ];
        let columns = if r.width() < 420. { 3 } else { 6 };
        area.spacing_mut().item_spacing.y = 5.;
        for (row, group) in names.chunks(columns).enumerate() {
            let (bar, _) = area.allocate_exact_size(vec2(r.width(), 33.), Sense::hover());
            let selected = self.studio_tab.wrapping_sub(row * columns);
            let choice = area
                .push_id(row, |ui| tabs(ui, bar, group, selected, self.tint()))
                .inner;
            if let Some(i) = choice {
                self.studio_tab = row * columns + i;
            }
        }
        area.add_space(7.);
        ScrollArea::vertical()
            .id_salt(("settings", self.studio_tab))
            .auto_shrink([false, false])
            .show(&mut area, |ui| {
                ui.spacing_mut().item_spacing = vec2(8., 10.);
                ui.spacing_mut().button_padding = vec2(12., 6.);
                ui.spacing_mut().interact_size.y = 29.;
                ui.visuals_mut().selection.bg_fill = self.tint();
                match self.studio_tab {
                    0 => self.sound_settings(ui),
                    1 => self.appearance_settings(ui),
                    3 => self.export_panel(ui),
                    4 => self.connection_settings(ui),
                    5 => self.system_settings(ui),
                    _ => self.lyrics_settings(ui),
                }
            });
        if ui.input(|i| i.pointer.any_released() || i.key_pressed(Key::Enter)) {
            self.dirty()
        }
    }

    fn connection_settings(&mut self, ui: &mut Ui) {
        ui.heading(tr(msg::CONNECTION));
        ui.horizontal_wrapped(|ui| {
            if ui.button(tr(msg::NETWORK)).clicked() {
                self.dialog = Some(Dialog::Network)
            }
            if ui.button(tr(msg::BROWSER_LOGIN)).clicked() {
                self.dialog = Some(Dialog::Accounts);
            }
        });
        ui.separator();
        self.services_panel(ui);
    }

    fn system_settings(&mut self, ui: &mut Ui) {
        let a = self.accent();
        let (changed, install) = self.updates.panel(ui, &mut self.library.auto_update, a);
        if changed {
            self.dirty();
        }
        if install {
            if !self.save_session() {
                self.notify(msg::LIBRARY_SAVE_ERROR);
            } else if self.save_library() {
                self.updates.install(ui.ctx());
            }
        }
        ui.separator();
        ui.heading(tr(msg::INTERFACE));
        ui.checkbox(&mut self.library.captions, tr(msg::CAPTIONS));
        ui.checkbox(&mut self.library.animations, tr(msg::ANIMATIONS));
        ui.horizontal_wrapped(|ui| {
            ui.label(tr(msg::ZOOM));
            let screen = ui.ctx().screen_rect().size() * ui.ctx().zoom_factor();
            let max = zoom_limit(screen);
            let current = ui.ctx().zoom_factor() / BASE_ZOOM;
            if ui.button("−").clicked() {
                self.zoom_pending = true;
                self.library.zoom = (current - 0.1).max(0.9)
            }
            if ui
                .button(format!("{:.0}%", current * 100.))
                .on_hover_text("Ctrl + 0")
                .clicked()
            {
                self.zoom_pending = true;
                self.library.zoom = 1.
            }
            if ui.button("+").clicked() {
                self.zoom_pending = true;
                self.library.zoom = (current + 0.1).min(max)
            }
            ui.small("Ctrl + / −");
        });
        ui.separator();
        ui.heading(tr(msg::PANELS));
        ui.horizontal_wrapped(|ui| {
            for (value, text) in [
                (0., msg::AUTO),
                (0.4, "40 / 60"),
                (0.5, "50 / 50"),
                (0.6, "60 / 40"),
            ] {
                ui.selectable_value(&mut self.library.cover_share, value, tr(text));
            }
        });
        ui.checkbox(&mut self.library.flip, tr(msg::SWAP_PANELS));
    }

    fn appearance_settings(&mut self, ui: &mut Ui) {
        self.theme_settings(ui);
        ui.separator();
        ui.heading(tr(msg::COVER));
        ui.horizontal_wrapped(|ui| {
            for (i, name) in ART.iter().enumerate() {
                ui.selectable_value(&mut self.library.art, i, tr(name));
            }
        });
        ui.add(Slider::new(&mut self.library.density, 22..=94).text(tr(msg::GRID_WIDTH)));
        ui.horizontal_wrapped(|ui| {
            if ui.button(tr(msg::PICK_IMAGE)).clicked() {
                self.choose_cover(false)
            }
            if self.library.custom_art.contains_key(&self.current.key())
                && ui.button(tr(msg::RESTORE_COVER)).clicked()
            {
                self.choose_cover(true)
            }
        });
    }

    fn lyrics_settings(&mut self, ui: &mut Ui) {
        ui.heading(tr(msg::LYRICS));
        if ui
            .checkbox(
                &mut self.library.adaptive_lyrics,
                tr(msg::MATCH_LYRICS_COLOR),
            )
            .changed()
        {
            self.dirty();
        }
        if ui
            .checkbox(&mut self.library.hide_lyrics, tr(msg::HIDE_LYRICS))
            .changed()
        {
            self.dirty();
        }
        if ui
            .checkbox(&mut self.library.auto_lyrics, tr(msg::AUTO_LYRICS))
            .changed()
        {
            if !self.finder.pending
                && (self.lyrics.missing() || self.lyrics.source == msg::LOOKING_FOR_LYRICS)
            {
                self.refresh_lyrics(false);
            }
            self.dirty();
        }
        ui.horizontal_wrapped(|ui| {
            for (i, s) in [msg::BY_LETTER, msg::BY_WORD, msg::WHOLE_LINE]
                .iter()
                .enumerate()
            {
                ui.selectable_value(&mut self.library.reveal, i, tr(s));
            }
        });
        ui.horizontal(|ui| {
            for (i, s) in [msg::ALIGN_LEFT, msg::ALIGN_CENTER, msg::ALIGN_RIGHT]
                .iter()
                .enumerate()
            {
                ui.selectable_value(&mut self.library.align, i, tr(s));
            }
        });
        ui.add(Slider::new(&mut self.library.scale, 0.8..=1.45).text(tr(msg::TEXT_SIZE)));
        ui.horizontal_wrapped(|ui| {
            if ui.button(tr(msg::OPEN_LYRICS)).clicked() {
                self.import_lyrics()
            }
            if ui.button(tr(msg::ALL_LYRICS)).clicked() {
                self.dialog = Some(Dialog::Lyrics)
            }
            if ui
                .add_enabled(!self.finder.pending, Button::new(tr(msg::AUTO_SEARCH)))
                .clicked()
            {
                self.refresh_lyrics(true)
            }
        });
    }
}
