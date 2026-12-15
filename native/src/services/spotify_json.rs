use crate::catalog::{List, Track};
use serde_json::Value;
use std::{fs::File, io::Read, path::Path};

pub struct Preview {
    pub list: List,
    pub missing: Vec<(usize, String, u64)>,
}

const FORMAT: &str = "В JSON не найдены песни с названием и исполнителем";
const INVALID: &str = "Некорректный JSON. Проверьте файл и его кодировку.";
const READ: &str = "Не удалось открыть файл";
const LIMIT: u64 = 128 * 1024 * 1024;

pub fn read(path: &Path) -> Result<Vec<Preview>, &'static str> {
    let mut bytes = Vec::new();
    File::open(path)
        .map_err(|_| READ)?
        .take(LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| READ)?;
    if bytes.len() as u64 > LIMIT {
        return Err("Размер JSON превышает 128 МБ");
    }
    let name = path
        .file_stem()
        .and_then(|v| v.to_str())
        .unwrap_or("Spotify");
    parse(&bytes, name)
}

fn parse(bytes: &[u8], name: &str) -> Result<Vec<Preview>, &'static str> {
    let decoded;
    let bytes = if bytes.starts_with(&[255, 254]) || bytes.starts_with(&[254, 255]) {
        if bytes.len() % 2 != 0 {
            return Err(INVALID);
        }
        let le = bytes[0] == 255;
        decoded = char::decode_utf16(bytes[2..].chunks_exact(2).map(|p| {
            if le {
                u16::from_le_bytes([p[0], p[1]])
            } else {
                u16::from_be_bytes([p[0], p[1]])
            }
        }))
        .collect::<Result<String, _>>()
        .map_err(|_| INVALID)?;
        decoded.as_bytes()
    } else {
        bytes.strip_prefix(&[239, 187, 191]).unwrap_or(bytes)
    };
    let doc: Value = serde_json::from_slice(bytes).map_err(|_| INVALID)?;
    let root = doc
        .pointer("/data/playlistV2")
        .or_else(|| {
            doc.get("playlist")
                .filter(|p| p.is_object() || p.is_array())
        })
        .unwrap_or(&doc);
    let mut result = Vec::new();
    let groups = root
        .get("playlists")
        .or_else(|| root.get("lists"))
        .and_then(Value::as_array)
        .or_else(|| {
            root.as_array()
                .filter(|a| a.iter().any(|v| rows(v).is_some()))
        });
    if let Some(groups) = groups {
        for group in groups {
            if let Some(items) = rows(group) {
                result.push(preview(group, items, name));
            }
        }
    } else {
        let items = root.as_array().or_else(|| rows(root)).ok_or(FORMAT)?;
        result.push(preview(root, items, name));
    }
    if result.iter().all(|p| p.list.tracks.is_empty()) {
        return Err(if result.iter().any(|p| !p.missing.is_empty()) {
            FORMAT
        } else {
            "Список пуст"
        });
    }
    Ok(result)
}

fn rows(v: &Value) -> Option<&Vec<Value>> {
    [
        "/tracks/items",
        "/content/items",
        "/items",
        "/tracks",
        "/songs",
        "/trackList",
        "/likedSongs",
        "/favorites",
        "/data",
    ]
    .iter()
    .find_map(|k| v.pointer(k)?.as_array())
}

fn text<'a>(v: &'a Value, keys: &[&str]) -> Option<&'a str> {
    keys.iter()
        .find_map(|k| v.get(k)?.as_str().map(str::trim).filter(|s| !s.is_empty()))
}

fn credit(v: &Value) -> Option<&str> {
    v.as_str()
        .or_else(|| v.get("name")?.as_str())
        .or_else(|| v.pointer("/profile/name")?.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn preview(group: &Value, items: &[Value], fallback: &str) -> Preview {
    let name = text(group, &["name", "title", "playlistName"])
        .unwrap_or(fallback)
        .to_owned();
    let mut list = List {
        name,
        tracks: Vec::new(),
    };
    let mut missing = Vec::new();
    for (i, item) in items.iter().enumerate() {
        let t = item
            .pointer("/itemV2/data")
            .or_else(|| item.pointer("/item/data"))
            .or_else(|| item.get("track").filter(|v| v.is_object()))
            .or_else(|| item.get("item").filter(|v| v.is_object()))
            .unwrap_or(item);
        let title = text(
            t,
            &[
                "trackName",
                "songName",
                "title",
                "name",
                "track",
                "track_name",
                "master_metadata_track_name",
                "Track Name",
            ],
        )
        .unwrap_or("");
        let artist = text(
            t,
            &[
                "artistName",
                "artist",
                "artist_name",
                "subtitle",
                "master_metadata_album_artist_name",
                "Artist Name(s)",
                "Artist",
            ],
        )
        .map(str::to_owned)
        .unwrap_or_else(|| {
            let a = t
                .pointer("/artists/items")
                .or_else(|| t.get("artists"))
                .unwrap_or(&t["artist"]);
            if let Some(items) = a.as_array() {
                items
                    .iter()
                    .filter_map(credit)
                    .collect::<Vec<_>>()
                    .join(", ")
            } else {
                credit(a).unwrap_or("").into()
            }
        });
        let ms = t
            .get("duration_ms")
            .or_else(|| t.get("durationMs"))
            .or_else(|| t.pointer("/duration/totalMilliseconds"));
        let raw = ms.unwrap_or(&t["duration"]);
        let seconds = raw
            .as_f64()
            .or_else(|| raw.as_str()?.parse().ok())
            .unwrap_or(0.);
        let duration = if ms.is_some() || seconds >= 10000. {
            seconds / 1000.
        } else {
            seconds
        }
        .round()
        .clamp(0., 86400.) as u64;
        if title.is_empty() || artist.is_empty() || t["type"] == "episode" {
            missing.push((i, format!("{artist} — {title}"), duration));
            continue;
        }
        let id = text(
            t,
            &[
                "trackUri",
                "uri",
                "spotify_track_uri",
                "track_id",
                "id",
                "url",
                "Track URI",
            ],
        )
        .unwrap_or("")
        .split(['?', '#'])
        .next()
        .unwrap_or("")
        .trim_end_matches('/')
        .rsplit([':', '/'])
        .next()
        .unwrap_or("");
        let id = if id.len() == 22 && id.bytes().all(|b| b.is_ascii_alphanumeric()) {
            id.to_owned()
        } else {
            // Stable local cache identity for exports without Spotify IDs.
            let key = format!("{artist}\0{title}\0{duration}");
            let hash = key.bytes().fold(0xcbf29ce484222325u64, |h, b| {
                (h ^ b as u64).wrapping_mul(0x100000001b3)
            });
            format!("json-{hash:016x}")
        };
        let image = text(t, &["image", "cover_url"])
            .or_else(|| t.pointer("/album/images/0/url")?.as_str())
            .filter(|s| s.starts_with("https://i.scdn.co/"))
            .unwrap_or("")
            .to_owned();
        list.tracks.push(Track {
            source: "sp".into(),
            id,
            artist,
            title: title.into(),
            duration,
            image,
            ..Default::default()
        });
    }
    Preview { list, missing }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn account_and_api_exports() {
        let src = r#"{"playlists":[{"name":"А","items":[{"track":{"trackName":"Песня","artistName":"Б"}},null,{"track":{"trackName":"Песня","artistName":"Б"}}]},{"name":"B","tracks":{"items":[{"item":{"name":"One","artists":[{"name":"A"},{"name":"B"}],"duration_ms":204000,"uri":"spotify:track:7n3WO6ESKS1uCI9fgkGs66"}}]}}]}"#;
        let bytes: Vec<_> = "\u{feff}"
            .encode_utf16()
            .chain(src.encode_utf16())
            .flat_map(u16::to_le_bytes)
            .collect();
        let groups = parse(&bytes, "file").unwrap();
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].missing[0].0, 1);
        assert!(groups[0].list.tracks[0].same(&groups[0].list.tracks[1]));
        let song = &groups[1].list.tracks[0];
        assert_eq!(
            (&*song.artist, song.duration, &*song.id),
            ("A, B", 204, "7n3WO6ESKS1uCI9fgkGs66")
        );
    }
    #[test]
    fn flat_files_and_errors() {
        for input in [
            r#"[{"title":"А","artists":["Б"]}]"#,
            r#"{"tracks":[{"track":"А","artist":"Б"}]}"#,
            r#"[{"master_metadata_track_name":"А","master_metadata_album_artist_name":"Б"}]"#,
        ] {
            assert_eq!(
                parse(input.as_bytes(), "demo").unwrap()[0].list.tracks[0].artist,
                "Б"
            );
        }
        assert_eq!(parse(b"{", "").err(), Some(INVALID));
        assert_eq!(parse(b"{}", "").err(), Some(FORMAT));
    }
}
