use crate::{
    catalog::{python, root},
    lang::tr,
};
use eframe::egui::{self, Ui};
use serde_json::Value;
use std::{
    path::PathBuf,
    sync::mpsc::{self, Receiver},
    time::{Duration, Instant},
};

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
        let ctx = ctx.clone();
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        self.status = "Проверяем GitHub…";
        self.tag.clear();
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
            self.next = Some(Instant::now() + Duration::from_secs(6 * 3600));
            self.tag = v["tag"].as_str().unwrap_or_default().into();
            self.status = match v["status"].as_str() {
                Some("current") => "Установлена последняя версия",
                Some("manual") => "Автообновление доступно в ZIP и AppImage",
                Some("ready") => {
                    self.ready = Some((
                        PathBuf::from(v["work"].as_str().unwrap_or_default()),
                        v["digest"].as_str().unwrap_or_default().into(),
                    ));
                    "Обновление готово · Нужен перезапуск"
                }
                _ => "Не удалось обновить плеер",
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
        let changed = ui.checkbox(auto, tr("Автообновление с GitHub")).changed();
        let foreground = ui.visuals().panel_fill;
        let button = |label| {
            egui::Button::new(egui::RichText::new(tr(label)).color(foreground))
                .fill(accent)
                .corner_radius(15)
        };
        if ui
            .add_enabled(
                self.pending.is_none() && !self.ready() && !self.restart,
                button("Проверить обновления"),
            )
            .clicked()
        {
            self.check(ui.ctx());
        }
        if ui
            .add_enabled(self.ready(), button("Установить обновления"))
            .clicked()
        {
            self.restart = self.install();
            if !self.restart {
                self.status = "Не удалось обновить плеер";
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
