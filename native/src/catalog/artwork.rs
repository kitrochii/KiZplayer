use super::{adapter_request, data, get, music_command, root, val, Track};
use serde_json::Value;
use std::{fs, io::Read, path::PathBuf, time::Duration};

const MAX_IMAGE_BYTES: u64 = 6_000_000;

fn read_image(reader: impl Read) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    reader
        .take(MAX_IMAGE_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > MAX_IMAGE_BYTES {
        return None;
    }
    image::guess_format(&bytes).ok()?;
    Some(bytes)
}

fn artwork_bytes(url: &str) -> Option<Vec<u8>> {
    read_image(
        get(url)
            .timeout(Duration::from_secs(8))
            .call()
            .ok()?
            .into_reader(),
    )
}

fn soundcloud_image(t: &Track) -> Option<String> {
    if !(1..=20).contains(&t.id.len()) || !t.id.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let (host, path) = t.image.strip_prefix("https://")?.split_once('/')?;
    let sub = host.strip_suffix(".sndcdn.com")?.strip_prefix(['i', 'a'])?;
    if sub.is_empty()
        || !sub.bytes().all(|b| b.is_ascii_digit())
        || path.contains("images/default_avatar")
        || path.is_empty()
        || !path
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.%/".contains(&b))
    {
        return None;
    }
    let (stem, ext) = path.rsplit_once('.')?;
    let stem = match stem.rsplit_once('-') {
        Some((base, "large" | "small" | "badge" | "crop" | "t300x300")) => {
            format!("{base}-t500x500")
        }
        _ => stem.to_owned(),
    };
    Some(format!("https://{host}/{stem}.{ext}"))
}

fn system_proxy() -> bool {
    if std::env::vars_os().any(|(key, value)| {
        !value.is_empty()
            && ["HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY"]
                .iter()
                .any(|name| key.eq_ignore_ascii_case(name))
    }) {
        return true;
    }
    #[cfg(windows)]
    {
        let Ok(settings) = windows_registry::CURRENT_USER
            .open(r"Software\Microsoft\Windows\CurrentVersion\Internet Settings")
        else {
            return true;
        };
        settings.get_u32("ProxyEnable").unwrap_or(0) != 0
            || settings
                .get_string("AutoConfigURL")
                .is_ok_and(|v| !v.is_empty())
    }
    #[cfg(not(windows))]
    false
}

fn direct_artwork(t: &Track) -> Option<(Vec<u8>, String)> {
    use std::sync::{atomic::Ordering, LazyLock};
    static CLIENT: LazyLock<ureq::Agent> = LazyLock::new(|| {
        ureq::AgentBuilder::new()
            .try_proxy_from_env(false)
            .redirects(0)
            .timeout_connect(Duration::from_secs(3))
            .timeout(Duration::from_secs(6))
            .build()
    });
    let url = soundcloud_image(t)?;
    if !super::DIRECT.load(Ordering::Relaxed)
        && (super::PROXY.load(Ordering::Relaxed) != 0 || system_proxy())
    {
        return None;
    }
    let response = CLIENT.get(&url).call().ok()?;
    if response.status() != 200 || !response.content_type().starts_with("image/") {
        return None;
    }
    Some((read_image(response.into_reader())?, url))
}

fn recovered_artwork(t: &Track) -> Option<(Vec<u8>, String)> {
    let out = music_command()
        .args(["-B", "-X", "utf8"])
        .arg(root().join("native/youtube.py"))
        .args(["sc-cover", &t.id, &t.image, &t.url])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    parse_recovery(out.stdout)
}

fn parse_recovery(mut packet: Vec<u8>) -> Option<(Vec<u8>, String)> {
    #[derive(serde::Deserialize)]
    struct Header {
        url: String,
        size: usize,
    }
    let split = packet.iter().position(|&b| b == b'\n')?;
    let header: Header = serde_json::from_slice(&packet[..split]).ok()?;
    if !header.url.starts_with("https://")
        || header.size == 0
        || header.size as u64 > MAX_IMAGE_BYTES
        || packet.len() - split - 1 != header.size
    {
        return None;
    }
    packet.drain(..=split);
    Some((packet, header.url))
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
        if soundcloud_image(t).is_some() {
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
    let _ = crate::storage::bytes(&path, &url);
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
        let (bytes, url) = direct_artwork(t).or_else(|| recovered_artwork(t))?;
        let img = decode_cover(&bytes)?;
        let _ = crate::storage::bytes(&path, &bytes);
        let _ = crate::storage::bytes(&artwork_link(t), url);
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
        if let Some(img) = fs::read(&path).ok().and_then(decode_cover) {
            return Some(img);
        }
        let bytes = artwork_bytes(&t.image)?;
        let img = decode_cover(&bytes)?;
        let _ = crate::storage::bytes(&path, &bytes);
        return Some(img);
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_known_soundcloud_cdn_hosts_get_the_fast_path() {
        let mut t = Track {
            id: "42".into(),
            image: "https://i1.sndcdn.com/artworks-name-large.jpg".into(),
            ..Default::default()
        };
        assert_eq!(
            soundcloud_image(&t).as_deref(),
            Some("https://i1.sndcdn.com/artworks-name-t500x500.jpg")
        );
        for url in [
            "https://i1.sndcdn.com.bad/art.jpg",
            "https://i1.sndcdn.com@other/art.jpg",
            "https://a.sndcdn.com/art.jpg",
            "https://i1.sndcdn.com/images/default_avatar.jpg",
            "http://i1.sndcdn.com/art.jpg",
            "https://i1.sndcdn.com/art.jpg?token=1",
        ] {
            t.image = url.into();
            assert!(soundcloud_image(&t).is_none());
        }
        t.image = "https://a1.sndcdn.com/art.jpg".into();
        assert_eq!(soundcloud_image(&t).as_ref(), Some(&t.image));
        t.id = "42/".into();
        assert!(soundcloud_image(&t).is_none());
    }

    #[test]
    fn recovered_image_keeps_binary_newlines_and_checks_length() {
        let header = br#"{"url":"https://i1.sndcdn.com/art.jpg","size":3}"#;
        let mut packet = header.to_vec();
        packet.extend_from_slice(b"\n\xff\n\0");
        let (bytes, url) = parse_recovery(packet.clone()).unwrap();
        assert_eq!(url, "https://i1.sndcdn.com/art.jpg");
        assert_eq!(bytes, b"\xff\n\0");
        packet.pop();
        assert!(parse_recovery(packet).is_none());
        assert!(parse_recovery(b"{}\n".to_vec()).is_none());
    }

    #[test]
    fn oversized_artwork_is_rejected_instead_of_truncated() {
        let png = b"\x89PNG\r\n\x1a\n";
        let reader = (&png[..]).chain(std::io::repeat(0));
        assert!(read_image(reader).is_none());
        assert!(read_image(&b"not an image"[..]).is_none());
    }
}
