use super::*;
use tempfile::TempDir;

const HEADER: &[u8] = b"\x7fELF\x02\x01\x01\0AI\x02\0\0\0\0\0\x02\0\x3e\0";

fn image(label: &[u8]) -> Vec<u8> {
    [HEADER, label].concat()
}

fn fixture() -> (TempDir, TempDir, PathBuf, String) {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("Мой плеер.AppImage");
    fs::write(&file, image(b"old")).unwrap();
    let file = target(&file).unwrap();
    let work = work::create(file.parent().unwrap()).unwrap();
    let staged = work.path().join(PAYLOAD);
    fs::write(&staged, image(b"new")).unwrap();
    let digest = release::file_digest(&staged).unwrap();
    (dir, work, file, digest)
}

#[test]
fn rejects_unknown_images_and_damaged_downloads_before_replacing() {
    let (_dir, work, file, digest) = fixture();
    let staged = work.path().join(PAYLOAD);
    assert!(install(&file, work.path(), &"0".repeat(64), |_| panic!()).is_err());
    for (pos, value) in [(0, 0), (4, 1), (5, 2), (8, 0), (10, 1), (16, 1), (18, 40)] {
        let mut bad = image(b"bad");
        bad[pos] = value;
        fs::write(&staged, bad).unwrap();
        let sum = release::file_digest(&staged).unwrap();
        assert!(target(&staged).is_err());
        assert!(install(&file, work.path(), &sum, |_| panic!()).is_err());
    }
    fs::write(&staged, image(b"new")).unwrap();
    fs::write(&file, &HEADER[..19]).unwrap();
    assert!(install(&file, work.path(), &digest, |_| panic!()).is_err());
    assert_eq!(fs::read(&file).unwrap(), &HEADER[..19]);
    assert_eq!(fs::read(staged).unwrap(), image(b"new"));
    assert!(!work.path().join("previous").exists());
    assert!(!work.path().join("complete").exists());
}

#[test]
fn rejects_foreign_staging_and_keeps_unfinished_backup() {
    let (_dir, work, file, digest) = fixture();
    let (_other, external, _, _) = fixture();
    assert!(install(&file, external.path(), &digest, |_| panic!()).is_err());
    let previous = work.path().join("previous");
    fs::write(&previous, b"recover").unwrap();
    assert!(install(&file, work.path(), &digest, |_| panic!()).is_err());
    assert_eq!(fs::read(previous).unwrap(), b"recover");
    assert_eq!(fs::read(file).unwrap(), image(b"old"));
    assert_eq!(fs::read(work.path().join(PAYLOAD)).unwrap(), image(b"new"));
}

#[test]
fn keeps_previous_until_restart_and_marks_success_only_afterwards() {
    let (_dir, work, file, digest) = fixture();
    let previous = work.path().join("previous");
    let complete = work.path().join("complete");
    install(&file, work.path(), &digest, |exe| {
        assert_eq!(exe, file);
        assert_eq!(fs::read(exe)?, image(b"new"));
        assert_eq!(fs::read(&previous)?, image(b"old"));
        assert!(!complete.exists());
        Ok(())
    })
    .unwrap();
    assert_eq!(fs::read(file).unwrap(), image(b"new"));
    assert!(complete.is_file());
    assert!(!previous.exists());
    assert!(!work.path().join(PAYLOAD).exists());
    let updated = work.keep();
    work::clean(updated.parent().unwrap());
    assert!(!updated.exists());
}

#[test]
fn cleanup_failure_after_restart_does_not_report_a_failed_install() {
    let (_dir, work, file, digest) = fixture();
    let complete = work.path().join("complete");
    install(&file, work.path(), &digest, |_| fs::create_dir(&complete)).unwrap();
    assert!(complete.is_dir());
    assert!(!work.path().join("previous").exists());
    assert_eq!(fs::read(file).unwrap(), image(b"new"));
}

#[cfg(windows)]
#[test]
fn locked_destination_keeps_the_old_image_and_the_complete_download() {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ;

    let (_dir, work, file, digest) = fixture();
    let _locked = File::options()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(&file)
        .unwrap();
    assert!(install(&file, work.path(), &digest, |_| panic!()).is_err());
    assert_eq!(fs::read(file).unwrap(), image(b"old"));
    release::verify(&work.path().join(PAYLOAD), &digest).unwrap();
    assert!(!work.path().join("complete").exists());
}

#[test]
fn failed_restart_restores_running_version() {
    let (_dir, work, file, digest) = fixture();
    let result = install(&file, work.path(), &digest, |exe| {
        assert_eq!(fs::read(exe)?, image(b"new"));
        Err(io::ErrorKind::PermissionDenied.into())
    });
    assert_eq!(result, Err("restart"));
    assert_eq!(fs::read(file).unwrap(), image(b"old"));
    assert!(!work.path().join("complete").exists());
    assert!(!work.path().join("previous").exists());
}

#[test]
fn blocked_rollback_keeps_the_recovery_copy() {
    let (_dir, work, file, digest) = fixture();
    let result = install(&file, work.path(), &digest, |exe| {
        fs::rename(exe, work.path().join("failed"))?;
        fs::create_dir(exe)?;
        Err(io::ErrorKind::PermissionDenied.into())
    });
    assert_eq!(result, Err("rollback"));
    assert_eq!(
        fs::read(work.path().join("previous")).unwrap(),
        image(b"old")
    );
    assert!(!work.path().join("complete").exists());
}

#[cfg(unix)]
#[test]
fn rejects_a_concurrent_install_and_a_different_image_at_the_same_path() {
    let (dir, _work, file, _) = fixture();
    let guard = lock(&file, identity(&file).unwrap()).unwrap();
    assert_eq!(lock(&file, identity(&file).unwrap()).unwrap_err(), "busy");
    drop(guard);
    let initial = identity(&file).unwrap();
    fs::rename(&file, dir.path().join("moved")).unwrap();
    fs::write(&file, image(b"alt")).unwrap();
    assert_eq!(lock(&file, initial).unwrap_err(), "stale");
    assert_eq!(fs::read(file).unwrap(), image(b"alt"));
}

#[cfg(unix)]
#[test]
fn running_file_stays_readable_and_new_permissions_strip_special_bits() {
    use std::os::unix::fs::PermissionsExt;

    let (_dir, work, file, digest) = fixture();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o4750)).unwrap();
    let mut running = File::open(&file).unwrap();
    install(&file, work.path(), &digest, |exe| {
        assert_eq!(exe.metadata()?.permissions().mode() & 0o7777, 0o750);
        let mut bytes = vec![];
        running.read_to_end(&mut bytes)?;
        assert_eq!(bytes, image(b"old"));
        Ok(())
    })
    .unwrap();
}

#[cfg(unix)]
#[test]
fn rejects_linked_download_before_setting_permissions() {
    use std::os::unix::fs::{symlink, PermissionsExt};

    let (dir, work, file, digest) = fixture();
    let staged = work.path().join(PAYLOAD);
    let separate = dir.path().join("other");
    fs::rename(&staged, &separate).unwrap();
    fs::set_permissions(&separate, fs::Permissions::from_mode(0o600)).unwrap();
    symlink(&separate, &staged).unwrap();
    assert!(install(&file, work.path(), &digest, |_| panic!()).is_err());
    fs::remove_file(&staged).unwrap();
    fs::hard_link(&separate, &staged).unwrap();
    assert!(install(&file, work.path(), &digest, |_| panic!()).is_err());
    assert_eq!(
        separate.metadata().unwrap().permissions().mode() & 0o777,
        0o600
    );
    assert_eq!(fs::read(file).unwrap(), image(b"old"));
}

#[test]
#[ignore = "requires KIZ_TEST_APPIMAGE"]
fn replaces_built_appimage() {
    let source = target(Path::new(&std::env::var_os("KIZ_TEST_APPIMAGE").unwrap())).unwrap();
    let digest = release::file_digest(&source).unwrap();
    let (_dir, work, file, _) = fixture();
    fs::copy(&source, work.path().join(PAYLOAD)).unwrap();
    install(&file, work.path(), &digest, |exe| {
        release::verify(exe, &digest).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_ne!(exe.metadata()?.permissions().mode() & 0o111, 0);
        }
        Ok(())
    })
    .unwrap();
    release::verify(&source, &digest).unwrap();
    assert!(work.path().join("complete").is_file());
}
