use super::*;

fn list(name: &str, tracks: Vec<Track>) -> List {
    List {
        name: name.into(),
        tracks,
    }
}

#[test]
fn snapshot_preserves_order_duplicates_and_online_metadata_only() {
    let mut library = Library::default();
    assert_eq!(snapshot(&library), json!({"liked": [], "lists": []}));
    let a = Track::stub("yt", "a");
    let b = Track::stub("sc", "b");
    let file = Track::stub("file", "private.mp3");
    let system = Track::stub("win", "private");
    library.liked = vec![file.clone(), b.clone(), system.clone(), a.clone()];
    library.lists = vec![
        list("Mix", vec![file.clone(), a.clone(), a.clone(), b.clone()]),
        list("Mix", vec![file.clone(), system]),
    ];
    library.remember(&a, file);
    library.recordings.insert(a.key(), "sc:1".into());
    library
        .recordings
        .insert("sp:unlisted".into(), "yt:other".into());
    for source in ["file", "win"] {
        let local = Track::stub(source, "private");
        let remote = Track::stub("yt", source);
        library.recordings.insert(remote.key(), "sc:2".into());
        library.replacements.insert(local.key(), remote);
        library.recordings.insert(b.key(), local.key());
        library.replacements.insert(format!("sp:{source}"), local);
    }
    assert_eq!(
        snapshot(&library),
        json!({
            "liked": [b, a],
            "lists": [{"name": "Mix", "tracks": [a, a, b]}, {"name": "Mix", "tracks": []}],
            "recordings": {"yt:a": "sc:1"},
        })
    );
}

#[test]
fn local_positions_match_insertion_for_longer_and_shorter_remote_lists() {
    for mask in 0..128 {
        let local: Vec<_> = (0..7)
            .map(|i| {
                let source = if mask & (1 << i) == 0 { "yt" } else { "file" };
                Track::stub(source, &i.to_string())
            })
            .collect();
        for len in 0..=8 {
            let mut remote: Vec<_> = (0..len)
                .map(|i| Track::stub("sc", &i.to_string()))
                .collect();
            let mut expected = remote.clone();
            for (i, t) in local.iter().enumerate().filter(|(_, t)| t.source == "file") {
                expected.insert(i.min(expected.len()), t.clone());
            }
            restore_files(&local, &mut remote);
            assert!(remote
                .iter()
                .map(Track::key)
                .eq(expected.iter().map(Track::key)));
        }
    }
}

#[test]
fn duplicate_names_match_by_occurrence_and_keep_unmatched_files() {
    let local = [
        list("Mix", vec![Track::stub("yt", "a")]),
        list("B", vec![Track::stub("file", "b1")]),
        list(
            "Mix",
            vec![Track::stub("yt", "a"), Track::stub("file", "m2")],
        ),
        list(
            "Mix",
            vec![Track::stub("file", "m3"), Track::stub("yt", "b")],
        ),
        list("Gone", vec![Track::stub("yt", "c")]),
        list("B", vec![Track::stub("file", "b2")]),
    ];
    let mut remote = vec![
        list("Mix", vec![Track::stub("sc", "1")]),
        list("Mix", vec![Track::stub("sc", "2")]),
        list("B", vec![Track::stub("sc", "3")]),
    ];
    restore_lists(&local, &mut remote);
    let rows: Vec<_> = remote
        .iter()
        .map(|l| {
            (
                l.name.as_str(),
                l.tracks.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
            )
        })
        .collect();
    assert_eq!(
        rows,
        [
            ("Mix", vec!["1"]),
            ("Mix", vec!["2", "m2"]),
            ("B", vec!["b1", "3"]),
            ("Mix", vec!["m3"]),
            ("B", vec!["b2"]),
        ]
    );
}

#[test]
fn unchanged_reply_skips_library_write_and_advances_merge_base() {
    let mut library = Library::default();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("telegram-base.json");
    crate::storage::json(&path, &snapshot(&library)).unwrap();
    library.liked = vec![Track::stub("file", "private"), Track::stub("yt", "added")];
    let sent = snapshot(&library);
    let result = sent.clone();
    assert!(!apply_if_changed(&mut library, &sent, &result, |_| panic!()).unwrap());
    crate::storage::json(&path, &result).unwrap();
    let actual: Value = crate::storage::read_json(&path).unwrap();
    assert_eq!(actual, sent);
    assert_eq!(library.liked.len(), 2);
}

#[test]
fn sync_rollback_restores_all_fields_and_preserves_private_recordings() {
    let mut library = Library {
        liked: vec![
            Track::stub("file", "private"),
            Track::stub("yt", "a"),
            Track::stub("win", "device"),
        ],
        lists: vec![list("Mix", vec![Track::stub("file", "song")])],
        ..Default::default()
    };
    library.remember(&Track::stub("yt", "a"), Track::stub("sc", "1"));
    library.recordings.insert("yt:a".into(), "sc:1".into());
    library
        .recordings
        .insert("yt:unlisted".into(), "sc:2".into());
    library.recordings.insert("sc:b".into(), "yt:local".into());
    let before = serde_json::to_value(&library).unwrap();
    let sent = snapshot(&library);
    let result = json!({
        "liked": [Track::stub("sc", "b")], "lists": [],
        "replacements": {"file:foreign": Track::stub("yt", "c"), "sc:b": Track::stub("win", "foreign")},
        "recordings": {"sc:b": "yt:c", "yt:a": "file:foreign", "win:foreign": "yt:a"}
    });
    assert!(apply_if_changed(&mut library, &sent, &result, |_| Err(
        std::io::ErrorKind::PermissionDenied.into()
    ))
    .is_err());
    assert_eq!(serde_json::to_value(&library).unwrap(), before);
    assert!(apply_if_changed(&mut library, &sent, &result, |_| Ok(())).unwrap());
    assert_eq!(library.liked[0].id, "private");
    assert_eq!(library.liked[1].id, "b");
    assert_eq!(library.liked[2].id, "device");
    assert_eq!(library.lists[0].tracks[0].id, "song");
    assert!(library.replacements.is_empty());
    assert_eq!(library.recordings.len(), 2);
    assert!(!library.recordings.contains_key("yt:a"));
    assert_eq!(library.recordings["yt:unlisted"], "sc:2");
    assert_eq!(library.recordings["sc:b"], "yt:c");
}

#[test]
fn legacy_device_overrides_survive_cloud_replacements_and_rollback() {
    let mut l = Library::default();
    let original = Track::stub("sp", "song");
    let file = Track::stub("file", "private");
    let win = Track::stub("win", "device");
    let chosen = Track::stub("sc", "1");
    l.replacements.insert(original.key(), file.clone());
    l.replacements.insert(win.key(), chosen.clone());
    let sent = snapshot(&l);
    let mut result = sent.clone();
    result["replacements"] = json!({"sp:song": chosen});
    let before = serde_json::to_value(&l).unwrap();
    assert!(apply_if_changed(&mut l, &sent, &result, |_| Err(
        std::io::ErrorKind::PermissionDenied.into()
    ))
    .is_err());
    assert_eq!(serde_json::to_value(&l).unwrap(), before);
    apply_if_changed(&mut l, &sent, &result, |_| Ok(())).unwrap();
    assert_eq!(l.selected(&original), &file);
    assert_eq!(l.selected(&win), &chosen);
    assert_eq!(snapshot(&l), result);
}

#[test]
fn replacements_survive_restart_and_sync_without_session_data() {
    let mut l = Library::default();
    let original = Track::stub("sp", "first");
    let chosen = Track::stub("sc", "123");
    l.liked.push(original.clone());
    l.remember(&original, chosen.clone());
    l.recordings.insert(chosen.key(), "yt:abc".into());
    l.recordings.insert("yt:private".into(), "sc:321".into());
    l.recent.push(Track::local("private.wav".into()));
    let mut restored: Library = serde_json::from_slice(&serde_json::to_vec(&l).unwrap()).unwrap();
    assert!(restored.selected(&original).same(&chosen));
    let doc = snapshot(&restored);
    assert_eq!(doc["replacements"]["sp:first"]["id"], "123");
    assert_eq!(doc["recordings"], json!({"sc:123":"yt:abc"}));
    assert!(!doc.to_string().contains("private"));
    let local = Track::local("private.wav".into());
    restored.remember(&original, local.clone());
    assert!(restored.selected(&original).same(&local));
    assert_eq!(snapshot(&restored), doc);
    let next = Track {
        id: "456".into(),
        ..chosen.clone()
    };
    restored.remember(&original, next.clone());
    restored.recordings.insert(next.key(), "yt:stale".into());
    let restored_json = serde_json::to_vec(&restored).unwrap();
    let mut restored: Library = serde_json::from_slice(&restored_json).unwrap();
    assert!(restored.selected(&restored.liked[0]).same(&next));
    assert_eq!(restored.recording(&next), next.key());
    assert_eq!(restored.replacements.len(), 1);
    assert_eq!(snapshot(&restored)["replacements"]["sp:first"]["id"], "456");
    restored.remember(&original, original.clone());
    assert!(snapshot(&restored).get("replacements").is_none());
}
