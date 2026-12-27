mod csv;
mod json;
mod m3u;

use crate::catalog::{valid_spotify_id, List, Track};
use crate::lang::msg;
use std::{
    fs::File,
    io::ErrorKind,
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};

pub(super) const EXTENSIONS: &[&str] = &["csv", "json", "m3u", "m3u8"];

pub(super) fn extension(path: &Path) -> Option<&'static str> {
    let ext = path.extension()?.to_str()?;
    EXTENSIONS
        .iter()
        .copied()
        .find(|name| ext.eq_ignore_ascii_case(name))
}

const JSON_LIMIT: u64 = 128 * 1024 * 1024;
const FILE_LIMIT: u64 = 32 * 1024 * 1024;
const READ: &str = msg::FILE_OPEN_ERROR;

pub struct Preview {
    pub list: List,
    pub skipped: usize,
    pub missing: Vec<(usize, String, u64)>,
}

impl Preview {
    fn new(name: String) -> Self {
        Self {
            list: List {
                name,
                tracks: Vec::new(),
            },
            missing: Vec::new(),
            skipped: 0,
        }
    }

    fn push(
        &mut self,
        title: &str,
        artist: String,
        duration: u64,
        details: Option<(String, String)>,
    ) {
        let Some((id, image)) = details.filter(|_| !title.is_empty() && !artist.is_empty()) else {
            let i = self.list.tracks.len() + self.missing.len();
            self.missing
                .push((i, format!("{artist} — {title}"), duration));
            return;
        };
        self.list.tracks.push(Track {
            source: "sp".into(),
            id,
            artist,
            title: title.into(),
            duration,
            image,
            ..Default::default()
        });
    }
}

fn spotify_id(uri: &str) -> Option<String> {
    let id = uri
        .split(['?', '#'])
        .next()?
        .trim_end_matches('/')
        .rsplit([':', '/'])
        .next()?;
    valid_spotify_id(id).then(|| id.to_owned())
}

fn read_bytes(path: &Path, limit: u64) -> Result<Vec<u8>, &'static str> {
    let file = File::open(path).map_err(|_| READ)?;
    crate::storage::read_limited(file, limit).map_err(|error| {
        if error.kind() == ErrorKind::FileTooLarge && limit == JSON_LIMIT {
            msg::JSON_TOO_LARGE
        } else {
            READ
        }
    })
}

fn check(cancel: &AtomicBool) -> Result<(), &'static str> {
    if cancel.load(Ordering::Relaxed) {
        return Err(msg::DOWNLOAD_INTERRUPTED);
    }
    Ok(())
}

pub fn read(path: &Path, cancel: &AtomicBool) -> Result<Vec<Preview>, &'static str> {
    check(cancel)?;
    let ext = extension(path).ok_or(READ)?;
    let limit = if ext == "json" {
        JSON_LIMIT
    } else {
        FILE_LIMIT
    };
    let bytes = read_bytes(path, limit)?;
    check(cancel)?;
    match ext {
        "json" => {
            let name = path
                .file_stem()
                .and_then(|v| v.to_str())
                .unwrap_or("Spotify");
            json::parse(&bytes, name, cancel)
        }
        "csv" => csv::parse(&bytes, cancel).map(|preview| vec![preview]),
        _ => m3u::parse(&bytes, path, cancel).map(|preview| vec![preview]),
    }
}

#[test]
fn routes_spotify_exports_by_extension() {
    let dir = tempfile::tempdir().unwrap();
    let csv = dir.path().join("export.CsV");
    let json = dir.path().join("Мой список.JSON");
    std::fs::write(&csv, "Title,Artist\nSong,Singer").unwrap();
    std::fs::write(&json, r#"[{"title":"Song","artist":"Singer"}]"#).unwrap();
    let cancel = AtomicBool::new(false);
    let from_csv = read(&csv, &cancel).unwrap().remove(0).list;
    let from_json = read(&json, &cancel).unwrap().remove(0).list;
    assert_eq!(from_csv.name, "Spotify");
    assert_eq!(from_json.name, "Мой список");
    assert_eq!(from_json.tracks[0].title, from_csv.tracks[0].title);
    assert_eq!(from_json.tracks[0].artist, from_csv.tracks[0].artist);
}
