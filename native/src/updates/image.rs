use super::{release, work, PAYLOAD};
use std::{
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
};

#[cfg(test)]
mod tests;

fn inspect(path: &Path) -> io::Result<()> {
    if !path.symlink_metadata()?.is_file() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut header = [0; 20];
    File::open(path)?.read_exact(&mut header)?;
    if &header[..7] != b"\x7fELF\x02\x01\x01"
        || &header[8..11] != b"AI\x02"
        || !matches!(u16::from_le_bytes([header[16], header[17]]), 2 | 3)
        || u16::from_le_bytes([header[18], header[19]]) != 62
    {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(())
}

pub(super) fn target(path: &Path) -> Result<PathBuf, &'static str> {
    let path = path.canonicalize().map_err(|_| "image")?;
    inspect(&path).map_err(|_| "image")?;
    Ok(path)
}

#[cfg(unix)]
#[derive(PartialEq, Eq)]
pub(super) struct Identity {
    device: u64,
    inode: u64,
    length: u64,
    modified: std::time::SystemTime,
}

#[cfg(unix)]
pub(super) fn identity(path: &Path) -> Result<Identity, &'static str> {
    use std::os::unix::fs::MetadataExt;
    let data = path.symlink_metadata().map_err(|_| "image")?;
    Ok(Identity {
        device: data.dev(),
        inode: data.ino(),
        length: data.len(),
        modified: data.modified().map_err(|_| "image")?,
    })
}

#[cfg(unix)]
pub(super) fn lock(path: &Path, original: Identity) -> Result<File, &'static str> {
    let file = File::open(path).map_err(|_| "image")?;
    file.try_lock().map_err(|_| "busy")?;
    if identity(path)? != original {
        return Err("stale");
    }
    Ok(file)
}

#[cfg(unix)]
fn executable(staged: &Path, current: &Path) -> io::Result<()> {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};

    let incoming = staged.symlink_metadata()?;
    if !incoming.is_file() || incoming.nlink() != 1 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut mode = current.symlink_metadata()?.mode() & 0o777;
    if mode & 0o111 == 0 {
        mode |= (mode & 0o444) >> 2;
    }
    fs::set_permissions(staged, fs::Permissions::from_mode(mode))
}

fn backup(image: &Path, work: &Path) -> io::Result<PathBuf> {
    let previous = work.join("previous");
    if fs::hard_link(image, &previous).is_err() {
        let copy = tempfile::NamedTempFile::new_in(work)?;
        fs::copy(image, copy.path())?;
        copy.as_file().sync_all()?;
        copy.persist_noclobber(&previous)?;
    }
    Ok(previous)
}

pub(super) fn install(
    image: &Path,
    work: &Path,
    digest: &str,
    restart: impl FnOnce(&Path) -> io::Result<()>,
) -> Result<(), &'static str> {
    work::validate(work, image.parent().ok_or("image")?)?;
    let staged = work.join(PAYLOAD);
    inspect(image).map_err(|_| "image")?;
    inspect(&staged).map_err(|_| "image")?;
    release::verify(&staged, digest)?;
    #[cfg(unix)]
    executable(&staged, image).map_err(|_| "image")?;

    let previous = backup(image, work).map_err(|_| "backup")?;
    if fs::rename(&staged, image).is_err() {
        let _ = fs::remove_file(&previous);
        return Err("replace");
    }
    if restart(image).is_err() {
        fs::rename(&previous, image).map_err(|_| "rollback")?;
        return Err("restart");
    }
    let _ = File::create_new(work.join("complete"));
    let _ = fs::remove_file(previous);
    Ok(())
}
