#[cfg(windows)]
use super::windows;
#[cfg(not(windows))]
use super::{handshake, image};
use super::{release, work, Outcome, UpdateResult, PAYLOAD};
use std::path::PathBuf;
use tempfile::TempDir;

pub(super) struct Package {
    target: PathBuf,
    #[cfg(unix)]
    original: image::Identity,
    directory: TempDir,
    pub(super) tag: String,
    digest: String,
}

pub(super) fn check() -> UpdateResult {
    #[cfg(windows)]
    let (target, folder) = {
        let root = crate::catalog::root();
        if !work::portable(root) {
            return Ok(Outcome::Manual);
        }
        let root = root.canonicalize().map_err(|_| "portable")?;
        (root.clone(), root)
    };
    #[cfg(not(windows))]
    let (target, folder) = {
        let Some(path) = std::env::var_os("APPIMAGE").filter(|p| !p.is_empty()) else {
            return Ok(Outcome::Manual);
        };
        let image = image::target(std::path::Path::new(&path))?;
        let folder = image.parent().ok_or("image")?.to_owned();
        (image, folder)
    };
    #[cfg(unix)]
    let original = image::identity(&target)?;
    work::clean(&folder);
    let version = env!("CARGO_PKG_VERSION").replace('+', "");
    let Some(asset) = release::latest(&version, cfg!(windows))? else {
        return Ok(Outcome::Current);
    };
    let directory = work::create(&folder)?;
    release::download(&asset, &directory.path().join(PAYLOAD))?;
    Ok(Outcome::Ready(Package {
        target,
        #[cfg(unix)]
        original,
        directory,
        tag: asset.tag,
        digest: asset.digest,
    }))
}

impl Package {
    pub(super) fn install(self) -> UpdateResult {
        let work = self.directory.path();
        #[cfg(windows)]
        {
            windows::launch(&self.target, work, &self.tag, &self.digest)?;
            let _ = self.directory.keep();
        }
        #[cfg(not(windows))]
        {
            #[cfg(unix)]
            let _guard = image::lock(&self.target, self.original)?;
            let result = image::install(&self.target, work, &self.digest, |path| {
                let mut cmd = std::process::Command::new(path);
                cmd.env_remove("APPDIR").env_remove("APPIMAGE");
                if !std::path::Path::new("/dev/fuse").exists() {
                    cmd.arg("--appimage-extract-and-run");
                }
                handshake::restart(&mut cmd)
            });
            if !work::missing(&work.join("previous")) {
                let _ = self.directory.keep();
            }
            result?;
        }
        Ok(Outcome::Restart)
    }
}
