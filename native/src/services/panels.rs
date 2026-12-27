use super::{
    playlist_file::{Preview, EXTENSIONS},
    sync::snapshot,
    Action, Services,
};
use crate::{
    app::{App, Dialog, Page},
    catalog::{data, root, warm_art},
    lang::{msg, tr},
    ui::{action_button, replace::Picker},
};
use eframe::egui::*;
use serde_json::{json, Value};

impl App {
    pub fn import_panel(&mut self, ui: &mut Ui) -> bool {
        let s = &mut self.services;
        ui.label(tr(msg::PLAYLIST_LINK_HINT));
        ui.small(tr(msg::SPOTIFY_IMPORT_HINT));
        if s.importing() {
            s.cancel_button(ui);
        } else if s.task.is_some() {
            ui.label(tr(msg::WAIT_FOR_TASK));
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
            s.reset_import();
        }
        let [preview] = s.previews.as_mut_slice() else {
            if s.previews.is_empty() {
                s.import_source(ui);
            } else {
                s.choose_playlist(ui);
            }
            return false;
        };
        let list = &mut preview.list;
        ui.text_edit_singleline(&mut list.name);
        ui.label(format!("{}: {}", tr(msg::WILL_ADD), list.tracks.len()));
        let can_create = !list.tracks.is_empty() && !list.name.trim().is_empty();
        if preview.missing_tracks(ui, &mut self.dialog) {
            let missing = json!(preview.missing);
            s.start(ui.ctx(), Action::Replace, missing);
        }
        if action_button(ui, msg::CREATE_PLAYLIST, can_create) {
            let list = s.previews.pop().unwrap().list;
            warm_art(&list.tracks);
            self.library.lists.push(list);
            s.link.clear();
            s.import_status = Default::default();
            self.go(Page::List(self.library.lists.len() - 1));
            return true;
        }
        false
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
        if s.importing() {
            ui.label(tr(msg::WAIT_FOR_TASK));
        } else if s.task.is_some() {
            if !s.prompt.is_empty() {
                s.telegram_prompt(ui);
            }
            s.cancel_button(ui);
        } else if s.linked && !s.reauth {
            ui.small(tr(msg::AUTO_SYNC));
            ui.horizontal_wrapped(|ui| {
                if ui.button(tr(msg::SYNC)).clicked() {
                    s.start(ui.ctx(), Action::Sync, snapshot(&self.library))
                }
                s.disconnect_button(ui);
            });
        } else {
            s.telegram_login(ui);
        }
        if !s.cloud_status.is_empty() {
            ui.label(tr(&s.cloud_status));
        }
    }
}

impl Preview {
    fn missing_tracks(&mut self, ui: &mut Ui, dialog: &mut Option<Dialog>) -> bool {
        if self.missing.is_empty() {
            return false;
        }
        let mut skip = None;
        ui.label(format!("{}: {}", tr(msg::NOT_FOUND), self.missing.len()));
        let replace_missing = ui
            .button(tr(msg::REPLACE_ALL))
            .on_hover_text(tr(msg::SEARCH_SOUNDCLOUD))
            .clicked();
        ui.spacing_mut().item_spacing.y = 5.;
        ScrollArea::vertical().max_height(160.).show_rows(
            ui,
            30.,
            self.missing.len(),
            |ui, range| {
                for i in range {
                    let name = &self.missing[i].1;
                    ui.horizontal(|ui| {
                        if ui
                            .button(tr(msg::REPLACE))
                            .on_hover_text(tr(msg::SEARCH_SOUNDCLOUD))
                            .clicked()
                        {
                            *dialog = Some(Picker::missing(i, name, ui.ctx()));
                        }
                        if ui.button(tr(msg::SKIP)).clicked() {
                            skip = Some(i)
                        }
                        ui.add(Label::new(name.as_str()).truncate())
                            .on_hover_text(name.as_str());
                    });
                }
            },
        );
        if let Some(i) = skip {
            self.skip_missing(i)
        }
        replace_missing && !self.missing.is_empty()
    }
}

impl Services {
    fn disconnect_button(&mut self, ui: &mut Ui) {
        if self.linked && ui.button(tr(msg::DISCONNECT)).clicked() {
            self.start(ui.ctx(), Action::Unlink, Value::Null);
        }
    }

    fn cancel_button(&mut self, ui: &mut Ui) {
        if ui.button(tr(msg::CANCEL)).clicked() {
            self.cancel();
        }
    }

    fn import_source(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            if action_button(ui, msg::IMPORT_ACTION, !self.link.trim().is_empty()) {
                self.start(ui.ctx(), Action::Import, json!(self.link))
            }
            if ui.button("CSV / JSON / M3U / M3U8").clicked() {
                if let Some(file) = rfd::FileDialog::new()
                    .add_filter("Spotify · CSV / JSON · M3U / M3U8", EXTENSIONS)
                    .pick_file()
                {
                    self.open_export(file, ui.ctx());
                }
            }
        });
    }

    fn choose_playlist(&mut self, ui: &mut Ui) {
        let mut selected = None;
        ScrollArea::vertical().max_height(190.).show(ui, |ui| {
            for (i, group) in self.previews.iter().enumerate() {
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
            self.previews.clear();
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
            if action_button(
                ui,
                msg::TELEGRAM_LOGIN,
                configured && !self.phone.trim().is_empty(),
            ) {
                let phone = std::mem::take(&mut self.phone);
                self.start(ui.ctx(), Action::Link, json!(phone))
            }
            self.disconnect_button(ui);
            ui.hyperlink_to(
                tr(msg::SETUP),
                "https://github.com/kitrochii/KiZplayer/blob/main/docs/services.md",
            );
        });
    }
}
