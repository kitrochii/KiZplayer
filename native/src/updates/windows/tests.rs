use super::*;
use std::{fs, io::Read};
use tempfile::TempDir;

const LEGACY: &[&str] = &[
    "live.py",
    "music_cache.py",
    "runtime/python.exe",
    "media_lib/yt_dlp/__init__.py",
    "native/update.py",
    "native/sources.py",
];
const CONFIG: &str = "native/telegram-api.json";
const MUSIC: &str = "музыка/song.wav";

#[test]
fn portable_version_is_bounded_utf8() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("portable.txt");
    fs::write(&path, format!("{:64}", "1.7.3a")).unwrap();
    assert_eq!(version(dir.path()).unwrap(), "1.7.3a");
    fs::write(&path, [b' '; 65]).unwrap();
    assert!(version(dir.path()).is_err());
    fs::write(path, [0xff]).unwrap();
    assert!(version(dir.path()).is_err());
}

fn fixture(version: &str) -> (TempDir, TempDir, String) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    for file in LEGACY
        .iter()
        .copied()
        .chain([EXE, "tools/node.exe", CONFIG, MUSIC])
    {
        let path = root.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "old").unwrap();
    }
    fs::write(root.join("portable.txt"), "1.7.3a").unwrap();
    let work = work::create(root).unwrap();
    let file = work.path().join("release.zip");
    fs::write(&file, archive::tests::fixture(version)).unwrap();
    let digest = release::file_digest(&file).unwrap();
    (dir, work, digest)
}

fn original(root: &Path) {
    assert_eq!(version(root).unwrap(), "1.7.3a");
    for file in LEGACY
        .iter()
        .copied()
        .chain([EXE, "tools/node.exe", CONFIG, MUSIC])
    {
        assert_eq!(fs::read(root.join(file)).unwrap(), b"old", "{file}");
    }
    assert!(work::missing(&root.join("native/media.mjs")));
}

#[test]
fn rejects_stale_mismatched_or_damaged_updates_and_git_checkouts() {
    for (incoming, tag) in [
        ("1.7.3a", "1.7.3a"),
        ("1.7.2", "v1.7.2"),
        ("1.8.0", "v1.7.4"),
    ] {
        let (root, work, digest) = fixture(incoming);
        let prepare = |digest| prepare(root.path(), work.path(), tag, digest);
        assert_eq!(prepare("wrong"), Err("checksum"));
        assert_eq!(prepare(&digest), Err("stale"));
        fs::create_dir(root.path().join(".git")).unwrap();
        assert_eq!(prepare(&digest), Err("portable"));
        original(root.path());
    }
}

#[test]
fn replaces_the_portable_build_and_preserves_personal_files() {
    let (dir, work, digest) = fixture("1.7.4");
    let (root, work) = (dir.path(), work.path());
    let staged = prepare(root, work, "v1.7.4", &digest).unwrap();
    replace::install(root, work, &staged, |exe| {
        assert_eq!(fs::read(exe)?, b"new");
        assert_eq!(fs::read(work.join("previous").join(EXE))?, b"old");
        assert_eq!(fs::read(root.join(CONFIG))?, b"old");
        assert_eq!(fs::read(root.join(MUSIC))?, b"old");
        assert!(LEGACY.iter().all(|name| work::missing(&root.join(name))));
        Ok(())
    })
    .unwrap();
    assert_eq!(version(root).unwrap(), "1.7.4");
    assert!(work.join("complete").is_file());
    assert!(work::missing(&work.join("previous")));
    assert!(work::missing(&work.join("release.zip")));
}

#[test]
fn unrelated_folders_with_legacy_names_are_left_alone() {
    let (dir, work, digest) = fixture("1.7.4");
    let root = dir.path();
    for name in [
        "native/update.py",
        "runtime/python.exe",
        "media_lib/yt_dlp/__init__.py",
    ] {
        fs::remove_file(root.join(name)).unwrap();
    }
    for name in ["runtime", "media_lib"] {
        fs::write(root.join(name).join("user.txt"), "user").unwrap();
    }
    let staged = prepare(root, work.path(), "1.7.4", &digest).unwrap();
    replace::install(root, work.path(), &staged, |_| Ok(())).unwrap();
    for name in [
        "runtime/user.txt",
        "media_lib/user.txt",
        "live.py",
        "music_cache.py",
    ] {
        assert!(root.join(name).is_file());
    }
}

#[test]
fn last_move_failure_and_failed_start_restore_every_file() {
    for fail_start in [false, true] {
        let (dir, work, digest) = fixture("1.7.4");
        let (root, work) = (dir.path(), work.path());
        let staged = prepare(root, work, "v1.7.4", &digest).unwrap();
        if !fail_start {
            fs::remove_file(staged.join(EXE)).unwrap();
        }
        let result = replace::install(root, work, &staged, |exe| {
            assert!(fail_start);
            assert_eq!(fs::read(exe)?, b"new");
            Err(io::ErrorKind::BrokenPipe.into())
        });
        assert_eq!(result, Err(if fail_start { "restart" } else { "replace" }));
        original(root);
        assert_eq!(fs::read(staged.join("native/media.mjs")).unwrap(), b"new");
        assert!(work::missing(&work.join("previous")));
        assert!(work::missing(&work.join("complete")));
    }
}

#[test]
fn blocked_rollback_keeps_the_old_executable_and_new_user_files() {
    let (dir, work, digest) = fixture("1.7.4");
    let (root, work) = (dir.path(), work.path());
    let staged = prepare(root, work, "v1.7.4", &digest).unwrap();
    let result = replace::install(root, work, &staged, |exe| {
        fs::rename(exe, staged.join(EXE))?;
        fs::write(exe, "user")?;
        Err(io::ErrorKind::PermissionDenied.into())
    });
    assert_eq!(result, Err("rollback"));
    work::clean(root);
    assert_eq!(fs::read(work.join("previous").join(EXE)).unwrap(), b"old");
    assert_eq!(fs::read(root.join(EXE)).unwrap(), b"user");
    assert_eq!(fs::read(root.join(CONFIG)).unwrap(), b"old");
}

#[test]
fn only_one_helper_can_apply_an_update() {
    let dir = tempfile::tempdir().unwrap();
    let guard = lock(dir.path()).unwrap();
    assert!(lock(dir.path()).is_err());
    drop(guard);
    assert!(lock(dir.path()).is_ok());
}

#[test]
fn waits_for_player_exit_and_rejects_another_executable() {
    const CHILD: &str = "KIZPLAYER_TEST_WAIT";
    if env::var_os(CHILD).is_some() {
        io::stdin().read_to_end(&mut Vec::new()).unwrap();
        return;
    }
    let exe = env::current_exe().unwrap();
    assert!(Player::open(0, &exe).is_err());
    assert!(Player::open(process::id(), &exe).is_err());
    let mut child = Command::new(&exe)
        .env(CHILD, "1")
        .args([
            "--exact",
            "updates::windows::tests::waits_for_player_exit_and_rejects_another_executable",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let other = tempfile::NamedTempFile::new().unwrap();
    assert!(Player::open(child.id(), other.path()).is_err());
    let player = Player::open(child.id(), &exe).unwrap();
    assert_eq!(player.wait(0), Err("exit"));
    drop(child.stdin.take());
    player.wait(5000).unwrap();
    assert!(child.wait().unwrap().success());
}
