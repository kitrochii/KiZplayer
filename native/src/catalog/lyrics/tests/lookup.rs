use super::*;
use crate::catalog::lyrics::online::lookup;

#[test]
fn native_results_skip_node_and_support_reversed_credits() {
    for name in ["номер - Группа", "Группа — номер (official audio)"] {
        let t = Track {
            title: name.into(),
            artist: "Канал".into(),
            source: "sc".into(),
            ..track()
        };
        let result = lookup(
            &t,
            "",
            |title, artist, broad| {
                assert!(!broad);
                Ok(if (title, artist) == ("номер", "Группа") {
                    vec![song()]
                } else {
                    Vec::new()
                })
            },
            |_| panic!("не нужен YouTube"),
        )
        .unwrap();
        assert_eq!(result["lrc"], song().lrc);
    }
}

#[test]
fn last_resort_requires_known_length_and_skips_refresh() {
    let find = |duration, previous| {
        let t = Track {
            artist: "Канал".into(),
            source: "sc".into(),
            duration,
            ..track()
        };
        lookup(
            &t,
            previous,
            |_, artist, _| {
                Ok(if artist.is_empty() {
                    vec![song()]
                } else {
                    Vec::new()
                })
            },
            |_| Ok(json!([])),
        )
        .unwrap()
    };
    assert_eq!(find(180, "")["lrc"], song().lrc);
    assert_eq!(find(0, ""), json!({}));
    assert_eq!(find(190, ""), json!({}));
    assert_eq!(find(180, "youtube"), json!({}));
}

#[test]
fn direct_video_takes_precedence_until_refresh() {
    let result = lookup(
        &track(),
        "",
        |_, _, _| panic!(),
        |input| {
            assert_eq!(input, json!({"video":"abcdefghijk"}));
            Ok(json!({"source":"YouTube Music","lines":[[2,"match"]]}))
        },
    )
    .unwrap();
    assert_eq!(result["lines"][0][1], "match");
    let next = lookup(
        &track(),
        "youtube",
        |_, _, _| Ok(vec![song()]),
        |_| panic!(),
    )
    .unwrap();
    assert_eq!(next["lrc"], song().lrc);
}

#[test]
fn catalog_fallback_ranks_candidates_and_never_retries_the_original_video() {
    let item = |id, title, artist, duration| json!({"id":id,"title":title,"artist":artist,"duration":duration});
    let mut calls = Vec::new();
    let result = lookup(
        &track(),
        "",
        |_, _, _| Ok(Vec::new()),
        |request| {
            calls.push(request);
            Ok(match calls.len() {
                1 => json!({}),
                2 => json!([
                    item("abcdefghijk", "Номер", "Группа", 180),
                    item("live", "Номер (Live)", "Группа", 180),
                    item("partial", "Номер — Группа", "Группа", 180),
                    item("other", "Номер", "Гость", 180),
                    item("long", "Номер", "Группа", 190),
                    item("short", "Номер", "Группа", 178),
                    item("correct", "Номер", "Группа", 180),
                    item("tie", "Номер", "Группа", 180)
                ]),
                3 => json!({"source":"YouTube Music","lines":[[2,"match"]]}),
                _ => panic!(),
            })
        },
    )
    .unwrap();
    assert_eq!(result["source"], "YouTube Music");
    assert_eq!(
        calls,
        [
            json!({"video":"abcdefghijk"}),
            json!({"query":"Группа Номер"}),
            json!({"video":"correct"})
        ]
    );
}

#[test]
fn plain_text_survives_failures_but_broad_synced_results_win() {
    let plain = |_: Value| Ok(json!({"source":"YouTube Music","text":"untimed"}));
    let failure = |_: &str, _: &str, _: bool| Err(msg::TIMEOUT.into());
    assert_eq!(
        lookup(&track(), "", failure, plain).unwrap()["text"],
        "untimed"
    );
    assert_eq!(
        lookup(&track(), "", failure, |_| Ok(json!({}))).unwrap_err(),
        msg::TIMEOUT
    );
    let broad = |_: &str, _: &str, extended| Ok(if extended { vec![song()] } else { Vec::new() });
    assert_eq!(
        lookup(&track(), "", broad, plain).unwrap()["lrc"],
        song().lrc
    );
}
