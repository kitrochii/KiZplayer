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
                .arg(env!("CARGO_PKG_VERSION"))
                .output()
                .ok()
                .and_then(|o| serde_json::from_slice::<Value>(&o.stdout).ok())
                .unwrap_or_default();
            let _ = tx.send(result);
            ctx.request_repaint();
        });
    }

    pub fn poll(&mut self, ctx: &egui::Context, auto: bool) {
        if self.ready.is_some() || self.status == "Обновлено. Перезапустите плеер"
        {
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
                Some("installed") => "Обновлено. Перезапустите плеер",
                Some("ready") => {
                    self.ready = Some((
                        PathBuf::from(v["work"].as_str().unwrap_or_default()),
                        v["digest"].as_str().unwrap_or_default().into(),
                    ));
                    "Установится при выходе через трей"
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

    pub fn panel(&mut self, ui: &mut Ui, auto: &mut bool) -> bool {
        ui.heading(concat!("KiZplayer ", env!("CARGO_PKG_VERSION")));
        let changed = ui.checkbox(auto, tr("Автообновление с GitHub")).changed();
        if self.pending.is_none()
            && self.ready.is_none()
            && self.status != "Обновлено. Перезапустите плеер"
            && ui.button(tr("Проверить и обновить")).clicked()
        {
            self.check(ui.ctx());
        }
        if !self.status.is_empty() {
            ui.label(format!("{} {}", tr(self.status), self.tag));
        }
        changed
    }

    pub fn install(&mut self) {
        #[cfg(windows)]
        if let Some((work, digest)) = self.ready.take() {
            use std::os::windows::process::CommandExt;
            if work.parent().and_then(|p| p.canonicalize().ok()) != root().canonicalize().ok()
                || !work
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .starts_with(".kiz-update-")
            {
                return;
            }
            let _ = std::process::Command::new(work.join("runtime/python.exe"))
                .args(["-I", "-B", "-X", "utf8"])
                .arg(work.join("update.py"))
                .args(["apply", &digest, &std::process::id().to_string()])
                .current_dir(&work)
                .creation_flags(0x08000000)
                .spawn();
        }
    }
}
