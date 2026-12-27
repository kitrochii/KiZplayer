use super::{Asset, FILE_LIMIT};
use crate::catalog::http::{https_get, response_reader};
use ring::digest::{Context, SHA256};
use std::{
    fs::File,
    io::{self, Read, Write},
    path::Path,
};
use tempfile::NamedTempFile;
use url::Url;

const REDIRECTS: usize = 6;

fn trusted(url: &Url) -> bool {
    url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
        && matches!(
            url.host_str(),
            Some(
                "github.com"
                    | "release-assets.githubusercontent.com"
                    | "objects.githubusercontent.com"
                    | "github-releases.githubusercontent.com"
                    | "github-production-release-asset-2e65be.s3.amazonaws.com"
            )
        )
}

fn fetch(
    asset: &Asset,
    mut request: impl FnMut(&str) -> Result<ureq::Response, &'static str>,
) -> Result<impl Read, &'static str> {
    let mut url = Url::parse(&asset.url).map_err(|_| "transport")?;
    for _ in 0..=REDIRECTS {
        if !trusted(&url) {
            return Err("transport");
        }
        let response = request(url.as_str())?;
        if !matches!(response.status(), 301 | 302 | 303 | 307 | 308) {
            return response_reader(response, asset.size);
        }
        let next = response
            .header("Location")
            .filter(|s| !s.is_empty())
            .ok_or("redirect")?;
        url = url.join(next).map_err(|_| "redirect")?;
    }
    Err("redirect")
}

fn hash_copy(
    mut reader: impl Read,
    mut writer: impl Write,
    mut remaining: u64,
) -> Result<String, &'static str> {
    let mut hash = Context::new(&SHA256);
    let mut chunk = [0; 64 * 1024];
    loop {
        let count = match reader.read(&mut chunk) {
            Ok(0) => break,
            Ok(count) => count,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => return Err("truncated"),
            Err(_) => return Err("read"),
        };
        remaining = remaining.checked_sub(count as u64).ok_or("size")?;
        hash.update(&chunk[..count]);
        writer.write_all(&chunk[..count]).map_err(|_| "write")?;
    }
    if remaining != 0 {
        return Err("truncated");
    }
    Ok(hex::encode(hash.finish().as_ref()))
}

pub(in crate::updates) fn file_digest(path: &Path) -> Result<String, &'static str> {
    let info = path.symlink_metadata().map_err(|_| "read")?;
    if !info.is_file() || !(1..=FILE_LIMIT).contains(&info.len()) {
        return Err("size");
    }
    let file = File::open(path).map_err(|_| "read")?;
    hash_copy(file, io::sink(), info.len())
}

fn save(asset: &Asset, path: &Path, reader: impl Read) -> Result<(), &'static str> {
    let mut temp = NamedTempFile::new_in(path.parent().ok_or("write")?).map_err(|_| "write")?;
    if hash_copy(reader, &mut temp, asset.size)? != asset.digest {
        return Err("checksum");
    }
    temp.as_file().sync_all().map_err(|_| "write")?;
    temp.persist_noclobber(path).map_err(|_| "write")?;
    Ok(())
}

pub(in crate::updates) fn download(asset: &Asset, path: &Path) -> Result<(), &'static str> {
    let reader = fetch(asset, |url| {
        https_get(url)?
            .set("User-Agent", "KiZplayer")
            .set("Accept-Encoding", "identity")
            .call()
            .map_err(|_| "http")
    })?;
    save(asset, path, reader)
}

#[cfg(test)]
mod tests;
