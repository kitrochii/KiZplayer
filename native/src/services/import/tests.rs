use super::*;
use crate::services::Action;
use serde_json::json;

#[test]
fn import_keeps_counts_separate_from_translations() {
    let mut s = Services::default();
    s.previews.push(Preview {
        list: List {
            name: "Mix".into(),
            tracks: vec![],
        },
        skipped: 3,
        missing: vec![],
    });
    s.select_export(0);
    assert_eq!(s.import_status, ImportStatus::Skipped(3));
    assert!(s.import_status.label().ends_with(": 3"));
    s.import_progress(&json!({"phase":"read", "progress":[5,8]}));
    assert_eq!(s.import_status, ImportStatus::Progress(msg::LOADING, 5, 8));
    assert!(s.import_status.label().ends_with("  5 / 8"));
    s.import_progress(&json!({"phase":"read", "progress":[]}));
    assert_eq!(s.import_status, ImportStatus::Message(msg::LOADING));
}

#[test]
fn single_playlist_drop_opens_import_only_for_supported_extensions() {
    for name in ["tracks.JSON", "export.CsV", "местный.m3u", "local.M3U8"] {
        assert!(is_playlist_drop(&[name.into()]));
    }
    assert!(!is_playlist_drop(&["song.MP3".into()]));
    assert!(!is_playlist_drop(&["list.m3u".into(), "song.wav".into()]));
    assert!(!is_playlist_drop(&[]));
}

#[test]
fn import_replacements_keep_original_positions() {
    let track = |id: &str| Track::stub("", id);
    let mix = || Preview {
        list: List {
            name: "mix".into(),
            tracks: vec![track("b"), track("d")],
        },
        missing: vec![(0, "a".into(), 0), (2, "c".into(), 0), (4, "e".into(), 0)],
        skipped: 0,
    };
    let ids = |p: Preview| p.list.tracks.into_iter().map(|t| t.id).collect::<Vec<_>>();
    let mut s = mix();
    let mut skipped = mix();
    skipped.skip_missing(0);
    skipped.fill_missing(1, track("e"));
    skipped.fill_missing(0, track("c"));
    assert!(skipped.missing.is_empty());
    assert_eq!(ids(skipped), ["b", "c", "d", "e"]);
    s.fill_missing(2, track("e"));
    s.fill_missing(0, track("a"));
    s.fill_missing(0, track("c"));
    assert_eq!(ids(s), ["a", "b", "c", "d", "e"]);
}

#[test]
fn import_reply_updates_only_requested_rows() {
    let mut s = Services::default();
    let reply = json!({"result":{"name":"Mix","tracks":[],"missing":[[0,"One",1],[1,"Two",2]]}});
    assert_eq!(s.finish_import(&reply), msg::IMPORT_DONE);
    let mut track = Track::stub("yt", "a");
    s.accept_replacement(1, &json!(track));
    assert_eq!(s.previews[0].missing.len(), 2);
    track.source = "sc".into();
    s.accept_replacement(1, &json!(track));
    s.accept_replacement(1, &json!(track));
    assert_eq!(s.previews[0].missing.len(), 1);
    assert_eq!(s.previews[0].list.tracks.len(), 1);
    assert_eq!(
        s.finish_import(&json!({"error":"empty"})),
        msg::IMPORT_ERROR
    );
    assert!(s.previews.is_empty());
    assert_eq!(s.import_status, ImportStatus::Message(msg::EMPTY_LIST));
}

#[test]
fn switching_import_discards_gaps_and_rejects_bad_positions() {
    let mut s = Services::default();
    let reply =
        |a, b| json!({"result":{"name":"Mix","tracks":[{}],"missing":[[a,"A",1],[b,"B",2]]}});
    assert_eq!(s.finish_import(&reply(0, 2)), msg::IMPORT_DONE);
    assert_eq!(s.finish_replacements(false), msg::SOUNDCLOUD_SEARCH_ERROR);
    s.reset_import();
    s.fill_missing(0, Track::default());
    assert!(s.previews.is_empty());
    let mut malformed = reply(0, 2);
    malformed["result"]["missing"][1] = json!([2, "B"]);
    assert_eq!(s.finish_import(&malformed), msg::IMPORT_ERROR);
    for (a, b) in [(0, 0), (1, 0), (1, 3), (0, -1)] {
        assert_eq!(s.finish_import(&reply(a, b)), msg::IMPORT_ERROR);
        assert!(s.previews.is_empty());
    }
}

#[test]
fn cancelling_file_import_stops_the_worker() {
    let (release, gate) = mpsc::channel();
    let (done, result) = mpsc::channel();
    let mut s = Services {
        reading: Some(crate::background::Pending::new(
            &Context::default(),
            move |cancel| {
                gate.recv().unwrap();
                let read = playlist_file::read(std::path::Path::new("cancelled.csv"), cancel);
                done.send(read.as_ref().err().copied()).unwrap();
                read
            },
        )),
        ..Default::default()
    };
    s.cloud_status = msg::SYNCED.into();
    assert!(s.busy() && s.importing());
    s.cancel();
    release.send(()).unwrap();
    assert_eq!(
        result
            .recv_timeout(std::time::Duration::from_secs(3))
            .unwrap(),
        Some(msg::DOWNLOAD_INTERRUPTED)
    );
    assert!(!s.busy());
    assert_eq!(s.cloud_status, msg::SYNCED);
}

#[test]
fn only_result_or_error_finishes_import() {
    let mut s = Services::default();
    let events = br#"{"debug":true}
{"phase":"read","progress":[2,3]}
{"result":{"name":"Mix","tracks":[],"missing":[[0,"One",1]]}}
{"error":"late"}"#;
    let reply = crate::child::json_lines(&events[..])
        .find_map(|value| s.handle_event(Action::Import, value))
        .unwrap();
    assert_eq!(s.import_status, ImportStatus::Progress(msg::LOADING, 2, 3));
    assert_eq!(s.finish_import(&reply), msg::IMPORT_DONE);
    assert!(s
        .handle_event(Action::Replace, json!({"position":-1}))
        .is_none());
    let failure = json!({"error":"empty"});
    assert_eq!(
        s.handle_event(Action::Replace, failure.clone()),
        Some(failure)
    );
}
