use super::*;
use serde_json::json;

fn fixture(windows: bool) -> Value {
    let name = if windows {
        "KiZPlayer-NEO-1.5.10-windows-x64.zip"
    } else {
        "KiZPlayer-NEO-1.5.10-linux-x86_64.AppImage"
    };
    json!({
        "tag_name":"v1.5.10", "draft":false, "prerelease":false,
        "assets":[{
            "name":name, "size":20, "digest":format!("sha256:{}", "a".repeat(64)),
            "browser_download_url":format!("{DOWNLOADS}/v1.5.10/{name}"),
        }]
    })
}

#[test]
fn accepts_three_numbers_with_an_optional_lowercase_suffix() {
    for (incoming, installed, expected) in [
        ("v1.5.10", "1.5.9a", true),
        ("1.5.10a", "1.5.10", true),
        ("1.5.10b", "v1.5.10a", true),
        ("1.5.10", "1.5.10a", false),
        ("1.5.10", "v1.5.10", false),
        ("1.5.010", "1.5.10", false),
        ("1.6.0", "1.5.99z", true),
        ("2.0.0", "1.99.99z", true),
    ] {
        assert_eq!(newer(incoming, installed), Ok(expected));
    }
    for tag in [
        "",
        "v",
        "1.2",
        "1.2.",
        "1.2.3-b",
        "1.2.3A",
        "1.2.3/",
        "1.2.3aa",
        "v1.2.3\n",
        "v+1.2.3",
        "1.2.3а",
        "1.2.3.4",
        "9007199254740992.0.0",
    ] {
        assert_eq!(newer(tag, "1.0.0"), Err("version"), "{tag}");
        assert_eq!(newer("1.0.0", tag), Err("version"), "{tag}");
    }
}

#[test]
fn picks_only_the_official_stable_release_for_the_current_platform() {
    let mut meta = fixture(true);
    meta["assets"]
        .as_array_mut()
        .unwrap()
        .push(fixture(false)["assets"][0].take());
    for (windows, ext) in [(true, "-windows-x64.zip"), (false, ".AppImage")] {
        let item = asset(&meta, "1.5.9a", windows).unwrap().unwrap();
        assert_eq!(item.tag, "v1.5.10");
        assert_eq!(item.digest, "a".repeat(64));
        assert_eq!(item.size, 20);
        assert!(item.url.ends_with(ext));
        assert_eq!(asset(&meta, "1.5.10", windows), Ok(None));
        assert_eq!(asset(&meta, "1.5.10b", windows), Ok(None));
    }
    for key in ["draft", "prerelease"] {
        for value in [Value::Bool(true), Value::Null] {
            let mut unstable = meta.clone();
            unstable[key] = value;
            assert_eq!(asset(&unstable, "1.0.0", true), Ok(None));
        }
    }
}

#[test]
fn checks_exact_asset_url_size_and_digest_format() {
    assert_eq!(asset(&fixture(true), "1.0.0", false), Err("asset"));
    for (name, value, error) in [
        (
            "browser_download_url",
            json!("https://example.test/"),
            "asset",
        ),
        ("name", json!("other.zip"), "asset"),
        ("size", json!(0), "asset"),
        ("size", json!(-1), "asset"),
        ("size", json!(1.5), "asset"),
        ("size", json!(FILE_LIMIT + 1), "asset"),
        ("digest", Value::Null, "digest"),
        ("digest", json!("sha256:abcd"), "digest"),
        (
            "digest",
            json!(format!("sha256:{}", "A".repeat(64))),
            "digest",
        ),
        (
            "digest",
            json!(format!("other:{}", "a".repeat(64))),
            "digest",
        ),
    ] {
        let mut meta = fixture(true);
        meta["assets"][0][name] = value;
        assert_eq!(asset(&meta, "1.0.0", true), Err(error), "{name}");
    }
    let mut meta = fixture(false);
    meta["assets"][0]["size"] = json!(FILE_LIMIT);
    assert_eq!(
        asset(&meta, "1.0.0", false).unwrap().unwrap().size,
        FILE_LIMIT
    );
}

#[test]
fn release_metadata_rejects_redirects_partial_json_and_oversized_responses() {
    let reply = |status, body: &str| ureq::Response::new(status, "status", body).unwrap();
    let meta = fixture(true);
    assert_eq!(metadata(reply(200, &meta.to_string())), Ok(meta));
    assert_eq!(metadata(reply(200, "{")), Err("metadata"));
    for status in [206, 302, 307, 400, 500] {
        assert_eq!(metadata(reply(status, "{}")), Err("http"));
    }
    let declared = format!(
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{{}}",
        METADATA_LIMIT + 1
    );
    assert_eq!(metadata(declared.parse().unwrap()), Err("size"));
    let oversized = " ".repeat(METADATA_LIMIT as usize + 1);
    assert_eq!(metadata(reply(200, &oversized)), Err("size"));
}
