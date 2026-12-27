mod soundcloud;
mod spotify;

pub use spotify::warm_art;

use super::{data, get, Track};
use std::{fs, io::Read, path::PathBuf, time::Duration};

const MAX_IMAGE_BYTES: u64 = 6_000_000;

fn read_limited(reader: impl Read, limit: u64) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    reader.take(limit + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() as u64 <= limit).then_some(bytes)
}

fn read_image(reader: impl Read) -> Option<Vec<u8>> {
    let bytes = read_limited(reader, MAX_IMAGE_BYTES)?;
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
    if t.source == "sc" {
        return soundcloud::public_url(t);
    }
    if t.source != "sp" {
        return None;
    }
    let path = artwork_link(t);
    if let Ok(url) = fs::read_to_string(&path) {
        if url.starts_with("https://") {
            return Some(url);
        }
    }
    let url = spotify::public_url(t)?;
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
        "sc" => soundcloud::cover(t),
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

fn cache_path(t: &Track, prefix: &str) -> PathBuf {
    data().join(format!("cover-{prefix}-{}", t.safe_id()))
}

fn cached_cover(t: &Track, prefix: &str) -> Option<image::RgbaImage> {
    let path = cache_path(t, prefix);
    if let Some(image) = fs::read(&path).ok().and_then(decode_cover) {
        return Some(image);
    }
    let bytes = artwork_bytes(&t.image)?;
    let image = decode_cover(&bytes)?;
    let _ = crate::storage::bytes(&path, &bytes);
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
