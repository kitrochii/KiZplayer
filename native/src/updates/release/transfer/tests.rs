use super::*;
use crate::updates::release::verify;
use std::fs;

fn archive(bytes: &[u8]) -> Asset {
    Asset {
        tag: "v1.5.10".into(),
        url: "https://github.com/kitrochii/KiZplayer/releases/download/v1.5.10/KiZPlayer-NEO-1.5.10-linux-x86_64.AppImage".into(),
        digest: hex::encode(ring::digest::digest(&SHA256, bytes).as_ref()),
        size: bytes.len() as u64,
    }
}

fn redirect(location: &str) -> ureq::Response {
    format!("HTTP/1.1 302 Found\r\nLocation: {location}\r\n\r\n")
        .parse()
        .unwrap()
}

#[test]
fn download_accepts_approved_redirects_and_verifies_before_publishing() {
    let item = archive(b"payload");
    let cdn = "https://release-assets.githubusercontent.com/download?name=KiZplayer";
    let mut requests = Vec::new();
    let reply = fetch(&item, |url| {
        requests.push(url.to_owned());
        Ok(match requests.len() {
            1 => redirect("/relative"),
            2 => redirect(cdn),
            _ => ureq::Response::new(200, "OK", "payload").unwrap(),
        })
    })
    .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("release.zip");
    save(&item, &file, reply).unwrap();
    assert_eq!(
        requests,
        [item.url.as_str(), "https://github.com/relative", cdn]
    );
    assert_eq!(fs::read(&file).unwrap(), b"payload");
    assert_eq!(verify(&file, &item.digest), Ok(()));
    assert_eq!(verify(&file, &"0".repeat(64)), Err("checksum"));
    assert_eq!(verify(dir.path(), &item.digest), Err("size"));
}

#[test]
fn blocks_untrusted_redirects_before_requesting_the_next_url() {
    let item = archive(b"x");
    for destination in [
        "http://github.com/file",
        "https://other.example/file",
        "https://github.com.example/file",
        "https://user:pass@github.com/file",
        "//example.org/file",
        "https://github.com:8443/file",
        "https://release-assets.githubusercontent.com.example/file",
    ] {
        let mut calls = 0;
        let result = fetch(&item, |_| {
            calls += 1;
            Ok(redirect(destination))
        });
        assert_eq!(result.err(), Some("transport"), "{destination}");
        assert_eq!(calls, 1);
    }
    let mut calls = 0;
    let endless = fetch(&item, |_| {
        calls += 1;
        Ok(redirect("/loop"))
    });
    assert_eq!(endless.err(), Some("redirect"));
    assert_eq!(calls, REDIRECTS + 1);
    let no_location = fetch(
        &item,
        |_| Ok(ureq::Response::new(302, "Found", "").unwrap()),
    );
    assert_eq!(no_location.err(), Some("redirect"));
}

#[test]
fn failed_downloads_leave_no_partial_file_and_never_overwrite_an_existing_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("release.zip");
    let item = archive(b"payload");
    for (bytes, error) in [
        ("pay", "truncated"),
        ("payload!", "size"),
        ("changed", "checksum"),
    ] {
        assert_eq!(save(&item, &path, bytes.as_bytes()), Err(error));
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }
    fs::write(&path, "original").unwrap();
    assert_eq!(save(&item, &path, "payload".as_bytes()), Err("write"));
    assert_eq!(fs::read_to_string(&path).unwrap(), "original");
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[test]
fn checks_all_chunks_and_detects_a_changed_file_before_install() {
    let bytes = vec![42; 150_001];
    let item = archive(&bytes);
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("release.zip");
    save(&item, &file, bytes.as_slice()).unwrap();
    assert_eq!(verify(&file, &item.digest), Ok(()));
    fs::write(&file, "changed").unwrap();
    assert_eq!(verify(&file, &item.digest), Err("checksum"));
    fs::write(&file, []).unwrap();
    assert_eq!(verify(&file, &item.digest), Err("size"));
}
