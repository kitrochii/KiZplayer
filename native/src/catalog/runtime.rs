use super::{DIRECT, PROXY};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::{atomic::Ordering, LazyLock},
};

pub fn media_command() -> Command {
    let mut cmd = node();
    let port = PROXY.load(Ordering::Relaxed);
    cmd.env_remove("KIZ_SYSTEM_PROXY");
    if DIRECT.load(Ordering::Relaxed) {
        cmd.env("KIZ_HTTP_PORT", "direct");
    } else {
        cmd.env("KIZ_HTTP_PORT", port.to_string());
        if port == 0 {
            if let Some(server) = super::proxy::system() {
                cmd.env("KIZ_SYSTEM_PROXY", server);
            }
        }
    }
    cmd
}

pub fn root() -> &'static Path {
    static ROOT: LazyLock<PathBuf> = LazyLock::new(|| {
        let path = std::env::current_exe()
            .unwrap()
            .parent()
            .unwrap()
            .to_owned();
        if cfg!(test) || cfg!(debug_assertions) || path.ends_with("target/release") {
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .parent()
                .unwrap()
                .into()
        } else {
            path
        }
    });
    &ROOT
}

pub fn data() -> &'static Path {
    static DATA: LazyLock<PathBuf> = LazyLock::new(|| {
        #[cfg(windows)]
        let p = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .unwrap_or_else(std::env::temp_dir)
            .join("KiZplayer");
        #[cfg(not(windows))]
        let p = std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .unwrap_or_else(|| {
                PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/share")
            })
            .join("KiZplayer");
        let _ = fs::create_dir_all(&p);
        p
    });
    &DATA
}

fn tool_command(relative: &str, fallback: &str) -> Command {
    let exe = root().join(relative);
    let mut cmd = Command::new(if exe.is_file() { exe } else { fallback.into() });
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut cmd, 0x08000000);
    cmd.env("KIZ_DATA", data());
    cmd
}
pub fn encoder() -> Command {
    if cfg!(windows) {
        tool_command("tools/ffmpeg.exe", "ffmpeg.exe")
    } else {
        tool_command("tools/ffmpeg", "ffmpeg")
    }
}

pub fn node() -> Command {
    let mut cmd = if cfg!(windows) {
        tool_command("tools/node.exe", "node.exe")
    } else {
        tool_command("tools/node", "node")
    };
    cmd.current_dir(root())
        .env_remove("NODE_OPTIONS")
        .env_remove("NODE_PATH")
        .arg("--use-system-ca");
    cmd
}
