use super::{check, spotify_id, AtomicBool, Preview};
use crate::lang::msg;
use serde_json::Value;

const FORMAT: &str = msg::JSON_EMPTY;
const INVALID: &str = msg::JSON_INVALID;

pub(super) fn parse(
    bytes: &[u8],
    name: &str,
    cancel: &AtomicBool,
) -> Result<Vec<Preview>, &'static str> {
    let decoded;
    let bytes = if bytes.starts_with(&[255, 254]) || bytes.starts_with(&[254, 255]) {
        let (pairs, tail) = bytes[2..].as_chunks::<2>();
        if !tail.is_empty() {
            return Err(INVALID);
        }
        let decode = if bytes[0] == 255 {
            u16::from_le_bytes
        } else {
            u16::from_be_bytes
        };
        decoded = char::decode_utf16(pairs.iter().copied().map(decode))
            .collect::<Result<String, _>>()
            .map_err(|_| INVALID)?;
        decoded.as_bytes()
    } else {
        bytes.strip_prefix(&[239, 187, 191]).unwrap_or(bytes)
    };
    check(cancel)?;
    let doc: Value = serde_json::from_slice(bytes).map_err(|_| INVALID)?;
    check(cancel)?;
    playlists(&doc, name, cancel)
}

fn playlists(doc: &Value, name: &str, cancel: &AtomicBool) -> Result<Vec<Preview>, &'static str> {
    let root = doc["data"]
        .get("playlistV2")
        .or_else(|| {
            doc.get("playlist")
                .filter(|p| p.is_object() || p.is_array())
        })
        .unwrap_or(doc);
    let mut result = Vec::new();
    let groups = root
        .get("playlists")
        .or_else(|| root.get("lists"))
        .and_then(Value::as_array);
    if let Some(candidates) = groups.or_else(|| root.as_array()) {
        for group in candidates {
            check(cancel)?;
            if let Some(items) = rows(group) {
                result.push(preview(group, items, name, cancel)?);
            }
        }
    }
    if groups.is_none() && result.is_empty() {
        let items = root.as_array().or_else(|| rows(root)).ok_or(FORMAT)?;
        result.push(preview(root, items, name, cancel)?);
    }
    if result.iter().all(|p| p.list.tracks.is_empty()) {
        return Err(if result.iter().any(|p| !p.missing.is_empty()) {
            FORMAT
        } else {
            msg::EMPTY_LIST
        });
    }
    Ok(result)
}

fn rows(v: &Value) -> Option<&Vec<Value>> {
    v["tracks"]["items"]
        .as_array()
        .or_else(|| v["content"]["items"].as_array())
        .or_else(|| {
            [
                "items",
                "tracks",
                "songs",
                "trackList",
                "likedSongs",
                "favorites",
                "data",
            ]
            .iter()
            .find_map(|k| v.get(k)?.as_array())
        })
}

fn text<'a>(v: &'a Value, keys: &[&str]) -> Option<&'a str> {
    keys.iter()
        .find_map(|k| v.get(k)?.as_str().map(str::trim).filter(|s| !s.is_empty()))
}

fn credit(v: &Value) -> Option<&str> {
    v.as_str()
        .or_else(|| v.get("name")?.as_str())
        .or_else(|| v["profile"]["name"].as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn artist(t: &Value) -> String {
    text(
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
        let a = t["artists"]
            .get("items")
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
    })
}

fn duration(t: &Value) -> u64 {
    let ms = t
        .get("duration_ms")
        .or_else(|| t.get("durationMs"))
        .or_else(|| t["duration"].get("totalMilliseconds"));
    let raw = ms.unwrap_or(&t["duration"]);
    let seconds = raw
        .as_f64()
        .or_else(|| raw.as_str()?.parse().ok())
        .unwrap_or(0.);
    if ms.is_some() || seconds >= 10000. {
        seconds / 1000.
    } else {
        seconds
    }
    .round()
    .clamp(0., 86400.) as u64
}

fn track_id(t: &Value, artist: &str, title: &str, duration: u64) -> String {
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
    .unwrap_or("");
    spotify_id(id).unwrap_or_else(|| {
        let key = format!("{artist}\0{title}\0{duration}");
        let hash = key.bytes().fold(0xcbf29ce484222325u64, |h, b| {
            (h ^ b as u64).wrapping_mul(0x100000001b3)
        });
        format!("json-{hash:016x}")
    })
}

fn preview(
    group: &Value,
    items: &[Value],
    fallback: &str,
    cancel: &AtomicBool,
) -> Result<Preview, &'static str> {
    let name = text(group, &["name", "title", "playlistName"])
        .unwrap_or(fallback)
        .to_owned();
    let mut result = Preview::new(name);
    for item in items {
        check(cancel)?;
        let t = item["itemV2"]
            .get("data")
            .or_else(|| item["item"].get("data"))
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
        let artist = artist(t);
        let duration = duration(t);
        let details = (t["type"] != "episode").then(|| {
            let id = track_id(t, &artist, title, duration);
            let image = text(t, &["image", "cover_url"])
                .or_else(|| t["album"]["images"][0]["url"].as_str())
                .filter(|s| s.starts_with("https://i.scdn.co/"))
                .unwrap_or("")
                .to_owned();
            (id, image)
        });
        result.push(title, artist, duration, details);
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn parse(bytes: &[u8], name: &str) -> Result<Vec<Preview>, &'static str> {
        super::parse(bytes, name, &AtomicBool::new(false))
    }

    #[test]
    fn account_and_api_exports() {
        let src = r#"{"playlists":[{"name":"А","items":[{"track":{"trackName":"Песня","artistName":"Б"}},null,{"track":{"trackName":"Песня","artistName":"Б"}},{"type":"episode","name":"Выпуск","artist":"Автор"}]},{"name":"B","tracks":{"items":[{"item":{"name":"One","artists":[{"name":"A"},{"name":"B"}],"duration_ms":204000,"uri":"spotify:track:7n3WO6ESKS1uCI9fgkGs66"}}]}}]}"#;
        let bytes: Vec<_> = "\u{feff}"
            .encode_utf16()
            .chain(src.encode_utf16())
            .flat_map(u16::to_le_bytes)
            .collect();
        let groups = parse(&bytes, "file").unwrap();
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].missing[0].0, 1);
        assert_eq!(groups[0].missing[1], (3, "Автор — Выпуск".into(), 0));
        assert!(groups[0].list.tracks[0].same(&groups[0].list.tracks[1]));
        let song = &groups[1].list.tracks[0];
        assert_eq!(
            (&*song.artist, song.duration, &*song.id),
            ("A, B", 204, "7n3WO6ESKS1uCI9fgkGs66")
        );
    }

    #[test]
    fn cancellation_stops_empty_groups_and_flat_list_detection() {
        let cancel = AtomicBool::new(true);
        for export in [
            serde_json::json!({"playlists":[{"items":[]}]}),
            serde_json::json!([null]),
        ] {
            assert_eq!(
                playlists(&export, "file", &cancel).err(),
                Some(msg::DOWNLOAD_INTERRUPTED)
            );
        }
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
