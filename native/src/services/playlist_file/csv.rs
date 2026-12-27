use super::{check, spotify_id, AtomicBool, Preview};
use crate::lang::msg;
use ::csv::{ReaderBuilder, StringRecord, Trim};

const CSV_ERROR: &str = msg::CSV_ERROR;

fn csv_id(artist: &str, title: &str, seconds: Option<f64>) -> String {
    use ring::digest::{digest, SHA256};
    use std::fmt::Write;

    let mut key = String::with_capacity(artist.len() + title.len() + 24);
    key.push('[');
    for field in [artist, title] {
        for unit in serde_json::to_string(field).unwrap().encode_utf16() {
            if unit < 0x7f {
                key.push(unit as u8 as char);
            } else {
                write!(key, r"\u{unit:04x}").unwrap();
            }
        }
        key.push_str(", ");
    }
    match seconds {
        Some(value) => write!(key, "{value:?}]").unwrap(),
        None => key.push_str("0]"),
    }
    hex::encode(&digest(&SHA256, key.as_bytes()).as_ref()[..16])
}

pub(super) fn parse(bytes: &[u8], cancel: &AtomicBool) -> Result<Preview, &'static str> {
    let bytes = std::str::from_utf8(bytes)
        .map_err(|_| CSV_ERROR)?
        .trim_start_matches(['\u{feff}', ' ', '\r', '\n'])
        .as_bytes();
    let header = bytes
        .split(|&b| matches!(b, b'\r' | b'\n'))
        .next()
        .ok_or(CSV_ERROR)?;
    let delimiter = b"\t;,"
        .iter()
        .copied()
        .max_by_key(|sep| header.iter().filter(|b| *b == sep).count())
        .unwrap();
    let mut reader = ReaderBuilder::new()
        .delimiter(delimiter)
        .flexible(true)
        .trim(Trim::All)
        .from_reader(bytes);
    let headers = reader.headers().map_err(|_| CSV_ERROR)?;
    let columns = |names: &[&str]| {
        names
            .iter()
            .filter_map(|key| headers.iter().position(|v| v.eq_ignore_ascii_case(key)))
            .collect::<Vec<_>>()
    };
    let titles = columns(&["track name", "title", "track"]);
    let artists = columns(&["artist name(s)", "artist", "artists", "artist name"]);
    if titles.is_empty() || artists.is_empty() {
        return Err(CSV_ERROR);
    }
    let durations = columns(&["duration (ms)", "duration_ms"]);
    let uris = columns(&["track uri", "spotify uri"]);
    let mut result = Preview::new("Spotify".into());
    let mut row = StringRecord::new();
    while reader.read_record(&mut row).map_err(|_| CSV_ERROR)? {
        check(cancel)?;
        let field = |indices: &[usize]| {
            indices
                .iter()
                .find_map(|&i| row.get(i).filter(|s| !s.is_empty()))
        };
        let title = field(&titles).unwrap_or_default();
        let artist = field(&artists).unwrap_or_default().replace('\u{a0}', " ");
        let seconds = field(&durations)
            .unwrap_or("0")
            .parse::<u64>()
            .ok()
            .map(|ms| ms as f64 / 1000.);
        let duration = seconds.unwrap_or_default().round_ties_even().min(86400.) as u64;
        let id = field(&uris)
            .and_then(spotify_id)
            .unwrap_or_else(|| csv_id(&artist, title, seconds));
        result.push(title, artist, duration, Some((id, String::new())));
    }
    if result.list.tracks.is_empty() {
        return Err(CSV_ERROR);
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn parse(bytes: &[u8]) -> Result<Preview, &'static str> {
        super::parse(bytes, &AtomicBool::new(false))
    }

    #[test]
    fn csv_preserves_quotes_order_and_identity() {
        let input = "\u{feff}Track Name,Artist Name(s),Duration (ms),Track URI\r\n\"One, Two\",Artist,123400,spotify:track:7n3WO6ESKS1uCI9fgkGs66\r\nMissing,,0,\n\"One, Two\",Artist,123400,";
        let preview = parse(input.as_bytes()).unwrap();
        let tracks = &preview.list.tracks;
        assert_eq!(tracks.len(), 2);
        assert_eq!(tracks[0].title, "One, Two");
        assert_eq!(tracks[0].duration, 123);
        assert_eq!(tracks[0].id, "7n3WO6ESKS1uCI9fgkGs66");
        assert_eq!(preview.missing[0].0, 1);
        for sep in [";", "\t"] {
            let input =
                format!("Title{sep}ARTISTS{sep}duration_ms\nOne, Two{sep}Artist{sep}123400");
            assert!(tracks[1].same(&parse(input.as_bytes()).unwrap().list.tracks[0]));
        }
        assert!(parse(b"bad,input\n1,2").is_err());
        assert!(parse(b"title,artist\n,\n").is_err());
    }

    #[test]
    fn csv_uses_nonempty_aliases_for_each_row() {
        let input = " \r\n\u{feff}  \r\nTrack Name,Title,Artist Name(s),Artist,Duration (ms),duration_ms,Track URI,Spotify URI\r\n\
                     ,Song,,Singer,,12000,,spotify:track:7n3WO6ESKS1uCI9fgkGs66\r\n\
                     First,Second,Primary,Other,32000,9000\r\n\
                     ,Missing";
        let preview = parse(input.as_bytes()).unwrap();
        let tracks = &preview.list.tracks;
        assert_eq!(tracks.len(), 2);
        assert_eq!(tracks[0].id, "7n3WO6ESKS1uCI9fgkGs66");
        assert_eq!(
            (&*tracks[0].title, &*tracks[0].artist, tracks[0].duration),
            ("Song", "Singer", 12)
        );
        assert_eq!(
            (&*tracks[1].title, &*tracks[1].artist, tracks[1].duration),
            ("First", "Primary", 32)
        );
        assert_eq!(preview.missing[0].0, 2);
    }

    #[test]
    fn csv_preserves_legacy_cache_keys_without_uris() {
        let input = "\r\nTitle;Artist;duration_ms\r\nOne, Two;Artist;123400\r\nOne, Two;Artist;123100\r\nSong;Singer\r\nSong;Singer;bad\r\nSong;Singer;12000";
        let tracks = parse(input.as_bytes()).unwrap().list.tracks;
        assert_eq!(tracks[0].duration, tracks[1].duration);
        assert_eq!(tracks[0].id, "466b7b2196b618e2076fa1d8d49a5534");
        assert_eq!(tracks[1].id, "5049f9409c0b36804254fff51346df15");
        assert_eq!(tracks[2].id, "dbce38e00b879cc8d01b2d90e9e64d24");
        assert_eq!(tracks[3].id, "2b970c00ac907cd3020613b84b02ac14");
        assert_eq!(tracks[4].id, "04cb5ad413de7a9691eefd2b3c34cae6");
        assert_eq!(
            csv_id("A 🎥", "Я\"\\\n", Some(123.4)),
            "7cc1c7f4d0019318e5048739154b7267"
        );
    }
}
