mod csv;
mod json;
mod m3u;

use crate::catalog::{List, Track};
use crate::lang::msg;
use std::{fs::File, io::Read, path::Path};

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
        i: usize,
        title: &str,
        artist: String,
        duration: u64,
        id: String,
        image: String,
    ) {
        if title.is_empty() || artist.is_empty() {
            self.missing
                .push((i, format!("{artist} — {title}"), duration));
            return;
        }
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
    (id.len() == 22 && id.bytes().all(|b| b.is_ascii_alphanumeric())).then(|| id.to_owned())
}

fn read_bytes(path: &Path, limit: u64) -> Result<Vec<u8>, &'static str> {
    let mut bytes = Vec::new();
    File::open(path)
        .map_err(|_| READ)?
        .take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| READ)?;
    if bytes.len() as u64 > limit {
        return Err(if limit == JSON_LIMIT {
            msg::JSON_TOO_LARGE
        } else {
            READ
        });
    }
    Ok(bytes)
}

pub fn read(path: &Path) -> Result<Vec<Preview>, &'static str> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    match ext.as_str() {
        "json" => {
            let name = path
                .file_stem()
                .and_then(|v| v.to_str())
                .unwrap_or("Spotify");
            json::parse(&read_bytes(path, JSON_LIMIT)?, name)
        }
        "csv" => csv::parse(&read_bytes(path, FILE_LIMIT)?).map(|preview| vec![preview]),
        "m3u" | "m3u8" => {
            m3u::parse(&read_bytes(path, FILE_LIMIT)?, path).map(|preview| vec![preview])
        }
        _ => Err(READ),
    }
}

#[test]
fn routes_spotify_exports_by_extension() {
    let dir = tempfile::tempdir().unwrap();
    let csv = dir.path().join("export.CsV");
    let json = dir.path().join("Мой список.JSON");
    std::fs::write(&csv, "Title,Artist\nSong,Singer").unwrap();
    std::fs::write(&json, r#"[{"title":"Song","artist":"Singer"}]"#).unwrap();
    let from_csv = read(&csv).unwrap().remove(0).list;
    let from_json = read(&json).unwrap().remove(0).list;
    assert_eq!(from_csv.name, "Spotify");
    assert_eq!(from_json.name, "Мой список");
    assert_eq!(from_json.tracks[0].title, from_csv.tracks[0].title);
    assert_eq!(from_json.tracks[0].artist, from_csv.tracks[0].artist);
}
