use super::{work, EXE, PAYLOAD};
use std::{
    fs, io,
    path::{Path, PathBuf},
    thread,
    time::Duration,
};

const CONFIG: &str = "native/telegram-api.json";
const FILES: &[&str] = &[
    "native",
    "tools",
    "KiZplayer-DX12.cmd",
    "NOTICE.txt",
    "RELEASE.md",
    "portable.txt",
    EXE,
];

fn rename(from: &Path, to: &Path) -> io::Result<()> {
    let mut retries = 9;
    loop {
        if !work::missing(to) {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        match fs::rename(from, to) {
            Err(e) if retries > 0 && matches!(e.raw_os_error(), Some(5 | 32 | 33)) => {
                retries -= 1;
                thread::sleep(Duration::from_millis(250));
            }
            result => return result,
        }
    }
}

fn preserve_config(root: &Path, staged: &Path) -> io::Result<()> {
    let source = root.join(CONFIG);
    if work::missing(&source) {
        return Ok(());
    }
    if !source.symlink_metadata()?.is_file() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    fs::copy(source, staged.join(CONFIG))?;
    Ok(())
}

fn obsolete(root: &Path) -> Vec<&'static str> {
    let mut files = Vec::new();
    if root.join("native/update.py").is_file() {
        files.extend(["live.py", "music_cache.py"]);
    }
    if root.join("runtime/python.exe").is_file() {
        files.push("runtime");
    }
    if root.join("media_lib/yt_dlp/__init__.py").is_file() {
        files.push("media_lib");
    }
    files
}

#[derive(Default)]
struct Moves(Vec<(PathBuf, PathBuf)>);

impl Moves {
    fn move_to(&mut self, from: PathBuf, to: PathBuf) -> io::Result<()> {
        rename(&from, &to)?;
        self.0.push((to, from));
        Ok(())
    }

    fn replace(&mut self, root: &Path, staged: &Path, previous: &Path) -> io::Result<()> {
        for name in obsolete(root) {
            let path = root.join(name);
            if !work::missing(&path) {
                self.move_to(path, previous.join(name))?;
            }
        }
        for &name in FILES {
            let incoming = staged.join(name);
            if !matches!(name, "native" | "tools" | "portable.txt" | EXE)
                && work::missing(&incoming)
            {
                continue;
            }
            let target = root.join(name);
            if !work::missing(&target) {
                self.move_to(target.clone(), previous.join(name))?;
            }
            self.move_to(incoming, target)?;
        }
        Ok(())
    }

    fn rollback(self, previous: &Path) -> Result<(), &'static str> {
        let mut failed = false;
        for (from, to) in self.0.into_iter().rev() {
            failed |= rename(&from, &to).is_err();
        }
        if failed {
            return Err("rollback");
        }
        fs::remove_dir(previous).map_err(|_| "rollback")
    }
}

pub(super) fn install(
    root: &Path,
    work: &Path,
    staged: &Path,
    restart: impl FnOnce(&Path) -> io::Result<()>,
) -> Result<(), &'static str> {
    let previous = work.join("previous");
    preserve_config(root, staged).map_err(|_| "configuration")?;
    fs::create_dir(&previous).map_err(|_| "backup")?;
    let mut moves = Moves::default();
    let result = moves
        .replace(root, staged, &previous)
        .map_err(|_| "replace")
        .and_then(|_| restart(&root.join(EXE)).map_err(|_| "restart"));
    if let Err(error) = result {
        moves.rollback(&previous)?;
        return Err(error);
    }
    let _ = fs::File::create_new(work.join("complete"));
    let _ = fs::remove_file(work.join(PAYLOAD));
    let _ = fs::remove_dir_all(previous);
    Ok(())
}
