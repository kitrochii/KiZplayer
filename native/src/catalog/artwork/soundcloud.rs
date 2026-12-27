mod http;
mod links;

use super::{artwork_link, cache_path, decode_cover};
use crate::catalog::Track;
use http::Resource;
use std::{collections::HashSet, fs};

struct Artwork {
    bytes: Vec<u8>,
    image: image::RgbaImage,
    url: String,
}

fn try_image(
    source: &str,
    seen: &mut HashSet<String>,
    fetch: &mut impl FnMut(&str, Resource) -> Option<Vec<u8>>,
) -> Option<Artwork> {
    for url in links::variants(source) {
        if !seen.insert(url.clone()) {
            continue;
        }
        let Some(bytes) = fetch(&url, Resource::Image) else {
            continue;
        };
        if let Some(image) = decode_cover(&bytes) {
            return Some(Artwork { bytes, image, url });
        }
    }
    None
}

fn recover(t: &Track, mut fetch: impl FnMut(&str, Resource) -> Option<Vec<u8>>) -> Option<Artwork> {
    if !links::valid_id(&t.id) {
        return None;
    }
    let mut seen = HashSet::new();
    if let Some(art) = try_image(&t.image, &mut seen, &mut fetch) {
        return Some(art);
    }
    let from_page = links::permalink(&t.url)
        .and_then(|url| fetch(&url, Resource::Page))
        .and_then(|bytes| links::page_artwork(&bytes, &t.id));
    if let Some(url) = from_page {
        if let Some(art) = try_image(&url, &mut seen, &mut fetch) {
            return Some(art);
        }
    }
    let endpoint = format!(
        "https://soundcloud.com/oembed?format=json&url=https%3A%2F%2Fapi.soundcloud.com%2Ftracks%2F{}",
        t.id
    );
    let info: serde_json::Value =
        serde_json::from_slice(&fetch(&endpoint, Resource::Metadata)?).ok()?;
    try_image(info["thumbnail_url"].as_str()?, &mut seen, &mut fetch)
}

fn download(t: &Track) -> Option<Artwork> {
    let art = recover(t, http::fetch)?;
    let _ = crate::storage::bytes(&cache_path(t, "sc"), &art.bytes);
    if let Some(url) = links::public(&art.url) {
        let _ = crate::storage::bytes(&artwork_link(t), url);
    }
    Some(art)
}

pub(super) fn cover(t: &Track) -> Option<image::RgbaImage> {
    if !links::valid_id(&t.id) {
        return None;
    }
    fs::read(cache_path(t, "sc"))
        .ok()
        .and_then(decode_cover)
        .or_else(|| download(t).map(|art| art.image))
}

pub(super) fn public_url(t: &Track) -> Option<String> {
    if !links::valid_id(&t.id) {
        return None;
    }
    fs::read_to_string(artwork_link(t))
        .ok()
        .and_then(|url| links::public(&url))
        .or_else(|| links::public(&t.image))
        .or_else(|| links::public(&download(t)?.url))
}

#[cfg(test)]
mod tests;
