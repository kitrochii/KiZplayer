use crate::{
    catalog::{node, root},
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

fn prepared_update(value: &Value) -> Option<(PathBuf, String)> {
    let work = PathBuf::from(value["work"].as_str()?);
    let digest = value["digest"].as_str()?;
    let name = work.file_name()?.to_str()?.strip_prefix(".kiz-update-")?;
    if !work.is_absolute()
        || !(6..=12).contains(&name.len())
        || !name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
        || digest.len() != 64
        || !digest
            .bytes()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
        || value["tag"].as_str()?.is_empty()
    {
        return None;
    }
    Some((work, digest.into()))
}

#[cfg(any(windows, test))]
fn staged_helper(install: &Path, work: &Path) -> bool {
    let (Ok(root), Ok(resolved)) = (install.canonicalize(), work.canonicalize()) else {
        return false;
    };
    resolved.parent() == Some(root.as_path())
        && work.symlink_metadata().is_ok_and(|info| info.is_dir())
        && ["staging", "node.exe", "update.mjs", "release.zip"]
            .iter()
            .all(|path| {
                work.join(path)
                    .symlink_metadata()
                    .is_ok_and(|info| info.is_file())
            })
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
            let result = node()
                .arg("native/update.mjs")
                .arg(env!("CARGO_PKG_VERSION").replace('+', ""))
                .output()
                .ok()
                .filter(|o| o.status.success())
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
                    self.ready = prepared_update(&v);
                    if self.ready() {
                        msg::UPDATE_READY
                    } else {
                        msg::UPDATE_FAILED
                    }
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
        return node()
            .arg("native/update.mjs")
            .arg("image")
            .arg(work)
            .arg(digest)
            .status()
            .is_ok_and(|s| s.success());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            if !staged_helper(root(), &work) {
                return false;
            }
            std::process::Command::new(work.join("node.exe"))
                .env_remove("NODE_OPTIONS")
                .env_remove("NODE_PATH")
                .arg("update.mjs")
                .args(["apply", &digest, &std::process::id().to_string(), &self.tag])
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

    #[test]
    fn prepared_update_rejects_bad_metadata_and_incomplete_helpers() {
        let install = tempfile::tempdir().unwrap();
        let work = install.path().join(".kiz-update-ab1234");
        let mut ready =
            serde_json::json!({"work": work, "tag":"v1.7.3a", "digest": "a".repeat(64)});
        assert_eq!(
            prepared_update(&ready),
            Some((work.clone(), "a".repeat(64)))
        );
        ready["digest"] = serde_json::json!("z".repeat(64));
        assert!(prepared_update(&ready).is_none());
        ready["digest"] = serde_json::json!("a".repeat(64));
        ready["work"] = serde_json::json!(".kiz-update-ab1234");
        assert!(prepared_update(&ready).is_none());
        std::fs::create_dir(&work).unwrap();
        for path in ["staging", "node.exe", "update.mjs", "release.zip"] {
            assert!(!staged_helper(install.path(), &work));
            std::fs::write(work.join(path), b"stub").unwrap();
        }
        assert!(staged_helper(install.path(), &work));
        assert!(!staged_helper(&work, &work));
    }
}
