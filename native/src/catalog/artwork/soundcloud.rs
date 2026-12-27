use super::{read_image, MAX_IMAGE_BYTES};
use crate::catalog::{music_command, root, Track, DIRECT, PROXY};
use std::{
    sync::{atomic::Ordering, LazyLock},
    time::Duration,
};

pub(super) fn download(t: &Track) -> Option<(Vec<u8>, String)> {
    direct_artwork(t).or_else(|| recovered_artwork(t))
}

pub(super) fn image_url(t: &Track) -> Option<String> {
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
    static CLIENT: LazyLock<ureq::Agent> = LazyLock::new(|| {
        ureq::AgentBuilder::new()
            .try_proxy_from_env(false)
            .redirects(0)
            .timeout_connect(Duration::from_secs(3))
            .timeout(Duration::from_secs(6))
            .build()
    });
    let url = image_url(t)?;
    if !DIRECT.load(Ordering::Relaxed) && (PROXY.load(Ordering::Relaxed) != 0 || system_proxy()) {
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
            image_url(&t).as_deref(),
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
            assert!(image_url(&t).is_none());
        }
        t.image = "https://a1.sndcdn.com/art.jpg".into();
        assert_eq!(image_url(&t).as_ref(), Some(&t.image));
        t.id = "42/".into();
        assert!(image_url(&t).is_none());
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
}
