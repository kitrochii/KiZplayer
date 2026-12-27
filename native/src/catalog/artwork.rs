use super::{adapter_request, data, get, music_command, root, val, Track};
use serde_json::Value;
use std::{fs, io::Read, path::PathBuf, time::Duration};

fn artwork_bytes(url: &str) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    get(url)
        .timeout(Duration::from_secs(8))
        .call()
        .ok()?
        .into_reader()
        .take(6_000_000)
        .read_to_end(&mut bytes)
        .ok()?;
    image::guess_format(&bytes).ok()?;
    Some(bytes)
}

fn spotify_art(url: &str) -> Option<String> {
    let id = url.rsplit('/').next()?;
    // Spotify's list thumbnails and album covers share the same album suffix.
    if id.len() != 40 || !id.starts_with("ab67616d") || !id.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    Some(format!(
        "https://i.scdn.co/image/ab67616d0000b273{}",
        &id[16..]
    ))
}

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
                if data()
                    .join(format!("cover-sp-hd-{}", t.safe_id()))
                    .is_file()
                {
                    continue;
                }
                let _ = spotify_cover(&t);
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

fn artwork_link(t: &Track) -> PathBuf {
    data().join(format!("art-{}-{}.txt", t.source, t.safe_id()))
}

// Recover the public URL for older image caches without publishing local artwork.
pub fn public_artwork(t: &Track) -> Option<String> {
    if !matches!(t.source.as_str(), "sp" | "sc") {
        return None;
    }
    let path = artwork_link(t);
    if let Ok(url) = fs::read_to_string(&path) {
        if url.starts_with("https://") {
            return Some(url);
        }
    }
    let url = if t.source == "sc" {
        if t.image.starts_with("https://i1.sndcdn.com/artworks-") {
            return Some(t.image.clone());
        }
        val(&adapter_request(&["sc-cover-url", &t.id, &t.image, &t.url]).ok()?)
    } else {
        let url = spotify_url(t);
        spotify_art(&url)
            .or_else(|| (!url.is_empty()).then_some(url))
            .or_else(|| album_art(t))?
    };
    if !url.starts_with("https://") {
        return None;
    }
    let _ = fs::write(path, &url);
    Some(url)
}

fn spotify_cover(t: &Track) -> Option<Vec<u8>> {
    let path = data().join(format!("cover-sp-hd-{}", t.safe_id()));
    if let Some(bytes) = fs::read(&path)
        .ok()
        .filter(|b| image::guess_format(b).is_ok())
    {
        return Some(bytes);
    }
    let url = spotify_url(t);
    let load = |u: String| {
        let bytes = artwork_bytes(&u)?;
        let _ = fs::write(artwork_link(t), u);
        Some(bytes)
    };
    let hd = spotify_art(&url)
        .or_else(|| url.starts_with("https://").then(|| url.clone()))
        .and_then(load)
        .or_else(|| album_art(t).and_then(load));
    if let Some(bytes) = hd {
        let tmp = path.with_extension(format!("{:?}.tmp", std::thread::current().id()));
        if fs::write(&tmp, &bytes).is_ok() {
            let _ = fs::rename(&tmp, path);
        }
        let _ = fs::remove_file(tmp);
        return Some(bytes);
    }
    // Never let a cached thumbnail prevent a later high-resolution retry.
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

pub fn cover(t: &Track, custom: Option<PathBuf>) -> Option<image::RgbaImage> {
    let bytes = if let Some(file) = custom.filter(|p| p.is_file()) {
        fs::read(file).ok()?
    } else if t.source == "demo" {
        return Some(crate::demo::art());
    } else if t.source == "sp" {
        spotify_cover(t)?
    } else if t.source == "sc" {
        let path = data().join(format!("cover-sc-{}", t.safe_id()));
        if let Some(img) = fs::read(&path).ok().and_then(decode_cover) {
            return Some(img);
        }
        // Use the same proxy, native trust store and runtime as catalog search.
        let out = music_command()
            .args(["-B", "-X", "utf8"])
            .arg(root().join("native/youtube.py"))
            .args(["sc-cover", &t.id, &t.image, &t.url])
            .output()
            .ok()?;
        if !out.status.success() {
            return None;
        }
        let img = decode_cover(&out.stdout)?;
        if let Some(url) = String::from_utf8_lossy(&out.stderr)
            .lines()
            .find_map(|line| line.strip_prefix("artwork:https://"))
        {
            let _ = fs::write(artwork_link(t), format!("https://{url}"));
        }
        let tmp = path.with_extension(format!(
            "{}-{:?}.tmp",
            std::process::id(),
            std::thread::current().id()
        ));
        if fs::write(&tmp, out.stdout).is_ok() {
            let _ = fs::rename(&tmp, path);
        }
        let _ = fs::remove_file(tmp);
        return Some(img);
    } else if t.image.starts_with("https://") {
        let path = data().join(format!(
            "cover-{}-{}",
            match t.source.as_str() {
                "yt" => "yt",
                "bc" => "bc",
                "it" => "it",
                "dz" => "dz",
                _ => "au",
            },
            t.safe_id()
        ));
        if let Ok(bytes) = fs::read(&path) {
            bytes
        } else {
            let bytes = artwork_bytes(&t.image)?;
            let _ = fs::write(path, &bytes);
            bytes
        }
    } else if t.source == "file" && !t.image.is_empty() {
        fs::read(&t.image).ok()?
    } else {
        return None;
    };
    decode_cover(bytes)
}

fn decode_cover(bytes: impl AsRef<[u8]>) -> Option<image::RgbaImage> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(80_000_000);
    reader.limits(limits);
    let image = reader.decode().ok()?;
    let side = image.width().min(image.height()).min(640);
    Some(
        image
            .resize_to_fill(side, side, image::imageops::FilterType::Lanczos3)
            .into_rgba8(),
    )
}
