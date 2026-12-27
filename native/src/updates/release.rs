mod transfer;

#[cfg(test)]
mod tests;

pub(super) use transfer::{download, file_digest};

use crate::catalog::http::{https_get, response_bytes};
use serde_json::Value;
use std::{path::Path, time::Duration};

const API: &str = "https://api.github.com/repos/kitrochii/KiZplayer/releases/latest";
const DOWNLOADS: &str = "https://github.com/kitrochii/KiZplayer/releases/download";
const METADATA_LIMIT: u64 = 4 * 1024 * 1024;
const FILE_LIMIT: u64 = 400 * 1024 * 1024;

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Asset {
    pub(super) tag: String,
    pub(super) digest: String,
    url: String,
    size: u64,
}

fn version(tag: &str) -> Result<([u64; 3], Option<u8>), &'static str> {
    let tag = tag.strip_prefix('v').unwrap_or(tag);
    let suffix = tag.bytes().next_back().filter(u8::is_ascii_lowercase);
    let mut parts = tag[..tag.len() - usize::from(suffix.is_some())].split('.');
    let mut numbers = [0; 3];
    for number in &mut numbers {
        let part = parts.next().ok_or("version")?;
        if !part.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err("version");
        }
        *number = part.parse().map_err(|_| "version")?;
        if *number > 9_007_199_254_740_991 {
            return Err("version");
        }
    }
    if parts.next().is_some() {
        return Err("version");
    }
    Ok((numbers, suffix))
}

pub(super) fn newer(tag: &str, current: &str) -> Result<bool, &'static str> {
    Ok(version(tag)? > version(current)?)
}

fn asset(release: &Value, current: &str, windows: bool) -> Result<Option<Asset>, &'static str> {
    if release["draft"] != false || release["prerelease"] != false {
        return Ok(None);
    }
    let tag = release["tag_name"].as_str().ok_or("version")?;
    if !newer(tag, current)? {
        return Ok(None);
    }
    let version = tag.strip_prefix('v').unwrap_or(tag);
    let suffix = if windows {
        "windows-x64.zip"
    } else {
        "linux-x86_64.AppImage"
    };
    let name = format!("KiZPlayer-NEO-{version}-{suffix}");
    let file = release["assets"]
        .as_array()
        .and_then(|files| files.iter().find(|file| file["name"] == name))
        .ok_or("asset")?;
    let url = format!("{DOWNLOADS}/{tag}/{name}");
    if file["browser_download_url"] != url {
        return Err("asset");
    }
    let size = file["size"]
        .as_u64()
        .filter(|n| (1..=FILE_LIMIT).contains(n))
        .ok_or("asset")?;
    let digest = file["digest"]
        .as_str()
        .and_then(|s| s.strip_prefix("sha256:"))
        .filter(|s| {
            s.len() == 64
                && s.bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        })
        .ok_or("digest")?;
    Ok(Some(Asset {
        tag: tag.into(),
        url,
        size,
        digest: digest.into(),
    }))
}

fn metadata(response: ureq::Response) -> Result<Value, &'static str> {
    let bytes = response_bytes(response, METADATA_LIMIT)?;
    serde_json::from_slice(&bytes).map_err(|_| "metadata")
}

pub(super) fn verify(path: &Path, digest: &str) -> Result<(), &'static str> {
    if file_digest(path)? != digest {
        return Err("checksum");
    }
    Ok(())
}

pub(super) fn latest(current: &str, windows: bool) -> Result<Option<Asset>, &'static str> {
    version(current)?;
    let response = https_get(API)?
        .timeout(Duration::from_secs(30))
        .set("User-Agent", &format!("KiZplayer/{current}"))
        .set("Accept", "application/vnd.github+json")
        .set("Accept-Encoding", "identity")
        .call()
        .map_err(|_| "http")?;
    asset(&metadata(response)?, current, windows)
}
