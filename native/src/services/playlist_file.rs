use crate::catalog::{List, Track, AUDIO_EXTENSIONS};
use serde_json::Value;
use std::{fs::File, io::Read, path::Path};

pub struct Preview {
    pub list: List,
    pub skipped: usize,
    pub missing: Vec<(usize, String, u64)>,
}

const FORMAT: &str = "В JSON не найдены песни с названием и исполнителем";
const INVALID: &str = "Некорректный JSON. Проверьте файл и его кодировку.";
const READ: &str = "Не удалось открыть файл";
const CSV_ERROR: &str = "Не удалось прочитать CSV / JSON Spotify";
const LIMIT: u64 = 128 * 1024 * 1024;

pub fn read(path: &Path) -> Result<Vec<Preview>, &'static str> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let limit = match ext.as_str() {
        "json" => LIMIT,
        "csv" | "m3u" | "m3u8" => 32 * 1024 * 1024,
        _ => return Err(READ),
    };
    let mut bytes = Vec::new();
    File::open(path)
        .map_err(|_| READ)?
        .take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| READ)?;
    if bytes.len() as u64 > limit {
        return Err(if ext == "json" {
            "Размер JSON превышает 128 МБ"
        } else {
            READ
        });
    }
    match ext.as_str() {
        "csv" => return csv_preview(&bytes).map(|preview| vec![preview]),
        "m3u" | "m3u8" => return m3u_preview(&bytes, path).map(|preview| vec![preview]),
        _ => {}
    }
    let name = path
        .file_stem()
        .and_then(|v| v.to_str())
        .unwrap_or("Spotify");
    parse(&bytes, name)
}

fn m3u_preview(bytes: &[u8], path: &Path) -> Result<Preview, &'static str> {
    let text = std::str::from_utf8(bytes).map_err(|_| "Сохраните плейлист в UTF-8")?;
    let base = path.parent().ok_or(READ)?;
    let mut result = Preview::new(
        path.file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into(),
    );
    let mut info = None;
    for line in text.trim_start_matches('\u{feff}').lines().map(str::trim) {
        if let Some(title) = line.strip_prefix("#PLAYLIST:") {
            if !title.trim().is_empty() {
                result.list.name = title.trim().to_owned();
            }
        } else if let Some(value) = line.strip_prefix("#EXTINF:") {
            info = value.split_once(',');
        } else if !line.is_empty() && !line.starts_with('#') {
            let metadata = info.take();
            let Some(file) = local_audio(base, line) else {
                result.skipped += 1;
                continue;
            };
            let mut track = Track::local(file);
            if let Some((duration, label)) = metadata {
                track.duration = duration
                    .trim()
                    .parse::<u64>()
                    .unwrap_or_default()
                    .min(86400);
                let (artist, title) = label.trim().split_once(" - ").unwrap_or(("", label));
                if !artist.trim().is_empty() {
                    track.artist = artist.trim().into();
                }
                if !title.trim().is_empty() {
                    track.title = title.trim().into();
                }
            }
            result.list.tracks.push(track);
        }
    }
    if result.list.tracks.is_empty() {
        return Err("В плейлисте нет доступных локальных аудиофайлов");
    }
    Ok(result)
}

fn local_audio(base: &Path, line: &str) -> Option<std::path::PathBuf> {
    let line = line.trim_matches('"');
    if line.contains("://") || line.starts_with("//") || line.starts_with(r"\\") {
        return None;
    }
    #[cfg(not(windows))]
    let line = line.replace('\\', "/");
    let file = base.join(line);
    let ext = file.extension()?.to_str()?;
    (AUDIO_EXTENSIONS.iter().any(|e| ext.eq_ignore_ascii_case(e)) && file.is_file()).then_some(file)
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
        let image = text(t, &["image", "cover_url"])
            .or_else(|| t.pointer("/album/images/0/url")?.as_str())
            .filter(|s| s.starts_with("https://i.scdn.co/"))
            .unwrap_or("")
            .to_owned();
        if t["type"] == "episode" {
            result
                .missing
                .push((i, format!("{artist} — {title}"), duration));
        } else {
            result.push(i, title, artist, duration, id, image);
        }
    }
    result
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
        uri: &str,
        image: String,
    ) {
        if title.is_empty() || artist.is_empty() {
            self.missing
                .push((i, format!("{artist} — {title}"), duration));
            return;
        }
        let id = uri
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

fn csv_preview(bytes: &[u8]) -> Result<Preview, &'static str> {
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    let header = bytes.split(|&b| b == b'\n').next().ok_or(CSV_ERROR)?;
    let delimiter = [b',', b';', b'\t']
        .into_iter()
        .max_by_key(|sep| header.iter().filter(|b| *b == sep).count())
        .unwrap();
    let mut reader = csv::ReaderBuilder::new()
        .delimiter(delimiter)
        .flexible(true)
        .trim(csv::Trim::All)
        .from_reader(bytes);
    let headers = reader.headers().map_err(|_| CSV_ERROR)?;
    let column = |names: &[&str]| {
        names
            .iter()
            .find_map(|key| headers.iter().position(|v| v.eq_ignore_ascii_case(key)))
    };
    let title = column(&["track name", "title", "track"]).ok_or(CSV_ERROR)?;
    let artist =
        column(&["artist name(s)", "artist", "artists", "artist name"]).ok_or(CSV_ERROR)?;
    let ms = column(&["duration (ms)", "duration_ms"]);
    let uri = column(&["track uri", "spotify uri"]);
    let mut result = Preview::new("Spotify".into());
    for (i, row) in reader.records().enumerate() {
        let row = row.map_err(|_| CSV_ERROR)?;
        let millis = ms
            .and_then(|idx| row.get(idx)?.parse::<u64>().ok())
            .unwrap_or_default();
        let duration = (millis as f64 / 1000.).round_ties_even().min(86400.) as u64;
        result.push(
            i,
            row.get(title).unwrap_or_default(),
            row.get(artist).unwrap_or_default().replace('\u{a0}', " "),
            duration,
            uri.and_then(|idx| row.get(idx)).unwrap_or_default(),
            String::new(),
        );
    }
    if result.list.tracks.is_empty() {
        return Err(CSV_ERROR);
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn m3u_resolves_local_paths_and_preserves_duplicates() {
        let dir = std::env::temp_dir().join(format!("kiz-m3u-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let audio = dir.join("А - Песня.MP3");
        let playlist = dir.join("list.M3U8");
        std::fs::write(&audio, []).unwrap();
        let text = format!("\u{feff}#EXTM3U\r\n#PLAYLIST: Мой список\r\n#EXTINF:65,Б - Другая\nА - Песня.MP3\n#EXTINF:10,Пропуск\nmissing.wav\nhttps://example.com/song.mp3\nlist.M3U8\n\"{}\"", audio.display());
        std::fs::write(&playlist, text).unwrap();
        let preview = read(&playlist).unwrap().remove(0);
        std::fs::remove_file(playlist).unwrap();
        std::fs::remove_file(&audio).unwrap();
        std::fs::remove_dir(dir).unwrap();
        assert_eq!(preview.list.name, "Мой список");
        assert_eq!(preview.skipped, 3);
        let tracks = preview.list.tracks;
        assert_eq!(tracks.len(), 2);
        assert!(tracks[0].same(&tracks[1]));
        assert_eq!(tracks[0].artist, "Б");
        assert_eq!(tracks[0].title, "Другая");
        assert_eq!(tracks[0].duration, 65);
        assert_eq!(tracks[1].title, "Песня");
        assert_eq!(tracks[1].duration, 0);
        assert!(m3u_preview(b"#EXTM3U", &audio).is_err());
        assert!(m3u_preview(&[0xff], &audio).is_err());
    }

    #[test]
    fn csv_preserves_quotes_order_and_identity() {
        let input = "\u{feff}Track Name,Artist Name(s),Duration (ms),Track URI\r\n\"One, Two\",Artist,123400,spotify:track:7n3WO6ESKS1uCI9fgkGs66\r\nMissing,,0,\n\"One, Two\",Artist,123400,";
        let preview = csv_preview(input.as_bytes()).unwrap();
        let tracks = &preview.list.tracks;
        assert_eq!(tracks.len(), 2);
        assert_eq!(tracks[0].title, "One, Two");
        assert_eq!(tracks[0].duration, 123);
        assert_eq!(tracks[0].id, "7n3WO6ESKS1uCI9fgkGs66");
        assert_eq!(preview.missing[0].0, 1);
        for sep in [";", "\t"] {
            let input =
                format!("Title{sep}ARTISTS{sep}duration_ms\nOne, Two{sep}Artist{sep}123400");
            assert!(tracks[1].same(&csv_preview(input.as_bytes()).unwrap().list.tracks[0]));
        }
        assert!(csv_preview(b"bad,input\n1,2").is_err());
        assert!(csv_preview(b"title,artist\n,\n").is_err());
    }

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
