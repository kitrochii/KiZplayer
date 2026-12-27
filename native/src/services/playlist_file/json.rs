use super::{spotify_id, Preview};
use serde_json::Value;

const FORMAT: &str = "В JSON не найдены песни с названием и исполнителем";
const INVALID: &str = "Некорректный JSON. Проверьте файл и его кодировку.";

pub(super) fn parse(bytes: &[u8], name: &str) -> Result<Vec<Preview>, &'static str> {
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
    })
}

fn duration(t: &Value) -> u64 {
    let ms = t
        .get("duration_ms")
        .or_else(|| t.get("durationMs"))
        .or_else(|| t.pointer("/duration/totalMilliseconds"));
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

fn preview(group: &Value, items: &[Value], fallback: &str) -> Preview {
    let name = text(group, &["name", "title", "playlistName"])
        .unwrap_or(fallback)
        .to_owned();
    let mut result = Preview::new(name);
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
        let artist = artist(t);
        let duration = duration(t);
        if t["type"] == "episode" {
            result
                .missing
                .push((i, format!("{artist} — {title}"), duration));
        } else {
            let id = track_id(t, &artist, title, duration);
            let image = text(t, &["image", "cover_url"])
                .or_else(|| t.pointer("/album/images/0/url")?.as_str())
                .filter(|s| s.starts_with("https://i.scdn.co/"))
                .unwrap_or("")
                .to_owned();
            result.push(i, title, artist, duration, id, image);
        }
    }
    result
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
