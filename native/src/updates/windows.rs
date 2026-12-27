mod player;
mod replace;
#[cfg(test)]
mod tests;

use super::{archive, handshake, release, work, PAYLOAD};
use archive::EXE;
use player::Player;
use std::{
    env,
    ffi::OsString,
    fs::File,
    io::{self, Write},
    os::windows::{fs::OpenOptionsExt, process::CommandExt},
    path::{Path, PathBuf},
    process::{self, Command, Stdio},
    time::Duration,
};
use windows_sys::Win32::{
    Storage::FileSystem::{FILE_FLAG_DELETE_ON_CLOSE, FILE_SHARE_READ},
    System::Threading::CREATE_NO_WINDOW,
};

const APPLY: &str = "--apply-update";
const HELPER: &str = "KiZPlayer-NEO-update.exe";

fn graphics(command: &mut Command) {
    if env::args_os().any(|arg| arg == "--dx12") {
        command.arg("--dx12");
    }
}

fn player_command(path: &Path) -> Command {
    let mut command = Command::new(path);
    graphics(&mut command);
    if let Some(parent) = path.parent() {
        command.current_dir(parent);
    }
    command
}

pub(super) fn launch(
    root: &Path,
    work: &Path,
    tag: &str,
    digest: &str,
) -> Result<(), &'static str> {
    work::validate(work, root)?;
    let source = env::current_exe().map_err(|_| "player")?;
    if source.canonicalize().map_err(|_| "player")?
        != root.join(EXE).canonicalize().map_err(|_| "player")?
    {
        return Err("player");
    }
    let helper = work.join(HELPER);
    {
        let mut input = File::open(source).map_err(|_| "player")?;
        let mut output = File::create_new(&helper).map_err(|_| "helper")?;
        io::copy(&mut input, &mut output).map_err(|_| "helper")?;
        output.sync_all().map_err(|_| "helper")?;
    }
    let mut command = Command::new(helper);
    command
        .arg(APPLY)
        .arg(process::id().to_string())
        .arg(tag)
        .arg(digest);
    graphics(&mut command);
    command.current_dir(work).creation_flags(CREATE_NO_WINDOW);
    handshake::start(&mut command, Duration::from_secs(180)).map_err(|_| "helper")
}

fn version(dir: &Path) -> Result<String, &'static str> {
    let file = File::open(dir.join("portable.txt")).map_err(|_| "version")?;
    let bytes = crate::storage::read_limited(file, 64).map_err(|_| "version")?;
    std::str::from_utf8(&bytes)
        .map(|s| s.trim().to_owned())
        .map_err(|_| "version")
}

fn prepare(root: &Path, work: &Path, tag: &str, digest: &str) -> Result<PathBuf, &'static str> {
    if !work::portable(root)
        || !root
            .join("native")
            .symlink_metadata()
            .is_ok_and(|m| m.is_dir())
    {
        return Err("portable");
    }
    work::validate(work, root)?;
    let file = work.join(PAYLOAD);
    let _guard = File::options()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(&file)
        .map_err(|_| "read")?;
    release::verify(&file, digest)?;
    let staged = archive::extract(&file, work)?;
    let next = version(&staged)?;
    if next != tag.strip_prefix('v').unwrap_or(tag) || !release::newer(&next, &version(root)?)? {
        return Err("stale");
    }
    Ok(staged)
}

fn lock(root: &Path) -> io::Result<File> {
    File::options()
        .write(true)
        .create_new(true)
        .share_mode(0)
        .custom_flags(FILE_FLAG_DELETE_ON_CLOSE)
        .open(root.join(".kiz-update.lock"))
}

fn apply(work: &Path, pid: u32, tag: &str, digest: &str) -> Result<(), &'static str> {
    let root = work.parent().ok_or("staging")?;
    let player = Player::open(pid, &root.join(EXE))?;
    let staged = prepare(root, work, tag, digest)?;
    let _lock = lock(root).map_err(|_| "busy")?;
    if !work::portable(root) || !release::newer(tag, &version(root)?)? {
        return Err("stale");
    }
    handshake::signal().map_err(|_| "pipe")?;
    player.wait(30_000)?;
    let result = replace::install(root, work, &staged, |path| {
        handshake::restart(&mut player_command(path))
    });
    if result.is_err() && work::missing(&work.join("previous")) {
        let _ = player_command(&root.join(EXE))
            .arg("--update-failed")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
    }
    result
}

fn run(mut args: impl Iterator<Item = OsString>) -> Option<bool> {
    let exe = env::current_exe().ok()?;
    if exe.file_name()? != HELPER {
        return None;
    }
    let work = exe.parent()?;
    let pid = args.next()?.to_str()?.parse().ok()?;
    let tag = args.next()?;
    let digest = args.next()?;
    let result = apply(work, pid, tag.to_str()?, digest.to_str()?);
    if let Err(error) = result {
        if let Ok(mut log) = File::create_new(work.join("install-error.txt")) {
            let _ = writeln!(log, "{error}");
        }
    }
    Some(result.is_ok())
}

pub(crate) fn helper() -> Option<bool> {
    let mut args = env::args_os().skip(1);
    if args.next()? != APPLY {
        return None;
    }
    Some(run(args).unwrap_or(false))
}
