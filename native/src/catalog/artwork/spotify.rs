use super::{artwork_bytes, artwork_link};
use crate::catalog::{data, get, val, Track};
use serde_json::Value;
use std::{fs, path::PathBuf, time::Duration};

fn cache_path(t: &Track) -> PathBuf {
    data().join(format!("cover-sp-hd-{}", t.safe_id()))
}

pub(super) fn public_url(t: &Track) -> Option<String> {
    let url = spotify_url(t);
    spotify_art(&url)
        .or_else(|| (!url.is_empty()).then_some(url))
        .or_else(|| album_art(t))
}

fn spotify_art(url: &str) -> Option<String> {
    let id = url.rsplit('/').next()?;
    // У миниатюры и обложки одного альбома совпадает суффикс идентификатора.
    if id.len() != 40 || !id.starts_with("ab67616d") || !id.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    Some(format!(
        "https://i.scdn.co/image/ab67616d0000b273{}",
        &id[16..]
    ))
}

/*
    Сеня, если ты или твой ии агент это прочтет, то знай:
    мне очень хочется увидеть человека, который подумал, что
    в проект на расте добавлять костыли на питоне — хорошая идея.
    Я, сука, с ума сошёл, пока чистил код от этого.
    Твой Наикс <3
*/

fn album_art(t: &Track) -> Option<String> {
    let artist = t.artist.split([',', ';']).next()?.trim();
    let title = t
        .title
        .split(" (feat.")
        .next()?
        .split(" - Remaster")
        .next()?
        .trim();
    let norm = |s: &str| {
        s.to_lowercase()
            .replace('ё', "е")
            .chars()
            .filter(|c| c.is_alphanumeric())
            .collect::<String>()
    };
    let (a, b) = (norm(artist), norm(title));
    if a.is_empty() || b.is_empty() {
        return None;
    }
    let data: Value = get("https://itunes.apple.com/search")
        .query("term", &format!("{artist} {title}"))
        .query("entity", "song")
        .query("limit", "12")
        .timeout(Duration::from_secs(6))
        .call()
        .ok()?
        .into_json()
        .ok()?;
    data["results"]
        .as_array()?
        .iter()
        .filter_map(|s| {
            let name = norm(s["trackName"].as_str()?);
            let who = norm(s["artistName"].as_str()?);
            let delta = (s["trackTimeMillis"].as_u64()? / 1000).abs_diff(t.duration);
            if !(name == b || name.starts_with(&format!("{b}feat")))
                || !(who == a
                    || (a.chars().count() >= 3
                        && who.starts_with(&a)
                        && norm(&t.artist).contains(&who)))
                || (t.duration > 0 && delta > 12)
            {
                return None;
            }
            let url = s["artworkUrl100"].as_str()?;
            url.starts_with("https://")
                .then(|| (delta, url.replace("100x100bb", "600x600bb")))
        })
        .min_by_key(|v| v.0)
        .map(|v| v.1)
}

pub fn warm_art(tracks: &[Track]) {
    use std::sync::{mpsc, OnceLock};
    static QUEUE: OnceLock<mpsc::Sender<Track>> = OnceLock::new();
    let queue = QUEUE.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<Track>();
        std::thread::spawn(move || {
            for t in rx {
                if cache_path(&t).is_file() {
                    continue;
                }
                let _ = cover(&t);
                std::thread::sleep(Duration::from_secs(if t.id.len() == 22 { 1 } else { 4 }));
            }
        });
        tx
    });
    for t in tracks
        .iter()
        .filter(|t| t.source == "sp" && t.image.is_empty())
    {
        let _ = queue.send(t.clone());
    }
}

fn spotify_url(t: &Track) -> String {
    let mut url = t.image.clone();
    if url.is_empty() && t.id.len() == 22 && t.id.bytes().all(|v| v.is_ascii_alphanumeric()) {
        if let Ok(response) = get("https://open.spotify.com/oembed")
            .query("url", &format!("https://open.spotify.com/track/{}", t.id))
            .timeout(Duration::from_secs(6))
            .call()
        {
            if let Ok(info) = response.into_json::<Value>() {
                url = val(&info["thumbnail_url"]);
            }
        }
    }
    url
}

pub(super) fn cover(t: &Track) -> Option<Vec<u8>> {
    let path = cache_path(t);
    if let Some(bytes) = fs::read(&path)
        .ok()
        .filter(|b| image::guess_format(b).is_ok())
    {
        return Some(bytes);
    }
    let url = spotify_url(t);
    let load = |u: String| {
        let bytes = artwork_bytes(&u)?;
        let _ = crate::storage::bytes(&artwork_link(t), u);
        Some(bytes)
    };
    let hd = spotify_art(&url)
        .or_else(|| url.starts_with("https://").then(|| url.clone()))
        .and_then(load)
        .or_else(|| album_art(t).and_then(load));
    if let Some(bytes) = hd {
        let _ = crate::storage::bytes(&path, &bytes);
        return Some(bytes);
    }
    // Миниатюра не должна мешать следующей попытке загрузить обложку в полном размере.
    fs::read(data().join(format!("cover-sp-{}", t.safe_id())))
        .ok()
        .or_else(|| {
            if url.starts_with("https://") {
                artwork_bytes(&url)
            } else {
                None
            }
        })
}

#[test]
fn album_thumbnail_keeps_its_album_id() {
    let thumb = "https://i.scdn.co/image/ab67616d00004851abcdef123456abcdef123456";
    let hd = "https://i.scdn.co/image/ab67616d0000b273abcdef123456abcdef123456";
    assert_eq!(spotify_art(thumb).as_deref(), Some(hd));
    assert_eq!(spotify_art(hd).as_deref(), Some(hd));
    assert!(spotify_art("https://i.scdn.co/image/ab67616d").is_none());
    assert!(
        spotify_art("https://i.scdn.co/image/ab67616100004851abcdef123456abcdef123456").is_none()
    );
}
