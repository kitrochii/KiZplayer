use super::*;
use std::{fs, path::PathBuf, process::Command};

// Keep a stable unpacked extension path even when an AppImage is unmounted.
fn extension(firefox: bool) -> std::io::Result<PathBuf> {
    let folder = data().join("playback-extension");
    for (name, background) in [
        (
            "Chromium",
            serde_json::json!({"service_worker":"worker.js"}),
        ),
        ("Firefox", serde_json::json!({"scripts":["worker.js"]})),
    ] {
        let path = folder.join(name);
        fs::create_dir_all(&path)?;
        let mut manifest: serde_json::Value =
            serde_json::from_str(include_str!("../../extension/manifest.json"))?;
        manifest["background"] = background;
        if name == "Chromium" {
            manifest
                .as_object_mut()
                .unwrap()
                .remove("browser_specific_settings");
        }
        fs::write(
            path.join("manifest.json"),
            serde_json::to_vec_pretty(&manifest)?,
        )?;
        fs::write(
            path.join("worker.js"),
            include_bytes!("../../extension/worker.js"),
        )?;
        fs::write(
            path.join("connect.js"),
            include_bytes!("../../extension/connect.js"),
        )?;
        fs::write(
            path.join("player.js"),
            include_bytes!("../../extension/player.js"),
        )?;
    }
    let target = if firefox {
        folder.join("Firefox/manifest.json")
    } else {
        folder.join("Chromium")
    };
    let child = Command::new(if cfg!(windows) {
        "explorer.exe"
    } else {
        "xdg-open"
    })
    .arg(target.parent().unwrap())
    .spawn();
    if let Ok(mut child) = child {
        std::thread::spawn(move || {
            let _ = child.wait();
        });
    }
    Ok(target)
}

impl App {
    pub(super) fn accounts_panel(&mut self, ui: &mut Ui) -> bool {
        ui.label(tr("Войдите на сайте в обычном браузере по умолчанию. Если уже вошли, повторный вход не нужен."));
        ui.horizontal_wrapped(|ui| {
            for (name, url) in [
                ("YouTube", "https://www.youtube.com/"),
                ("YouTube Music", "https://music.youtube.com/"),
                ("SoundCloud", "https://soundcloud.com/signin"),
            ] {
                if ui.button(name).clicked() {
                    ui.ctx().open_url(OpenUrl::new_tab(url));
                }
            }
        });
        ui.separator();
        ui.strong(tr("Управление вкладкой · бета"));
        ui.small(tr("Звук играет на сайте. Расширение передаёт команды и позицию, без паролей и cookies. Кэш, эквалайзер и MP4 для вкладки недоступны."));
        ui.label(tr("Подготовить расширение и скопировать путь:"));
        ui.horizontal_wrapped(|ui| {
            for (name, firefox) in [("Chrome / Edge / Brave", false), ("Firefox / Zen", true)] {
                if ui.button(name).clicked() {
                    match extension(firefox) {
                        Ok(path) => {
                            ui.ctx().copy_text(path.to_string_lossy().into_owned());
                            self.notify("Путь скопирован. Вставьте его при выборе расширения.");
                        }
                        Err(_) => self.notify("Не удалось подготовить расширение"),
                    }
                }
            }
        });
        ui.small(tr("Chrome, Edge, Brave: включите режим разработчика в расширениях → «Загрузить распакованное» → вставьте путь к папке (Ctrl+V)."));
        ui.small(tr("Firefox, Zen: about:debugging → «Этот Firefox» → временное дополнение → вставьте путь к manifest.json. До перезапуска браузера."));
        ui.separator();
        if ui
            .checkbox(
                &mut self.library.browser_fallback,
                tr("Открывать вкладку при ошибке загрузки"),
            )
            .changed()
        {
            self.dirty();
        }
        if self.deck.tab.is_some() {
            if ui.button(tr("Остановить вкладку")).clicked() {
                self.deck.stop();
                self.busy = false;
                return true;
            }
        } else if crate::browser::target(&self.current).is_some() {
            if ui.button(tr("Слушать текущий трек во вкладке")).clicked()
            {
                return self.browser_play();
            }
        } else {
            ui.small(tr(
                "Выберите трек YouTube Music или SoundCloud со ссылкой на сайт.",
            ));
        }
        false
    }
}
