use super::{adapter, get, val, Res, Track};
use crate::lang::msg;
use serde_json::Value;

pub const SOURCES: [&str; 7] = [
    "YouTube Music",
    "Audius",
    "SoundCloud",
    "Deezer",
    "iTunes",
    "Bandcamp",
    msg::ALL_CATALOGS,
];
pub const ALL: usize = 6;

const INVALID_CATALOG: &str = msg::CATALOG_ERROR;

fn streaming_action(
    query: &str,
    source: usize,
    fallback: bool,
) -> Option<(&'static str, &'static str)> {
    if query.contains("://") || query.starts_with("spotify:") {
        return None;
    }
    match source {
        ALL => Some(("combined-live", "")),
        0 if fallback => Some(("search", "--fallback")),
        2 if fallback => Some(("sc-search", "--fallback")),
        5 if fallback => Some(("bandcamp", "--fallback")),
        _ => None,
    }
}

pub fn interactive_search(
    q: &str,
    source: usize,
    fallback: bool,
    partial: impl FnMut(Vec<Track>),
) -> Res<Vec<Track>> {
    let q = q.trim();
    let Some((action, option)) = streaming_action(q, source, fallback) else {
        return search(q, source);
    };
    let tracks = adapter::stream(&[action, q, option], partial)?;
    serde_json::from_value(tracks).map_err(|_| INVALID_CATALOG.into())
}

pub fn search(q: &str, source: usize) -> Res<Vec<Track>> {
    let q = q.trim();
    let (action, error) = if q.starts_with("spotify:track:")
        || q.starts_with("https://open.spotify.com/") && q.contains("/track/")
    {
        ("spotify-track", INVALID_CATALOG)
    } else {
        match source {
            0 => ("search", msg::YOUTUBE_SEARCH_ERROR),
            2 => ("sc-search", msg::SOUNDCLOUD_SEARCH_ERROR),
            3 | 4 => return search_previews(q, source == 4),
            5 => ("bandcamp", INVALID_CATALOG),
            ALL => ("combined", INVALID_CATALOG),
            _ => return search_audius(q),
        }
    };
    serde_json::from_value(adapter::request(&[action, q])?).map_err(|_| error.into())
}

fn search_previews(q: &str, apple: bool) -> Res<Vec<Track>> {
    let request = if apple {
        get("https://itunes.apple.com/search")
            .query("entity", "song")
            .query("term", q)
    } else {
        get("https://api.deezer.com/search").query("q", q)
    };
    let data: Value = request
        .query("limit", "100")
        .call()
        .map_err(|_| msg::CATALOG_UNAVAILABLE)?
        .into_json()
        .map_err(|_| INVALID_CATALOG)?;
    let rows = data[if apple { "results" } else { "data" }]
        .as_array()
        .ok_or(msg::CATALOG_UNAVAILABLE)?;
    Ok(rows
        .iter()
        .filter_map(|row| preview_track(row, apple))
        .collect())
}

fn preview_track(row: &Value, apple: bool) -> Option<Track> {
    let preview = row[if apple { "previewUrl" } else { "preview" }].as_str()?;
    if !preview.starts_with("https://") {
        return None;
    }
    let track = if apple {
        Track {
            id: row["trackId"].as_u64()?.to_string(),
            artist: val(&row["artistName"]),
            title: val(&row["trackName"]),
            image: val(&row["artworkUrl100"]).replace("100x100bb", "500x500bb"),
            source: "it".into(),
            duration: 30,
            ..Default::default()
        }
    } else {
        Track {
            id: row["id"].as_u64()?.to_string(),
            artist: val(&row["artist"]["name"]),
            title: val(&row["title"]),
            image: val(&row["album"]["cover_big"]),
            source: "dz".into(),
            duration: 30,
            ..Default::default()
        }
    };
    Some(track)
}

fn search_audius(q: &str) -> Res<Vec<Track>> {
    let data: Value = get("https://api.audius.co/v1/tracks/search")
        .query("query", q)
        .query("limit", "32")
        .call()
        .map_err(|_| msg::AUDIUS_TIMEOUT)?
        .into_json()
        .map_err(|_| msg::AUDIUS_INVALID)?;
    let rows = data["data"].as_array().ok_or(msg::NO_MATCHES)?;
    Ok(rows.iter().filter_map(audius_track).collect())
}

fn audius_track(row: &Value) -> Option<Track> {
    if row["is_streamable"] != true || row["is_stream_gated"] == true {
        return None;
    }
    Some(Track {
        id: val(&row["id"]),
        title: val(&row["title"]),
        artist: val(&row["user"]["name"]),
        source: "au".into(),
        duration: row["duration"].as_u64().unwrap_or(0),
        image: val(&row["artwork"]["480x480"]),
        url: format!(
            "https://audius.co{}",
            row["permalink"].as_str().unwrap_or_default()
        ),
    })
}

pub fn suggestions() -> Vec<Track> {
    let mut tracks = vec![Track::demo()];
    for (id, title, artist, duration, img) in [
        (
            "93v00",
            "Star Hunter (Cinematic Synthwave)",
            "Blythelyبب",
            292,
            "QmaLjEpuk3ZkjrSn79oS5qYnYPKLMFSpocrZJBsTnMCTtC",
        ),
        (
            "zZpdO",
            "Synthwave",
            "Composer Squad",
            197,
            "Qmc89Bm7K16b9QQ6sAX1KXqPxcWb6jq79pJdcuidRaSkC9",
        ),
        (
            "YZv07",
            "Lofi",
            "sorrydeath",
            45,
            "QmduXD5yvSViKbYUDf8xXFcGxjp8dnuWcfsx2HvXT213qs",
        ),
    ] {
        tracks.push(Track {
            id: id.into(),
            source: "au".into(),
            title: title.into(),
            artist: artist.into(),
            duration,
            image: format!("https://v.monophonic.digital/content/{img}/480x480.jpg"),
            url: String::new(),
        })
    }
    tracks
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_keyword_searches_can_try_other_catalogs() {
        assert_eq!(
            streaming_action("test", ALL, false),
            Some(("combined-live", ""))
        );
        for (source, action) in [(0, "search"), (2, "sc-search"), (5, "bandcamp")] {
            assert_eq!(
                streaming_action("test", source, true),
                Some((action, "--fallback"))
            );
            assert_eq!(streaming_action("test", source, false), None);
        }
        for source in 0..=ALL {
            assert_eq!(
                streaming_action("https://example.com/song", source, true),
                None
            );
            assert_eq!(streaming_action("spotify:track:abc", source, true), None);
        }
        for source in [1, 3, 4] {
            assert_eq!(streaming_action("test", source, true), None);
        }
    }

    #[test]
    fn previews_require_https_and_keep_provider_metadata() {
        let apple = json!({
            "trackId": 15, "artistName": "Группа", "trackName": "Песня",
            "artworkUrl100": "https://example.org/100x100bb.jpg",
            "previewUrl": "https://example.org/file",
        });
        let track = preview_track(&apple, true).unwrap();
        assert_eq!(track.key(), "it:15");
        assert_eq!(track.image, "https://example.org/500x500bb.jpg");
        assert_eq!(track.duration, 30);
        assert!(track.url.is_empty());

        let mut deezer = json!({
            "id": 26, "artist": {"name": "Артист"}, "title": "Песня",
            "album": {"cover_big": "https://example.org/cover.jpg"},
            "preview": "https://example.org/file",
        });
        let track = preview_track(&deezer, false).unwrap();
        assert_eq!(track.key(), "dz:26");
        assert_eq!(track.artist, "Артист");
        assert_eq!(track.image, "https://example.org/cover.jpg");
        deezer["preview"] = json!("http://example.org/file");
        assert!(preview_track(&deezer, false).is_none());
        assert!(preview_track(&apple, false).is_none());
    }

    #[test]
    fn audius_requires_open_streaming() {
        let mut row = json!({"id":"one","is_streamable":true,"permalink":"/artist/song"});
        let track = audius_track(&row).unwrap();
        assert_eq!(track.key(), "au:one");
        assert_eq!(track.url, "https://audius.co/artist/song");
        row["is_stream_gated"] = json!(true);
        assert!(audius_track(&row).is_none());
        row["is_stream_gated"] = json!(false);
        row["is_streamable"] = json!(false);
        assert!(audius_track(&row).is_none());
    }
}
