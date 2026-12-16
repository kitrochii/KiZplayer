use super::*;
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

fn firefox() -> PathBuf {
    #[cfg(windows)]
    for base in ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"] {
        if let Some(dir) = std::env::var_os(base) {
            let exe = PathBuf::from(dir).join("Mozilla Firefox/firefox.exe");
            if exe.is_file() {
                return exe;
            }
        }
    }
    "firefox".into()
}

fn login(profile: &Path, url: &str) -> std::io::Result<()> {
    let mut dir = fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut dir, 0o700);
    dir.recursive(true).create(profile)?;
    let mut child = Command::new(firefox())
        .args(["-no-remote", "-profile"])
        .arg(profile)
        .arg(url)
        .spawn()?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

impl App {
    pub(super) fn browser_accounts(&mut self, ui: &mut Ui) {
        ui.collapsing(tr("Вход через браузер"), |ui| {
            ui.small(tr("Войдите в отдельном окне Firefox, закройте его и включите сеанс для загрузок. Для YouTube Music используется вход YouTube."));
            for (key, name, url) in [
                ("yt", "YouTube", "https://www.youtube.com/"),
                ("sc", "SoundCloud", "https://soundcloud.com/signin"),
            ] {
                let profile = data().join("accounts").join(key);
                let enabled = profile.join("kiz-enabled");
                ui.horizontal_wrapped(|ui| {
                    if ui.button(name).clicked() && login(&profile, url).is_err() {
                        self.notify(tr("Не удалось открыть Firefox. Проверьте установку браузера."));
                    }
                    let mut active = enabled.is_file();
                    if ui.add_enabled(profile.join("cookies.sqlite").is_file() || active,
                        Checkbox::new(&mut active, tr("Использовать сеанс"))).changed() {
                        let result = if active {fs::write(&enabled, b"")} else {fs::remove_file(&enabled)};
                        if result.is_err() {self.notify(tr("Не удалось изменить настройки сеанса"));}
                    }
                    if profile.is_dir() && ui.button(tr("Удалить сеанс")).clicked() {
                        let _ = fs::remove_file(&enabled);
                        if fs::remove_dir_all(&profile).is_err() {
                            self.notify(tr("Закройте Firefox и повторите удаление"));
                        }
                    }
                });
            }
        });
    }
}
