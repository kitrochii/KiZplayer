use crate::{
    catalog::{python, root},
    lang::{msg, tr},
};
use eframe::egui::{self, Ui};
use serde_json::Value;
use std::{
    ffi::OsStr,
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver},
    time::{Duration, Instant},
};

const CHECK_INTERVAL: Duration = Duration::from_secs(6 * 3600);

fn supports_updates(install: &Path, windows: bool, appimage: Option<&OsStr>) -> bool {
    if windows {
        install.join("portable.txt").is_file() && !install.join(".git").exists()
    } else {
        appimage.is_some_and(|path| !path.is_empty())
    }
}

#[derive(Default)]
pub struct Updates {
    next: Option<Instant>,
    pending: Option<Receiver<Value>>,
    status: &'static str,
    tag: String,
    ready: Option<(PathBuf, String)>,
    pub restart: bool,
}

impl Updates {
    fn check(&mut self, ctx: &egui::Context) {
        self.tag.clear();
        if !supports_updates(
            root(),
            cfg!(windows),
            std::env::var_os("APPIMAGE").as_deref(),
        ) {
            self.status = msg::UPDATE_REQUIREMENTS;
            self.next = Some(Instant::now() + CHECK_INTERVAL);
            return;
        }
        let ctx = ctx.clone();
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        self.status = msg::CHECKING_UPDATES;
        std::thread::spawn(move || {
            let result = python()
                .args(["-I", "-B", "-X", "utf8"])
                .arg(root().join("native/update.py"))
                .arg(env!("CARGO_PKG_VERSION").replace('+', ""))
                .output()
                .ok()
                .and_then(|o| serde_json::from_slice::<Value>(&o.stdout).ok())
                .unwrap_or_default();
            let _ = tx.send(result);
            ctx.request_repaint();
        });
    }

    pub fn poll(&mut self, ctx: &egui::Context, auto: bool) {
        if self.ready.is_some() || self.restart {
            return;
        }
        if let Some(rx) = &self.pending {
            let v = match rx.try_recv() {
                Ok(v) => v,
                Err(mpsc::TryRecvError::Empty) => return,
                Err(_) => Value::Null,
            };
            self.pending = None;
            self.next = Some(Instant::now() + CHECK_INTERVAL);
            self.tag = v["tag"].as_str().unwrap_or_default().into();
            self.status = match v["status"].as_str() {
                Some("current") => msg::UP_TO_DATE,
                Some("manual") => msg::UPDATE_REQUIREMENTS,
                Some("ready") => {
                    self.ready = Some((
                        PathBuf::from(v["work"].as_str().unwrap_or_default()),
                        v["digest"].as_str().unwrap_or_default().into(),
                    ));
                    msg::UPDATE_READY
                }
                _ => msg::UPDATE_FAILED,
            };
        }
        if auto {
            let next = *self
                .next
                .get_or_insert_with(|| Instant::now() + Duration::from_secs(5));
            if next <= Instant::now() {
                self.check(ctx);
            } else {
                ctx.request_repaint_after(next.saturating_duration_since(Instant::now()));
            }
        }
    }

    pub fn ready(&self) -> bool {
        self.ready.is_some()
    }
    pub fn panel(&mut self, ui: &mut Ui, auto: &mut bool, accent: egui::Color32) -> bool {
        ui.heading(concat!("KiZplayer ", env!("CARGO_PKG_VERSION")).replace('+', ""));
        let changed = ui.checkbox(auto, tr(msg::AUTO_UPDATE)).changed();
        let foreground = ui.visuals().panel_fill;
        let button = |label| {
            egui::Button::new(egui::RichText::new(tr(label)).color(foreground))
                .fill(accent)
                .corner_radius(15)
        };
        if ui
            .add_enabled(
                self.pending.is_none() && !self.ready() && !self.restart,
                button(msg::CHECK_UPDATES),
            )
            .clicked()
        {
            self.check(ui.ctx());
        }
        if ui
            .add_enabled(self.ready(), button(msg::INSTALL_UPDATES))
            .clicked()
        {
            self.restart = self.install();
            if !self.restart {
                self.status = msg::UPDATE_FAILED;
            }
        }
        if !self.status.is_empty() {
            ui.label(format!("{} {}", tr(self.status), self.tag));
        }
        changed
    }

    fn install(&mut self) -> bool {
        let Some((work, digest)) = self.ready.take() else {
            return false;
        };
        #[cfg(not(windows))]
        return python()
            .args(["-I", "-B", "-X", "utf8"])
            .arg(root().join("native/update.py"))
            .arg("image")
            .arg(work)
            .arg(digest)
            .status()
            .is_ok_and(|s| s.success());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            if work.parent().and_then(|p| p.canonicalize().ok()) != root().canonicalize().ok()
                || !work
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .starts_with(".kiz-update-")
            {
                return false;
            }
            std::process::Command::new(work.join("runtime/python.exe"))
                .args(["-I", "-B", "-X", "utf8"])
                .arg(work.join("update.py"))
                .args(["apply", &digest, &std::process::id().to_string()])
                .current_dir(&work)
                .creation_flags(0x08000000)
                .spawn()
                .is_ok()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_updates_require_a_portable_install_outside_a_checkout() {
        let install = tempfile::tempdir().unwrap();
        let dir = install.path();
        assert!(!supports_updates(
            dir,
            true,
            Some(OsStr::new("other.AppImage"))
        ));
        std::fs::write(dir.join("portable.txt"), "1.7.3a").unwrap();
        assert!(supports_updates(dir, true, None));
        std::fs::create_dir(dir.join(".git")).unwrap();
        assert!(!supports_updates(dir, true, None));
    }

    #[test]
    fn linux_updates_require_an_appimage() {
        let dir = Path::new("/example");
        assert!(!supports_updates(dir, false, None));
        assert!(!supports_updates(dir, false, Some(OsStr::new(""))));
        assert!(supports_updates(
            dir,
            false,
            Some(OsStr::new("/opt/KiZplayer.AppImage"))
        ));
    }
}
