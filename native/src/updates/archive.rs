#[cfg(test)]
pub(super) mod tests;

use icu_normalizer::ComposingNormalizerBorrowed;
use regex::Regex;
use std::{
    collections::HashSet,
    fs::{self, File},
    io::{self, BufReader, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::LazyLock,
};
use zip::{HasZipMetadata, ZipArchive};

const MAX_BYTES: u64 = 1200 * 1024 * 1024;
const MAX_ENTRIES: u64 = 100_000;
pub(super) const EXE: &str = "KiZPlayer-NEO.exe";
pub(super) const ROOT_DIRS: &[&str] = &["native", "tools"];
pub(super) const ROOT_FILES: &[&str] = &[
    "KiZPlayer-NEO-DX12.cmd",
    "NOTICE.txt",
    "RELEASE.md",
    "portable.txt",
    EXE,
];
pub(super) const REQUIRED: &[&str] = &[
    EXE,
    "portable.txt",
    "native/package.json",
    "native/media.mjs",
    "native/services.mjs",
    "tools/node.exe",
    "tools/ffmpeg.exe",
];

fn declared_entries(reader: &mut (impl Read + Seek)) -> io::Result<u64> {
    let len = reader
        .seek(SeekFrom::End(0))?
        .min(22 + 20 + u16::MAX as u64);
    reader.seek(SeekFrom::End(-(len as i64)))?;
    let mut tail = vec![0; len as usize];
    reader.read_exact(&mut tail)?;
    let (at, end) = tail
        .windows(22)
        .enumerate()
        .rfind(|(pos, bytes)| {
            bytes.starts_with(b"PK\x05\x06")
                && pos + 22 + u16::from_le_bytes([bytes[20], bytes[21]]) as usize == tail.len()
        })
        .ok_or(io::ErrorKind::InvalidData)?;
    let locator = at.checked_sub(20).map(|pos| &tail[pos..at]);
    if let Some(record) = locator.filter(|bytes| bytes.starts_with(b"PK\x06\x07")) {
        let offset = u64::from_le_bytes(record[8..16].try_into().unwrap());
        reader.seek(SeekFrom::Start(offset))?;
        let mut zip64 = [0; 40];
        reader.read_exact(&mut zip64)?;
        if !zip64.starts_with(b"PK\x06\x06") {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(u64::from_le_bytes(zip64[32..40].try_into().unwrap()))
    } else {
        Ok(u16::from_le_bytes([end[10], end[11]]) as u64)
    }
}

fn destination<'a>(name: &'a str, seen: &mut HashSet<String>) -> Result<&'a str, &'static str> {
    static INVALID: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
            r"(?i)^(?:con|prn|aux|nul|conin\$|conout\$|(?:com|lpt)[0-9¹²³]) *(?:\.|$)",
            r#"|[<>:"\\|?*\x00-\x1f]|[ .]$"#,
        ))
        .unwrap()
    });
    let relative = if name == "KiZPlayer-NEO/" {
        ""
    } else {
        let path = name.strip_prefix("KiZPlayer-NEO/").ok_or("archive root")?;
        let allowed = path
            .split_once('/')
            .is_some_and(|(dir, _)| ROOT_DIRS.contains(&dir));
        if !allowed && !ROOT_FILES.contains(&path) {
            return Err("archive root");
        }
        let relative = path.strip_suffix('/').unwrap_or(path);
        if relative
            .split('/')
            .any(|part| part.is_empty() || INVALID.is_match(part))
        {
            return Err("archive path");
        }
        relative
    };
    let key = ComposingNormalizerBorrowed::new_nfc()
        .normalize(relative)
        .to_lowercase();
    if !seen.insert(key) {
        return Err("archive duplicate");
    }
    Ok(relative)
}

fn unpack(file: File, staged: &Path) -> Result<(), &'static str> {
    let mut reader = BufReader::new(file);
    let count = declared_entries(&mut reader).map_err(|_| "archive")?;
    if count > MAX_ENTRIES {
        return Err("archive entries");
    }
    let mut archive = ZipArchive::new(reader).map_err(|_| "archive")?;
    if archive.len() as u64 != count {
        return Err("archive duplicate");
    }
    let mut remaining = MAX_BYTES;
    let mut seen = HashSet::with_capacity(archive.len());
    for i in 0..archive.len() {
        let entry = archive.by_index(i).map_err(|_| "archive")?;
        let directory = entry.name().ends_with('/');
        let attrs = entry.get_metadata().external_attributes;
        let mode = (attrs >> 16) & 0xf000;
        let expected = if directory { 0x4000 } else { 0x8000 };
        if attrs & 0x400 != 0
            || (mode != 0 && mode != expected)
            || (!directory && attrs & 0x10 != 0)
        {
            return Err("archive link");
        }
        let size = entry.size();
        remaining = remaining.checked_sub(size).ok_or("archive size")?;
        let target = staged.join(destination(entry.name(), &mut seen)?);
        if directory {
            if size != 0 || !matches!(entry.take(1).read(&mut [0u8]), Ok(0)) {
                return Err("archive directory");
            }
            fs::create_dir_all(target).map_err(|_| "archive directory")?;
        } else {
            fs::create_dir_all(target.parent().ok_or("archive path")?)
                .map_err(|_| "archive directory")?;
            let mut output = File::create_new(target).map_err(|_| "archive file")?;
            let written =
                io::copy(&mut entry.take(size + 1), &mut output).map_err(|_| "archive checksum")?;
            if written != size {
                return Err("archive size");
            }
        }
    }
    for name in REQUIRED {
        if !staged
            .join(name)
            .symlink_metadata()
            .is_ok_and(|m| m.is_file() && m.len() > 0)
        {
            return Err("incomplete");
        }
    }
    Ok(())
}

pub(super) fn extract(file: &Path, work: &Path) -> Result<PathBuf, &'static str> {
    let target = work.join("KiZPlayer-NEO");
    if !super::work::missing(&target) || !file.symlink_metadata().is_ok_and(|m| m.is_file()) {
        return Err("archive path");
    }
    let temp = tempfile::tempdir_in(work).map_err(|_| "archive directory")?;
    unpack(File::open(file).map_err(|_| "archive")?, temp.path())?;
    fs::rename(temp.path(), &target).map_err(|_| "archive directory")?;
    let _ = temp.keep();
    Ok(target)
}
