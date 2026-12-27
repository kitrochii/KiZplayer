use super::*;
use serde_json::json;
use std::io::Cursor;

fn track() -> Track {
    Track {
        id: "42".into(),
        source: "sc".into(),
        ..Default::default()
    }
}

fn png() -> Vec<u8> {
    let image = image::RgbaImage::from_pixel(8, 4, image::Rgba([10, 20, 30, 255]));
    let mut buffer = Cursor::new(Vec::new());
    image
        .write_to(&mut buffer, image::ImageFormat::Png)
        .unwrap();
    buffer.into_inner()
}

fn page(data: serde_json::Value) -> Vec<u8> {
    let records = json!([null, {"hydratable":"user"}, {"hydratable":"sound", "data":data}]);
    format!("<script>window.__sc_hydration  = \n {records};</script>").into_bytes()
}

#[test]
fn only_soundcloud_cdn_hosts_can_supply_images() {
    for url in [
        "https://i1.sndcdn.com.invalid/art.jpg",
        "https://i1.sndcdn.com@other/art.jpg",
        "https://i1.sndcdn.com:443/art.jpg",
        "https://a.sndcdn.com/art.jpg",
        "https://i1.sndcdn.com/images/default_avatar.jpg",
        "https://a1.sndcdn.com/../private.png",
        "file://i1.sndcdn.com/image.jpg",
        "https://i1.sndcdn.com/art.jpg?x=y\r\nbar",
        "https://a1.sndcdn.com/img.jpg#part",
    ] {
        assert!(links::variants(url).is_empty(), "{url}");
        assert!(links::public(url).is_none());
    }
    for prefix in ["https://", "http://", "//"] {
        let url = format!("{prefix}a1.sndcdn.com/img-test-large.jpg?x=1");
        assert_eq!(
            links::variants(&url)[0],
            "https://a1.sndcdn.com/img-test-t500x500.jpg?x=1"
        );
        assert_eq!(
            links::public(&url).unwrap(),
            "https://a1.sndcdn.com/img-test-large.jpg"
        );
    }
}

#[test]
fn invalid_ids_and_permalink_hosts_do_not_trigger_requests() {
    for id in ["", "-42", "42/", "123456789012345678901", "４２"] {
        let mut t = track();
        t.image = "https://i1.sndcdn.com/art.jpg".into();
        t.id = id.to_owned();
        assert!(recover(&t, |_, _| panic!("unexpected fetch")).is_none());
    }
    for url in [
        "http://soundcloud.com/user/song",
        "https://soundcloud.com.invalid/user/song",
        "https://soundcloud.com@other/user/song",
        "https://soundcloud.com/user/sets/list",
        "https://soundcloud.com/user/..",
        "https://soundcloud.com/user",
        "https://soundcloud.com//song",
    ] {
        assert!(links::permalink(url).is_none(), "{url}");
    }
}

#[test]
fn missing_image_recovers_by_id_and_falls_back_to_large() {
    let mut t = track();
    t.image = "https://i1.sndcdn.com.invalid/image".into();
    let hd = "https://i1.sndcdn.com/artworks-test-t500x500.jpg";
    let large = "https://i1.sndcdn.com/artworks-test-large.jpg";
    let bytes = png();
    let mut calls = Vec::new();
    let art = recover(&t, |url, resource| {
        calls.push(url.to_owned());
        match resource {
            Resource::Metadata => Some(json!({"thumbnail_url":hd}).to_string().into_bytes()),
            Resource::Image if url == large => Some(bytes.clone()),
            Resource::Image => None,
            Resource::Page => panic!("unexpected page"),
        }
    })
    .unwrap();
    assert_eq!(art.url, large);
    assert_eq!(art.bytes, bytes);
    assert_eq!(art.image.dimensions(), (4, 4));
    assert_eq!(art.image.get_pixel(0, 0).0, [10, 20, 30, 255]);
    assert_eq!(calls.len(), 3);
    assert!(calls[0].starts_with("https://soundcloud.com/oembed?format=json&url="));
    assert!(calls[0].ends_with("api.soundcloud.com%2Ftracks%2F42"));
    assert_eq!(calls[1..], [hd, large]);
}

#[test]
fn page_must_belong_to_the_requested_track() {
    let mut t = track();
    t.url = "https://m.soundcloud.com/user/song/?si=hidden#part".into();
    let source = "https://i1.sndcdn.com/current-large.jpg";
    let html = page(json!({"id":42,"artwork_url":source}));
    assert!(links::page_artwork(&html, "43").is_none());
    let mut calls = Vec::new();
    let art = recover(&t, |url, resource| {
        calls.push(url.to_owned());
        match resource {
            Resource::Page => Some(html.clone()),
            Resource::Image => Some(png()),
            Resource::Metadata => panic!("unexpected metadata"),
        }
    })
    .unwrap();
    assert_eq!(
        calls,
        [
            "https://soundcloud.com/user/song",
            "https://i1.sndcdn.com/current-t500x500.jpg"
        ]
    );
    assert_eq!(art.url, calls[1]);
    let avatar = page(json!({"id":"42","artwork_url":null,"user":{"avatar_url":source}}));
    assert_eq!(links::page_artwork(&avatar, "42").as_deref(), Some(source));
    assert!(links::page_artwork(b"window.__sc_hydration = [", "42").is_none());
}

#[test]
fn rejected_page_uses_only_metadata_for_the_original_id() {
    let mut t = track();
    t.url = "https://soundcloud.com/user/song".into();
    let changed = page(json!({"id":41,"artwork_url":"https://i1.sndcdn.com/wrong.jpg"}));
    let correct = "https://i1.sndcdn.com/right.jpg";
    let art = recover(&t, |url, resource| match resource {
        Resource::Page => Some(changed.clone()),
        Resource::Metadata => Some(json!({"thumbnail_url":correct}).to_string().into_bytes()),
        Resource::Image => {
            assert_eq!(url, correct);
            Some(png())
        }
    })
    .unwrap();
    assert_eq!(art.url, correct);
}

#[test]
fn bad_image_bytes_fall_back_without_repeating_urls_across_sources() {
    let mut t = track();
    t.image = "https://i1.sndcdn.com/artwork-small.jpg".into();
    t.url = "https://soundcloud.com/u/track".into();
    let mut requested = HashSet::new();
    let art = recover(&t, |url, resource| {
        assert!(requested.insert(url.to_owned()));
        match resource {
            Resource::Image if url.ends_with("/valid.jpg") => Some(png()),
            Resource::Image => Some(b"\x89PNG\r\n\x1a\n".to_vec()),
            Resource::Page => Some(page(json!({"id":42,"artwork_url":t.image}))),
            Resource::Metadata => Some(
                json!({"thumbnail_url":"//a1.sndcdn.com/valid.jpg"})
                    .to_string()
                    .into_bytes(),
            ),
        }
    })
    .unwrap();
    assert_eq!(art.url, "https://a1.sndcdn.com/valid.jpg");
    assert_eq!(requested.len(), 6);
}
