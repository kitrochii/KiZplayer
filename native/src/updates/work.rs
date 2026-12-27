use std::{
    fs::{self, File},
    io,
    path::Path,
    time::Duration,
};
use tempfile::TempDir;

const PREFIX: &str = ".kiz-update-";
const MAX_AGE: Duration = Duration::from_secs(24 * 3600);

fn named(path: &Path) -> bool {
    path.file_name()
        .and_then(|s| s.to_str())
        .and_then(|s| s.strip_prefix(PREFIX))
        .is_some_and(|id| {
            (6..=12).contains(&id.len())
                && id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        })
}

pub(super) fn missing(path: &Path) -> bool {
    path.symlink_metadata()
        .is_err_and(|e| e.kind() == io::ErrorKind::NotFound)
}

#[cfg(any(windows, test))]
pub(super) fn portable(root: &Path) -> bool {
    root.join("portable.txt")
        .symlink_metadata()
        .is_ok_and(|m| m.is_file())
        && missing(&root.join(".git"))
}

pub(super) fn create(parent: &Path) -> Result<TempDir, &'static str> {
    let dir = tempfile::Builder::new()
        .prefix(PREFIX)
        .rand_bytes(10)
        .tempdir_in(parent)
        .map_err(|_| "staging")?;
    File::create_new(dir.path().join("staging")).map_err(|_| "staging")?;
    Ok(dir)
}

fn marker(work: &Path) -> Option<fs::Metadata> {
    if !named(work) || !work.symlink_metadata().ok()?.is_dir() || !missing(&work.join("previous")) {
        return None;
    }
    let file = work.join("staging").symlink_metadata().ok()?;
    (file.is_file() && file.len() == 0).then_some(file)
}

pub(super) fn validate(work: &Path, parent: &Path) -> Result<(), &'static str> {
    if !work.is_absolute() || marker(work).is_none() || !missing(&work.join("complete")) {
        return Err("staging");
    }
    let parent = parent.canonicalize().map_err(|_| "staging")?;
    let actual = work.canonicalize().map_err(|_| "staging")?;
    if actual.parent() != Some(&parent) || actual.file_name() != work.file_name() {
        return Err("staging");
    }
    Ok(())
}

pub(super) fn clean(parent: &Path) {
    let Ok(items) = parent.read_dir() else { return };
    for entry in items.flatten() {
        let path = entry.path();
        let Some(info) = marker(&path) else { continue };
        let complete = path
            .join("complete")
            .symlink_metadata()
            .is_ok_and(|m| m.is_file());
        let stale = info
            .modified()
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|t| t > MAX_AGE);
        if complete || stale {
            let _ = fs::remove_dir_all(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::SystemTime;

    #[test]
    fn only_a_portable_installation_outside_a_checkout_can_be_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        assert!(!portable(root));
        fs::write(root.join("portable.txt"), "1.7.3a").unwrap();
        assert!(portable(root));
        fs::create_dir(root.join(".git")).unwrap();
        assert!(!portable(root));
    }

    #[test]
    fn cleanup_preserves_active_work_unmarked_folders_and_backups() {
        let dir = tempfile::tempdir().unwrap();
        let parent = dir.path();
        let done = create(parent).unwrap().keep();
        let stale = create(parent).unwrap().keep();
        let fresh = create(parent).unwrap().keep();
        let reserved = create(parent).unwrap().keep();
        let other = parent.join(".kiz-update-manual");
        fs::create_dir(&other).unwrap();
        File::create_new(other.join("complete")).unwrap();
        File::create_new(done.join("complete")).unwrap();
        fs::create_dir(reserved.join("previous")).unwrap();
        for path in [&reserved, &stale] {
            File::options()
                .write(true)
                .open(path.join("staging"))
                .unwrap()
                .set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(1))
                .unwrap();
        }
        assert!(validate(&fresh, parent).is_ok());
        assert!(validate(&fresh, &other).is_err());
        for path in [&done, &reserved, &other] {
            assert!(validate(path, parent).is_err());
        }
        clean(parent);
        assert!(!done.exists() && !stale.exists());
        assert!(fresh.exists() && reserved.exists() && other.exists());
    }
}
