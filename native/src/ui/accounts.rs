use super::*;
use serde::{Deserialize, Serialize};
use std::{fs, path::PathBuf, process::Command, sync::mpsc};

#[derive(Clone, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Firefox,
    Zen,
    Brave,
    BraveOrigin,
    Edge,
    Chrome,
    Chromium,
    Vivaldi,
    Opera,
}

#[derive(Clone, Deserialize, Serialize, PartialEq)]
struct Browser {
    name: String,
    path: PathBuf,
    kind: Kind,
}

impl Browser {
    fn gecko(&self) -> bool {
        matches!(self.kind, Kind::Firefox | Kind::Zen)
    }

    fn key(&self) -> String {
        serde_json::to_value(&self.kind)
            .unwrap()
            .as_str()
            .unwrap()
            .into()
    }

    fn profile(&self, service: &str) -> PathBuf {
        let name = if self.kind == Kind::Firefox {
            service.into()
        } else {
            format!("{service}-{}", self.key())
        };
        data().join("accounts").join(name)
    }

    fn login(&self, service: &str, url: &str) -> std::io::Result<()> {
        let profile = self.profile(service);
        let mut dir = fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut dir, 0o700);
        dir.recursive(true).create(&profile)?;
        let mut cmd = Command::new(&self.path);
        if self.gecko() {
            cmd.args(["-no-remote", "-profile"]).arg(profile);
        } else {
            cmd.arg(format!("--user-data-dir={}", profile.display()))
                .args([
                    "--no-first-run",
                    "--no-default-browser-check",
                    "--new-window",
                ]);
        }
        let mut child = cmd.arg(url).spawn()?;
        std::thread::spawn(move || {
            let _ = child.wait();
        });
        Ok(())
    }
}

enum Event {
    Found(Vec<Browser>),
    Checked(&'static str, String, bool),
}

#[derive(Default)]
pub(crate) struct Accounts {
    browsers: Vec<Browser>,
    selected: Option<Browser>,
    pending: Option<mpsc::Receiver<Event>>,
    status: &'static str,
}

pub(super) fn open(ctx: &Context) -> Dialog {
    let mut accounts = Accounts::default();
    accounts.run(ctx, || {
        let found = yt(&["browsers", "list"])
            .ok()
            .and_then(|v| serde_json::from_value(v).ok());
        Event::Found(found.unwrap_or_default())
    });
    Dialog::Accounts(Box::new(accounts))
}

fn choice() -> PathBuf {
    data().join("browser-choice.json")
}

impl Accounts {
    fn run(&mut self, ctx: &Context, task: impl FnOnce() -> Event + Send + 'static) {
        let ctx = ctx.clone();
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(task());
            ctx.request_repaint();
        });
    }

    fn poll(&mut self) {
        let Some(rx) = &self.pending else { return };
        match rx.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return,
            Err(_) => self.status = "Не удалось изменить настройки сеанса",
            Ok(Event::Found(found)) => {
                self.browsers = found;
                let saved: Option<Browser> = fs::read(choice())
                    .ok()
                    .and_then(|v| serde_json::from_slice(&v).ok());
                if let Some(b) = saved.filter(|b| b.path.is_absolute() && b.path.is_file()) {
                    if !self.browsers.contains(&b) {
                        self.browsers.push(b.clone());
                    }
                    self.selected = Some(b);
                } else {
                    self.selected = self.browsers.first().cloned();
                }
            }
            Ok(Event::Checked(service, kind, available)) => {
                let accounts = data().join("accounts");
                self.status = if !available {
                    "Сеанс не подтверждён. Закройте окно браузера и повторите. Если браузер защищает сеанс, попробуйте Firefox или Zen."
                } else if fs::write(accounts.join(format!("{service}.enabled")), kind).is_ok() {
                    let _ = fs::remove_file(accounts.join(service).join("kiz-enabled"));
                    "Сеанс подключён для новых загрузок"
                } else {
                    "Не удалось изменить настройки сеанса"
                };
            }
        }
        self.pending = None;
    }

    pub(super) fn show(&mut self, ui: &mut Ui) {
        self.poll();
        if self.pending.is_some() {
            ui.spinner();
            ui.label(tr("Загрузка…"));
            return;
        }
        let old = self.selected.clone();
        ui.horizontal_wrapped(|ui| {
            ComboBox::from_id_salt("browser-choice")
                .width(185.)
                .selected_text(
                    self.selected
                        .as_ref()
                        .map_or(tr("Выберите браузер"), |b| &b.name),
                )
                .show_ui(ui, |ui| {
                    for b in &self.browsers {
                        ui.selectable_value(&mut self.selected, Some(b.clone()), &b.name)
                            .on_hover_text(b.path.display().to_string());
                    }
                });
            if ui.button(tr("Выбрать файл…")).clicked() {
                let file = rfd::FileDialog::new().set_title(tr("Выберите браузер"));
                #[cfg(windows)]
                let file = file.add_filter("Browser", &["exe"]);
                if let Some(path) = file.pick_file() {
                    let name = path
                        .file_stem()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .to_string();
                    let lower = name.to_lowercase();
                    let kind = if lower.starts_with("zen") {
                        Kind::Zen
                    } else if lower.contains("fox") || lower == "floorp" {
                        Kind::Firefox
                    } else if lower.starts_with("brave")
                        && path.to_string_lossy().to_lowercase().contains("origin")
                    {
                        Kind::BraveOrigin
                    } else if lower.starts_with("brave") {
                        Kind::Brave
                    } else if lower.contains("edge") {
                        Kind::Edge
                    } else if lower.starts_with("vivaldi") {
                        Kind::Vivaldi
                    } else if lower.contains("chrome") {
                        Kind::Chrome
                    } else {
                        Kind::Chromium
                    };
                    self.selected = Some(Browser { name, kind, path });
                }
            }
        });
        if let Some(b) = &mut self.selected {
            if matches!(b.kind, Kind::Chromium | Kind::Firefox)
                && !matches!(b.name.as_str(), "Firefox" | "Chromium")
            {
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut b.kind, Kind::Chromium, "Chromium");
                    ui.selectable_value(&mut b.kind, Kind::Firefox, "Firefox");
                });
            }
            if old.as_ref() != Some(b) {
                self.browsers.retain(|v| v.path != b.path);
                self.browsers.push(b.clone());
                self.status = if fs::write(choice(), serde_json::to_vec(b).unwrap()).is_ok() {
                    ""
                } else {
                    "Не удалось изменить настройки сеанса"
                };
            }
        }
        ui.small(tr("Войдите на сайте в отдельном окне, закройте его и нажмите «Подключить». Плеер использует только этот профиль для загрузок."));
        for (service, name, url) in [
            ("yt", "YouTube / YouTube Music", "https://www.youtube.com/"),
            ("sc", "SoundCloud", "https://soundcloud.com/signin"),
        ] {
            ui.separator();
            ui.strong(name);
            self.service(ui, service, url);
        }
        if !self.status.is_empty() {
            ui.label(tr(self.status));
        }
        ui.separator();
        ui.small(tr("Для публичных плейлистов Spotify вход не нужен. Если браузер несовместим, плеер подберёт другой движок."));
    }

    fn service(&mut self, ui: &mut Ui, service: &'static str, url: &str) {
        let dir = data().join("accounts");
        let marker = dir.join(format!("{service}.enabled"));
        let legacy = dir.join(service).join("kiz-enabled");
        let active = fs::read_to_string(&marker)
            .ok()
            .or_else(|| legacy.is_file().then(|| "firefox".into()));
        if let Some(kind) = &active {
            ui.label(format!("{} · {kind}", tr("Сеанс включён")));
        }
        ui.horizontal_wrapped(|ui| {
            if let Some(browser) = self.selected.clone() {
                let profile = browser.profile(service);
                if ui.button(tr("Войти")).clicked() {
                    self.status = if browser.login(service, url).is_ok() {
                        ""
                    } else {
                        "Не удалось открыть браузер"
                    };
                }
                if ui
                    .add_enabled(profile.is_dir(), Button::new(tr("Подключить")))
                    .clicked()
                {
                    let kind = browser.key();
                    self.run(ui.ctx(), move || {
                        let ok = yt(&["check-session", service, &kind])
                            .ok()
                            .and_then(|v| v.as_bool())
                            .unwrap_or(false);
                        Event::Checked(service, kind, ok)
                    });
                }
                if profile.is_dir() && ui.button(tr("Удалить сеанс")).clicked() {
                    if active.as_ref() == Some(&browser.key()) {
                        let _ = fs::remove_file(&marker);
                    }
                    self.status = if fs::remove_dir_all(&profile).is_ok() {
                        ""
                    } else {
                        "Закройте браузер и повторите удаление"
                    };
                }
            }
            if active.is_some() && ui.button(tr("Отключить")).clicked() {
                for path in [&legacy, &marker] {
                    if path.exists() && fs::remove_file(path).is_err() {
                        self.status = "Не удалось изменить настройки сеанса";
                        return;
                    }
                }
                self.status = "";
            }
        });
    }
}
