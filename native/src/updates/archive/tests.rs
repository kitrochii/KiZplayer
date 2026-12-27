use super::*;
use std::io::{Cursor, Write};
use zip::{write::SimpleFileOptions, CompressionMethod, ZipWriter};

fn zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    for &(path, bytes) in entries {
        if path.ends_with('/') {
            zip.add_directory(path, options).unwrap();
        } else {
            zip.start_file(path, options).unwrap();
            zip.write_all(bytes).unwrap();
        }
    }
    zip.finish().unwrap().into_inner()
}

pub(in crate::updates) fn fixture(version: &str) -> Vec<u8> {
    zip(&[
        ("KiZplayer/", b""),
        ("KiZplayer/KiZplayer.exe", b"new"),
        ("KiZplayer/portable.txt", version.as_bytes()),
        ("KiZplayer/native/media.mjs", b"new"),
        ("KiZplayer/native/services.mjs", b"new"),
        ("KiZplayer/native/package.json", b"new"),
        ("KiZplayer/native/telegram-api.json", b"default"),
        ("KiZplayer/tools/node.exe", b"new"),
        ("KiZplayer/tools/ffmpeg.exe", b"new"),
    ])
}

fn reject(archive: &[u8]) -> &'static str {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("work");
    fs::create_dir(&dir).unwrap();
    let file = dir.join("release.zip");
    fs::write(&file, archive).unwrap();
    let error = extract(&file, &dir).unwrap_err();
    assert_eq!(fs::read_dir(root.path()).unwrap().count(), 1);
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
    assert!(file.is_file());
    error
}

#[test]
fn extracts_a_complete_release_and_never_merges_with_an_existing_directory() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("release.zip");
    fs::write(&file, fixture("1.7.4")).unwrap();
    let staged = extract(&file, dir.path()).unwrap();
    assert_eq!(staged, dir.path().join("KiZplayer"));
    for name in REQUIRED {
        assert!(staged.join(name).is_file());
    }
    assert_eq!(fs::read(staged.join("portable.txt")).unwrap(), b"1.7.4");
    assert_eq!(extract(&file, dir.path()), Err("archive path"));
    assert_eq!(fs::read(staged.join("KiZplayer.exe")).unwrap(), b"new");
    assert_eq!(reject(&fixture("")), "incomplete");
    assert_eq!(
        reject(&zip(&[("KiZplayer/tools/node.exe", b"new")])),
        "incomplete"
    );
}

#[test]
fn rejects_windows_aliases_forbidden_components_and_paths_outside_the_package() {
    for name in [
        "../outside",
        "KiZplayer/../outside",
        "/KiZplayer/native/file",
        "KiZplayer/native/no\\file",
        "KiZplayer/native/D:stream",
        "KiZplayer/native/file.",
        "KiZplayer/native/./here",
        "KiZplayer/native/../../outside",
        "KiZplayer/tools/CON.txt",
        "KiZplayer/native/NUL",
        "KiZplayer/native//file",
        "KiZplayer/my-music",
        "KiZplayer/native/PRN .txt",
        "KiZplayer/tools/aux",
        "KiZplayer/tools/COM².ini",
        "KiZplayer/native/lpt1",
        "KiZplayer/tools/conin$",
        "KiZplayer/tools/item ",
        "KiZplayer/portable.txt/",
        "KiZplayer/tools",
        "KiZplayer/native/\x01",
    ] {
        let error = reject(&zip(&[(name, b"test")]));
        assert!(
            matches!(error, "archive path" | "archive root"),
            "{name} {error}"
        );
    }
}

#[test]
fn rejects_duplicate_names_after_case_and_unicode_normalization() {
    for second in ["KiZplayer/tools/CAFÉ", "KiZplayer/tools/cafe\u{301}"] {
        let bytes = zip(&[("KiZplayer/tools/café", b"x"), (second, b"y")]);
        assert_eq!(reject(&bytes), "archive duplicate");
    }
    let mut files = zip(&[
        ("KiZplayer/tools/check1", b"x"),
        ("KiZplayer/tools/check2", b"y"),
    ]);
    let key = b"check2";
    while let Some(i) = files.windows(key.len()).position(|w| w == key) {
        files[i + key.len() - 1] = b'1';
    }
    assert_eq!(reject(&files), "archive duplicate");
}

fn field(bytes: &mut [u8], offset: usize, value: u32) {
    let index = bytes.windows(4).position(|w| w == b"PK\x01\x02").unwrap() + offset;
    bytes[index..index + 4].copy_from_slice(&value.to_le_bytes());
}

#[test]
fn rejects_links_directories_with_payload_oversized_entries_and_bad_checksums() {
    let mut symlink = ZipWriter::new(Cursor::new(Vec::new()));
    symlink
        .add_symlink(
            "KiZplayer/native/link",
            "../../file",
            SimpleFileOptions::default(),
        )
        .unwrap();
    assert_eq!(
        reject(&symlink.finish().unwrap().into_inner()),
        "archive link"
    );
    let mut directory = zip(&[("KiZplayer/tools/", b"")]);
    field(&mut directory, 24, 1);
    assert_eq!(reject(&directory), "archive directory");
    for (offset, value, error) in [
        (38, 0x11ff_0000, "archive link"),
        (38, 0x81ff_0400, "archive link"),
        (24, 1 << 31, "archive size"),
        (24, 3, "archive size"),
        (24, 12, "archive size"),
        (16, 1, "archive checksum"),
    ] {
        let mut bytes = zip(&[("KiZplayer/native/file", b"data")]);
        field(&mut bytes, offset, value);
        assert_eq!(reject(&bytes), error, "{offset} {value}");
    }
}

#[test]
fn checks_declared_entry_counts_before_allocating_the_directory() {
    let mut bytes = fixture("1.7.4");
    let offset = bytes.len() - 22;
    let mut end = bytes.split_off(offset);
    end[8..12].fill(0xff);
    let mut zip64 = [0; 56];
    zip64[..4].copy_from_slice(b"PK\x06\x06");
    zip64[4..12].copy_from_slice(&44u64.to_le_bytes());
    zip64[32..40].copy_from_slice(&(MAX_ENTRIES + 1).to_le_bytes());
    let mut locator = [0; 20];
    locator[..4].copy_from_slice(b"PK\x06\x07");
    locator[8..16].copy_from_slice(&(offset as u64).to_le_bytes());
    bytes.extend(zip64);
    bytes.extend(locator);
    bytes.extend(end);
    assert_eq!(reject(&bytes), "archive entries");
    assert_eq!(reject(&[]), "archive");
}

#[test]
#[ignore = "requires a locally built release ZIP"]
fn windows_portable_archive() {
    let path = PathBuf::from(std::env::var_os("KIZ_TEST_RELEASE_ZIP").unwrap());
    let dir = tempfile::tempdir().unwrap();
    let root = extract(&path, dir.path()).unwrap();
    assert_eq!(
        fs::read_to_string(root.join("portable.txt"))
            .unwrap()
            .trim(),
        env!("CARGO_PKG_VERSION").replace('+', "")
    );
}
