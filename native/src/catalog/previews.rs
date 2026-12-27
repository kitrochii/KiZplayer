use super::{get, http, val, Res, Track};
use crate::lang::msg;
use serde_json::Value;

pub(super) fn apple_songs(term: &str) -> ureq::Request {
    get("https://itunes.apple.com/search")
        .query("entity", "song")
        .query("term", term)
}

pub(super) fn search(q: &str, apple: bool) -> Res<Vec<Track>> {
    let request = if apple {
        apple_songs(q)
    } else {
        get("https://api.deezer.com/search").query("q", q)
    };
    let data = http::json(
        request.query("limit", "100"),
        msg::CATALOG_UNAVAILABLE,
        msg::CATALOG_ERROR,
    )?;
    let rows = data[if apple { "results" } else { "data" }]
        .as_array()
        .ok_or(msg::CATALOG_UNAVAILABLE)?;
    Ok(rows
        .iter()
        .filter_map(|row| preview_track(row, apple))
        .collect())
}

fn link(row: &Value, apple: bool) -> Option<&str> {
    row[if apple { "previewUrl" } else { "preview" }]
        .as_str()
        .filter(|url| url.starts_with("https://"))
}

pub(super) fn url(id: &str, apple: bool) -> Res<String> {
    let url = if apple {
        format!("https://itunes.apple.com/lookup?id={id}")
    } else {
        format!("https://api.deezer.com/track/{id}")
    };
    let info = http::json(
        get(&url),
        msg::PREVIEW_UNAVAILABLE,
        msg::PREVIEW_UNAVAILABLE,
    )?;
    let row = if apple { &info["results"][0] } else { &info };
    link(row, apple)
        .map(str::to_owned)
        .ok_or_else(|| msg::PREVIEW_REGION_ERROR.into())
}

fn preview_track(row: &Value, apple: bool) -> Option<Track> {
    link(row, apple)?;
    let id = row[if apple { "trackId" } else { "id" }].as_u64()?;
    let (artist, title, image) = if apple {
        (
            val(&row["artistName"]),
            val(&row["trackName"]),
            val(&row["artworkUrl100"]).replace("100x100bb", "500x500bb"),
        )
    } else {
        (
            val(&row["artist"]["name"]),
            val(&row["title"]),
            val(&row["album"]["cover_big"]),
        )
    };
    Some(Track {
        id: id.to_string(),
        artist,
        title,
        image,
        source: if apple { "it" } else { "dz" }.into(),
        duration: 30,
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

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
}
