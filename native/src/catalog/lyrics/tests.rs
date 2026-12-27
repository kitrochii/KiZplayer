mod lookup;

use super::lrclib::{manual, select, Row};
use super::*;
use serde_json::json;

fn song() -> Row {
    Row {
        title: "Номер".into(),
        artist: "Группа".into(),
        duration: 180.,
        lrc: "[00:02]fixture".into(),
        text: "plain".into(),
    }
}

fn track() -> Track {
    Track {
        title: "Номер".into(),
        artist: "Группа".into(),
        duration: 180,
        id: "abcdefghijk".into(),
        source: "yt".into(),
        ..Default::default()
    }
}

#[test]
fn timed_lyrics_sort_repeat_and_apply_offset() {
    let words = Lyrics::parse(
        "\u{feff}[00:02.50][00:05.00]припев\n[00:00.02]старт\n[offset:100]",
        "LRC",
    );
    assert!(words.timed);
    assert_eq!(
        words.lines,
        vec![
            (0., "старт".into()),
            (2.4, "припев".into()),
            (4.9, "припев".into())
        ]
    );
}

#[test]
fn offline_prefers_lrc_then_txt_and_never_needs_an_adapter() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("song.flac");
    let track = Track::local(path.clone());
    assert!(lyrics(&track, LyricLookup::Offline).unwrap().missing());
    fs::write(path.with_extension("txt"), "Пример").unwrap();
    let plain = lyrics(&track, LyricLookup::Automatic).unwrap();
    assert!(!plain.timed);
    assert_eq!(plain.lines[0].1, "Пример");
    fs::write(path.with_extension("lrc"), "[00:01.20]Строка").unwrap();
    let synced = lyrics(&track, LyricLookup::Offline).unwrap();
    assert!(synced.timed);
    assert_eq!(synced.lines[0], (1.2, "Строка".into()));
}

#[test]
fn manual_orders_versions_limits_results_and_tries_broad_search() {
    let variants = [
        Row {
            title: "Номер (Live)".into(),
            ..song()
        },
        Row {
            lrc: String::new(),
            ..song()
        },
        Row {
            duration: 195.,
            ..song()
        },
        Row {
            artist: "Другой".into(),
            duration: 181.4,
            ..song()
        },
        Row {
            lrc: String::new(),
            text: String::new(),
            ..song()
        },
    ];
    let rows = manual("  Номер ", " ", 180, |name, artist, broad| {
        assert_eq!((name, artist, broad), ("Номер", "", false));
        Ok(variants.to_vec())
    })
    .unwrap();
    let order: Vec<_> = rows
        .iter()
        .map(|r| (r.title.as_str(), r.duration, r.timed))
        .collect();
    assert_eq!(
        order,
        [
            ("Номер", 181, true),
            ("Номер", 195, true),
            ("Номер", 180, false),
            ("Номер (Live)", 180, true)
        ]
    );
    assert_eq!(rows[0].artist, "Другой");
    assert_eq!(rows[2].text, "plain");
    let rows = manual(
        "Номер (Official Audio)",
        "Группа",
        180,
        |name, artist, broad| {
            if !broad {
                return Ok(Vec::new());
            }
            assert_eq!((name, artist), ("Номер", "Группа"));
            Ok(vec![song(); 25])
        },
    )
    .unwrap();
    assert_eq!(rows.len(), 20);
}

#[test]
fn title_only_rejects_ambiguous_or_incomplete_credits() {
    let find = |rows: &[Row]| select("Номер", "", 180, rows, "");
    assert_eq!(find(&[song()]).unwrap()["lrc"], song().lrc);
    assert!(find(&[Row {
        duration: 190.,
        ..song()
    }])
    .is_none());
    assert!(find(&[Row {
        artist: String::new(),
        ..song()
    }])
    .is_none());
    assert!(find(&[
        song(),
        Row {
            artist: "Другой".into(),
            duration: 230.,
            ..song()
        }
    ])
    .is_none());
    assert!(find(&vec![song(); 6]).is_none());
    let mut many = vec![
        Row {
            title: "Тёзка".into(),
            ..song()
        };
        19
    ];
    many.push(song());
    assert!(find(&many).is_none());
}

#[test]
fn refresh_recognizes_the_same_legacy_fingerprint_and_skips_it() {
    let old = "49f69b46a747d806defeb83606d8081d33bbffc332d61a0c7d0bed476761a557";
    let select = |rows: &[Row], duration, previous| {
        select("Номер", "Группа", duration, rows, previous).unwrap()
    };
    assert_eq!(select(&[song()], 0, "")["fingerprint"], old);
    let mut bom = song();
    bom.lrc.insert(0, '\u{feff}');
    assert_eq!(select(&[bom], 0, "")["fingerprint"], old);
    assert_eq!(select(&[song()], 190, "")["text"], "plain");
    let repeated = Row {
        lrc: "  [00:02]fixture \n".into(),
        ..song()
    };
    let other = Row {
        lrc: "[00:03]updated".into(),
        ..song()
    };
    assert_eq!(
        select(std::slice::from_ref(&repeated), 180, old)["text"],
        "plain"
    );
    assert_eq!(
        select(&[repeated, other], 180, old)["lrc"],
        "[00:03]updated"
    );
}

#[test]
fn cache_hits_and_offline_misses_do_not_start_network_requests() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("lyrics.json");
    let t = track();
    let cache = Some(path.as_path());
    assert!(resolve(&t, LyricLookup::Offline, cache, |_| panic!())
        .unwrap()
        .missing());
    let result = resolve(&t, LyricLookup::Automatic, cache, |previous| {
        assert_eq!(previous, "");
        Ok(select(&t.title, &t.artist, t.duration, &[song()], previous).unwrap())
    })
    .unwrap();
    assert_eq!(result.source, "LRCLIB");
    for mode in [LyricLookup::Automatic, LyricLookup::Offline] {
        assert_eq!(
            resolve(&t, mode, cache, |_| panic!()).unwrap().lines,
            result.lines
        );
    }
    let unchanged = fs::read(&path).unwrap();
    let error = resolve(&t, LyricLookup::Refresh, cache, |previous| {
        assert_eq!(
            previous,
            "49f69b46a747d806defeb83606d8081d33bbffc332d61a0c7d0bed476761a557"
        );
        Ok(json!({"source":"LRCLIB","text":"plain"}))
    });
    assert_eq!(error.err().unwrap(), msg::NO_OTHER_LYRICS);
    assert_eq!(fs::read(path).unwrap(), unchanged);
}
