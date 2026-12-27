use super::{import::PLAYLIST_EXTENSIONS, sync::snapshot, Action, Services};
use crate::{
    app::{App, Page},
    catalog::{data, root, warm_art},
    lang::{msg, tr},
    ui::replace::Picker,
};
use eframe::egui::*;
use serde_json::{json, Value};

impl App {
    pub fn import_panel(&mut self, ui: &mut Ui) -> bool {
        let s = &mut self.services;
        ui.label(tr(msg::PLAYLIST_LINK_HINT));
        ui.small(tr(msg::SPOTIFY_IMPORT_HINT));
        if s.reading.is_some() {
            if ui.button(tr(msg::CANCEL)).clicked() {
                s.reading = None;
                s.import_status = Default::default();
            }
        } else if let Some(task) = &s.task {
            if task.action.is_import() {
                s.cancel_button(ui);
            } else {
                ui.label(tr(msg::WAIT_FOR_TASK));
            }
        } else if self.import_controls(ui) {
            return true;
        }
        ui.label(self.services.import_status.label().as_ref());
        false
    }

    fn import_controls(&mut self, ui: &mut Ui) -> bool {
        let s = &mut self.services;
        if ui
            .add(
                TextEdit::singleline(&mut s.link)
                    .hint_text("https://…")
                    .desired_width(f32::INFINITY),
            )
            .changed()
        {
            s.preview = None;
            s.choices.clear();
            s.import_status = Default::default();
        }
        let Some(list) = &mut s.preview else {
            if s.choices.is_empty() {
                s.import_source(ui);
            } else {
                s.choose_playlist(ui);
            }
            return false;
        };
        ui.text_edit_singleline(&mut list.name);
        ui.label(format!("{}: {}", tr(msg::WILL_ADD), list.tracks.len()));
        let can_create = !list.tracks.is_empty() && !list.name.trim().is_empty();
        self.missing_tracks(ui);
        if ui
            .add_enabled(can_create, Button::new(tr(msg::CREATE_PLAYLIST)))
            .clicked()
        {
            let list = self.services.preview.take().unwrap();
            warm_art(&list.tracks);
            self.library.lists.push(list);
            self.services.link.clear();
            self.go(Page::List(self.library.lists.len() - 1));
            return true;
        }
        false
    }

    fn missing_tracks(&mut self, ui: &mut Ui) {
        let s = &mut self.services;
        if s.missing.is_empty() {
            return;
        }
        let mut skip = None;
        ui.label(format!("{}: {}", tr(msg::NOT_FOUND), s.missing.len()));
        let replace_missing = ui
            .button(tr(msg::REPLACE_ALL))
            .on_hover_text(tr(msg::SEARCH_SOUNDCLOUD))
            .clicked();
        ui.spacing_mut().item_spacing.y = 5.;
        ScrollArea::vertical()
            .max_height(160.)
            .show_rows(ui, 30., s.missing.len(), |ui, range| {
                for i in range {
                    let name = &s.missing[i].1;
                    ui.horizontal(|ui| {
                        if ui
                            .button(tr(msg::REPLACE))
                            .on_hover_text(tr(msg::SEARCH_SOUNDCLOUD))
                            .clicked()
                        {
                            self.dialog = Some(Picker::missing(i, name, &self.ctx));
                        }
                        if ui.button(tr(msg::SKIP)).clicked() {
                            skip = Some(i)
                        }
                        ui.add(Label::new(name.as_str()).truncate())
                            .on_hover_text(name.as_str());
                    });
                }
            });
        if let Some(i) = skip {
            s.skip_missing(i)
        }
        if replace_missing && !s.missing.is_empty() {
            s.start(Action::Replace, json!(s.missing));
        }
    }

    pub fn services_panel(&mut self, ui: &mut Ui) {
        ui.heading("Discord RPC");
        ui.horizontal_wrapped(|ui| {
            ui.add(
                TextEdit::singleline(&mut self.library.discord_id)
                    .hint_text("Application ID")
                    .desired_width(165.)
                    .char_limit(20),
            );
            ui.hyperlink_to(
                tr(msg::CREATE_APP),
                "https://discord.com/developers/applications",
            );
        });
        ui.checkbox(&mut self.library.discord, tr(msg::DISCORD_ACTIVITY));
        if self.library.discord {
            ui.small(tr(self.presence.status()));
        }
        ui.separator();
        ui.heading("Telegram Cloud");
        ui.small(tr(msg::SYNC_DESCRIPTION));
        let s = &mut self.services;
        if !s.linked || s.reauth || s.task.as_ref().is_some_and(|t| t.action == Action::Link) {
            ui.small(tr(msg::TELEGRAM_SESSION_NOTICE));
            ui.small(tr(msg::ARCHIVE_NOTICE));
        }
        if let Some(task) = &s.task {
            if task.action.is_import() {
                ui.label(tr(msg::WAIT_FOR_TASK));
            } else {
                if !s.prompt.is_empty() {
                    s.telegram_prompt(ui);
                }
                s.cancel_button(ui);
            }
        } else if s.linked && !s.reauth {
            ui.small(tr(msg::AUTO_SYNC));
            ui.horizontal_wrapped(|ui| {
                if ui.button(tr(msg::SYNC)).clicked() {
                    s.start(Action::Sync, snapshot(&self.library))
                }
                if ui.button(tr(msg::DISCONNECT)).clicked() {
                    s.start(Action::Unlink, Value::Null)
                }
            });
        } else {
            s.telegram_login(ui);
        }
        if !s.cloud_status.is_empty() {
            ui.label(tr(&s.cloud_status));
        }
    }
}

impl Services {
    fn cancel_button(&mut self, ui: &mut Ui) {
        if ui.button(tr(msg::CANCEL)).clicked() {
            self.cancel();
        }
    }

    fn import_source(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    !self.link.trim().is_empty(),
                    Button::new(tr(msg::IMPORT_ACTION)),
                )
                .clicked()
            {
                self.start(Action::Import, json!(self.link))
            }
            if ui.button("CSV / JSON / M3U / M3U8").clicked() {
                if let Some(file) = rfd::FileDialog::new()
                    .add_filter("Spotify · CSV / JSON · M3U / M3U8", PLAYLIST_EXTENSIONS)
                    .pick_file()
                {
                    self.open_export(file);
                }
            }
        });
    }

    fn choose_playlist(&mut self, ui: &mut Ui) {
        let mut selected = None;
        ScrollArea::vertical().max_height(190.).show(ui, |ui| {
            for (i, group) in self.choices.iter().enumerate() {
                let name = &group.list.name;
                let n = group.list.tracks.len();
                if ui
                    .add_enabled(n > 0, Button::new(format!("{name} · {n}")))
                    .clicked()
                {
                    selected = Some(i);
                }
            }
        });
        if let Some(index) = selected {
            self.select_export(index);
        } else if ui.button(tr(msg::CANCEL)).clicked() {
            self.choices.clear();
        }
    }

    fn telegram_prompt(&mut self, ui: &mut Ui) {
        let hint = if self.prompt == "password" {
            msg::TWO_FACTOR_PASSWORD
        } else {
            msg::TELEGRAM_CODE
        };
        ui.label(tr(hint));
        ui.horizontal(|ui| {
            let field = ui.add(
                TextEdit::singleline(&mut self.answer)
                    .id_salt(&self.prompt)
                    .password(true)
                    .char_limit(256)
                    .desired_width(135.),
            );
            if !self.answer.is_empty()
                && (ui.button(tr(msg::CONTINUE)).clicked()
                    || field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)))
            {
                self.send_answer();
            }
        });
    }

    fn telegram_login(&mut self, ui: &mut Ui) {
        let configured = data().join("telegram-api.json").is_file()
            || root().join("native/telegram-api.json").is_file();
        if !configured {
            ui.label(tr(msg::TELEGRAM_SETUP_REQUIRED));
        }
        ui.horizontal_wrapped(|ui| {
            ui.add_enabled(
                configured,
                TextEdit::singleline(&mut self.phone)
                    .hint_text(tr(msg::PHONE))
                    .desired_width(148.)
                    .char_limit(24),
            );
            if ui
                .add_enabled(
                    configured && !self.phone.trim().is_empty(),
                    Button::new(tr(msg::TELEGRAM_LOGIN)),
                )
                .clicked()
            {
                let phone = std::mem::take(&mut self.phone);
                self.start(Action::Link, json!(phone))
            }
            if self.linked && ui.button(tr(msg::DISCONNECT)).clicked() {
                self.start(Action::Unlink, Value::Null)
            }
            ui.hyperlink_to(
                tr(msg::SETUP),
                "https://github.com/kitrochii/KiZplayer/blob/main/docs/services.md",
            );
        });
    }
}
