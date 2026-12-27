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
        ui.label(tr(msg::SIGN_IN_HINT));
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
        ui.strong(tr(msg::TAB_CONTROLS));
        ui.small(tr(msg::TAB_DESCRIPTION));
        ui.label(tr(msg::PREPARE_EXTENSION));
        ui.horizontal_wrapped(|ui| {
            for (name, firefox) in [("Chrome / Edge / Brave", false), ("Firefox / Zen", true)] {
                if ui.button(name).clicked() {
                    match extension(firefox) {
                        Ok(path) => {
                            ui.ctx().copy_text(path.to_string_lossy().into_owned());
                            self.notify(msg::EXTENSION_PATH_COPIED);
                        }
                        Err(_) => self.notify(msg::EXTENSION_ERROR),
                    }
                }
            }
        });
        ui.small(tr(msg::CHROME_INSTRUCTIONS));
        ui.small(tr(msg::FIREFOX_INSTRUCTIONS));
        ui.separator();
        if ui
            .checkbox(&mut self.library.browser_fallback, tr(msg::TAB_ON_ERROR))
            .changed()
        {
            self.dirty();
        }
        if self.deck.tab.is_some() {
            if ui.button(tr(msg::STOP_TAB)).clicked() {
                self.deck.stop();
                self.busy = false;
                return true;
            }
        } else if crate::browser::target(&self.current).is_some() {
            if ui.button(tr(msg::PLAY_IN_TAB)).clicked() {
                return self.browser_play();
            }
        } else {
            ui.small(tr(msg::CHOOSE_TAB_TRACK));
        }
        false
    }
}
