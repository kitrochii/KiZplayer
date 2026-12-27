use super::{import::PLAYLIST_EXTENSIONS, sync::snapshot, Services};
use crate::{
    app::{App, Page},
    catalog::{data, root, warm_art},
    lang::tr,
    ui::replace::Picker,
};
use eframe::egui::*;
use serde_json::{json, Value};

impl App {
    pub fn import_panel(&mut self, ui: &mut Ui) -> bool {
        let s = &mut self.services;
        ui.label(tr(
            "Публичный плейлист · Spotify, SoundCloud, Яндекс Музыка, YouTube Music, VK Музыка",
        ));
        ui.small(tr(
            "Spotify: список сохраняется сразу. Звук ищется при запуске или кэшировании.",
        ));
        if s.reading.is_some() {
            if ui.button(tr("Отменить")).clicked() {
                s.reading = None;
                s.import_status.clear();
            }
        } else if let Some(task) = &s.task {
            if matches!(task.action, "import" | "replace") {
                s.cancel_button(ui);
            } else {
                ui.label(tr("Дождитесь завершения операции"));
            }
        } else if self.import_controls(ui) {
            return true;
        }
        ui.label(tr(&self.services.import_status));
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
            s.import_status.clear()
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
        ui.label(format!("{}: {}", tr("Будет добавлено"), list.tracks.len()));
        let can_create = !list.tracks.is_empty() && !list.name.trim().is_empty();
        self.missing_tracks(ui);
        if ui
            .add_enabled(can_create, Button::new(tr("Создать плейлист")))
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
        ui.label(format!("{}: {}", tr("Не найдено"), s.missing.len()));
        let replace_missing = ui
            .button(tr("Заменить все ненайденные"))
            .on_hover_text(tr("Искать в SoundCloud"))
            .clicked();
        ui.spacing_mut().item_spacing.y = 5.;
        ScrollArea::vertical()
            .max_height(160.)
            .show_rows(ui, 30., s.missing.len(), |ui, range| {
                for i in range {
                    let name = &s.missing[i].1;
                    ui.horizontal(|ui| {
                        if ui
                            .button(tr("Заменить"))
                            .on_hover_text(tr("Искать в SoundCloud"))
                            .clicked()
                        {
                            self.dialog = Some(Picker::missing(i, name, &self.ctx));
                        }
                        if ui.button(tr("Пропустить")).clicked() {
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
            s.start("replace", json!(s.missing));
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
                tr("Создать приложение"),
                "https://discord.com/developers/applications",
            );
        });
        ui.checkbox(&mut self.library.discord, tr("Показывать трек в Discord"));
        if self.library.discord {
            ui.small(tr(self.presence.status()));
        }
        ui.separator();
        ui.heading("Telegram Cloud");
        ui.small(tr(
            "Плейлисты, лайки и замены треков. Локальные файлы и сеанс остаются на устройстве.",
        ));
        let s = &mut self.services;
        if !s.linked || s.reauth || s.task.as_ref().is_some_and(|t| t.action == "link") {
            ui.small(tr("KiZplayer создаст личную группу в архиве. Код и пароль передаются только Telegram и не сохраняются. Сеанс защищён средствами ОС, но даёт доступ ко всему аккаунту. Отозвать: Telegram → Настройки → Устройства."));
            ui.small(tr(
                "Архив не шифрует данные. Не добавляйте участников в группу.",
            ));
        }
        if let Some(task) = &s.task {
            if matches!(task.action, "import" | "replace") {
                ui.label(tr("Дождитесь завершения операции"));
            } else {
                if !s.prompt.is_empty() {
                    s.telegram_prompt(ui);
                }
                s.cancel_button(ui);
            }
        } else if s.linked && !s.reauth {
            ui.small(tr("Автосинхронизация · Архив / KiZplayer Cloud"));
            ui.horizontal_wrapped(|ui| {
                if ui.button(tr("Синхронизировать")).clicked() {
                    s.start("sync", snapshot(&self.library))
                }
                if ui.button(tr("Отключить")).clicked() {
                    s.start("unlink", Value::Null)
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
        if ui.button(tr("Отменить")).clicked() {
            self.cancel();
        }
    }

    fn import_source(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    !self.link.trim().is_empty(),
                    Button::new(tr("Импортировать")),
                )
                .clicked()
            {
                self.start("import", json!(self.link))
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
        } else if ui.button(tr("Отменить")).clicked() {
            self.choices.clear();
        }
    }

    fn telegram_prompt(&mut self, ui: &mut Ui) {
        let hint = if self.prompt == "password" {
            "Пароль двухэтапной проверки"
        } else {
            "Код из Telegram"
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
                && (ui.button(tr("Продолжить")).clicked()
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
            ui.label(tr("Не настроен Telegram API. См. «Настройка»."));
        }
        ui.horizontal_wrapped(|ui| {
            ui.add_enabled(
                configured,
                TextEdit::singleline(&mut self.phone)
                    .hint_text(tr("+ Номер телефона"))
                    .desired_width(148.)
                    .char_limit(24),
            );
            if ui
                .add_enabled(
                    configured && !self.phone.trim().is_empty(),
                    Button::new(tr("Войти в Telegram")),
                )
                .clicked()
            {
                let phone = std::mem::take(&mut self.phone);
                self.start("link", json!(phone))
            }
            if self.linked && ui.button(tr("Отключить")).clicked() {
                self.start("unlink", Value::Null)
            }
            ui.hyperlink_to(
                tr("Настройка"),
                "https://github.com/kitrochii/KiZplayer/blob/main/docs/services.md",
            );
        });
    }
}
