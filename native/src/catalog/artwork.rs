mod soundcloud;
mod spotify;

pub use spotify::warm_art;

use super::{adapter_request, data, get, val, Track};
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
        if soundcloud::image_url(t).is_some() {
            return Some(t.image.clone());
        }
        val(&adapter_request(&["sc-cover-url", &t.id, &t.image, &t.url]).ok()?)
    } else {
        spotify::public_url(t)?
    };
    if !url.starts_with("https://") {
        return None;
    }
    let _ = crate::storage::bytes(&path, &url);
    Some(url)
}

pub fn cover(t: &Track, custom: Option<PathBuf>) -> Option<image::RgbaImage> {
    if let Some(file) = custom.filter(|p| p.is_file()) {
        return decode_cover(fs::read(file).ok()?);
    }
    match t.source.as_str() {
        "demo" => Some(crate::demo::art()),
        "sp" => decode_cover(spotify::cover(t)?),
        "sc" => cached_cover(t, "sc"),
        source if t.image.starts_with("https://") => {
            let prefix = match source {
                "yt" | "bc" | "it" | "dz" => source,
                _ => "au",
            };
            cached_cover(t, prefix)
        }
        "file" if !t.image.is_empty() => decode_cover(fs::read(&t.image).ok()?),
        _ => None,
    }
}

fn cached_cover(t: &Track, prefix: &str) -> Option<image::RgbaImage> {
    let path = data().join(format!("cover-{prefix}-{}", t.safe_id()));
    if let Some(image) = fs::read(&path).ok().and_then(decode_cover) {
        return Some(image);
    }
    let (bytes, link) = if prefix == "sc" {
        let (bytes, url) = soundcloud::download(t)?;
        (bytes, Some(url))
    } else {
        (artwork_bytes(&t.image)?, None)
    };
    let image = decode_cover(&bytes)?;
    let _ = crate::storage::bytes(&path, &bytes);
    if let Some(url) = link {
        let _ = crate::storage::bytes(&artwork_link(t), url);
    }
    Some(image)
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
    fn oversized_artwork_is_rejected_instead_of_truncated() {
        let png = b"\x89PNG\r\n\x1a\n";
        let reader = (&png[..]).chain(std::io::repeat(0));
        assert!(read_image(reader).is_none());
        assert!(read_image(&b"not an image"[..]).is_none());
    }

    #[test]
    fn local_cover_can_be_replaced_without_touching_the_audio() {
        let dir = tempfile::tempdir().unwrap();
        let music = dir.path().join("song.flac");
        let custom = dir.path().join("custom.png");
        let write = |path, color| {
            image::RgbaImage::from_pixel(8, 4, image::Rgba(color))
                .save(path)
                .unwrap()
        };
        write(music.with_extension("png"), [12, 45, 99, 255]);
        write(custom.clone(), [78, 4, 33, 255]);
        let track = Track::local(music);
        let local = cover(&track, None).unwrap();
        assert_eq!(local.dimensions(), (4, 4));
        assert_eq!(local.get_pixel(0, 0).0, [12, 45, 99, 255]);
        let chosen = cover(&track, Some(custom)).unwrap();
        assert_eq!(chosen.get_pixel(0, 0).0, [78, 4, 33, 255]);
    }
}
