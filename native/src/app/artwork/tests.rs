use super::*;

fn setup() -> (Artwork, mpsc::Receiver<Request>) {
    let (tx, rx) = mpsc::channel();
    (Artwork::with_sender(tx), rx)
}

fn request(cache: &mut Artwork, key: &str, current: bool) {
    let placement = cache.placement(key, current).unwrap();
    cache.enqueue(key.to_owned(), Track::default(), None, placement);
}

#[test]
fn replacement_ignores_old_jobs_and_evicts_only_the_coldest_thumbnail() {
    let ctx = Context::default();
    let (mut cache, rx) = setup();
    let make = || Some(Cover::new(&ctx, "test", RgbaImage::new(4, 4)));
    for i in 0..CAPACITY {
        request(&mut cache, &i.to_string(), false);
        let job = rx.try_recv().unwrap();
        assert!(cache.finish(job.key, job.version, make(), "0"));
    }
    let old = Instant::now() - Duration::from_secs(10);
    for key in ["0", "1", "2"] {
        cache.entries[key].used.set(old);
    }
    assert!(cache.get("1").is_some());
    request(&mut cache, "new", true);
    let first = rx.try_recv().unwrap();
    cache.invalidate("new");
    request(&mut cache, "new", true);
    let second = rx.try_recv().unwrap();
    assert!(!cache.finish(first.key, first.version, None, "0"));
    assert!(cache.finish(second.key, second.version, make(), "0"));
    assert_eq!(cache.entries.len(), CAPACITY);
    for key in ["0", "1", "new"] {
        assert!(cache.get(key).is_some());
    }
    assert!(cache.get("2").is_none());
}

#[test]
fn backlog_reserves_playback_and_failures_can_retry() {
    let (mut cache, rx) = setup();
    for i in 0..WORKERS * 2 {
        request(&mut cache, &i.to_string(), false);
    }
    assert!(cache.placement("next", false).is_none());
    assert_eq!(cache.waiting.len(), WORKERS);
    assert!(cache.placement("next", true).is_some());
    assert!(cache.placement("0", true).is_none());
    let job = rx.try_recv().unwrap();
    assert!(cache.loading("0"));
    assert!(!cache.finish(job.key, job.version, None, "next"));
    assert!(!cache.loading("0"));
    assert!(cache.placement("0", false).is_none());
    cache.failed.insert("0".into(), Instant::now() - RETRY);
    assert!(cache.placement("0", false).is_some());
}

#[test]
fn rapid_switches_keep_only_a_bounded_backlog_and_prioritize_the_latest() {
    let (mut cache, rx) = setup();
    for i in 0..1000 {
        request(&mut cache, &i.to_string(), true);
        assert!(cache.running.len() <= WORKERS);
        assert!(cache.waiting.len() <= WORKERS);
    }
    let running: Vec<_> = rx.try_iter().collect();
    assert_eq!(running.len(), WORKERS);
    let first = &running[0];
    assert!(!cache.finish(first.key.clone(), first.version, None, "999"));
    assert_eq!(rx.try_recv().unwrap().key, "999");
    assert!(cache.placement("4", false).is_some());
}

#[test]
fn queued_thumbnail_can_be_promoted_and_a_stale_reply_releases_its_slot() {
    let (mut cache, rx) = setup();
    for i in 0..WORKERS {
        request(&mut cache, &i.to_string(), false);
    }
    let running: Vec<_> = rx.try_iter().collect();
    request(&mut cache, "row", false);
    request(&mut cache, "selected", false);
    request(&mut cache, "selected", true);
    assert_eq!(cache.waiting.len(), 2);
    assert!(cache.placement("selected", true).is_none());
    cache.invalidate("0");
    assert!(rx.try_recv().is_err());
    assert!(!cache.finish("0".into(), running[0].version, None, "selected"));
    assert_eq!(rx.try_recv().unwrap().key, "selected");
    assert!(cache.placement("0", false).is_some());
    assert!(cache.loading("row"));
    cache.invalidate("row");
    assert!(!cache.loading("row"));
    assert!(cache.waiting.is_empty());
}
