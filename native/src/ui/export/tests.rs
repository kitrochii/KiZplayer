use super::*;
use std::fs;

#[test]
fn export_checks_the_cache_again_after_a_track_change_or_timeout() {
    let dir = tempfile::tempdir().unwrap();
    let first = Track::local(dir.path().join("first.wav"));
    let second = Track::local(dir.path().join("second.wav"));
    let mut export = Export::default();
    assert!(!export.cached_audio_ready(&first.key(), &first));
    fs::write(&first.id, b"test").unwrap();
    assert!(!export.cached_audio_ready(&first.key(), &first));
    export.availability.as_mut().unwrap().checked -= Duration::from_secs(2);
    assert!(export.cached_audio_ready(&first.key(), &first));
    assert!(!export.cached_audio_ready(&second.key(), &second));
}

#[test]
fn cover_colors() {
    let mut art = image::RgbaImage::from_pixel(20, 20, image::Rgba([90, 90, 90, 255]));
    let theme = ACCENTS[5];
    assert_eq!(
        Palette::new(theme, Some(&art)).edge,
        Palette::new(theme, None).edge
    );
    for pixel in art.pixels_mut().take(200) {
        pixel.0 = [90, 5, 15, 255];
    }
    art.put_pixel(19, 19, image::Rgba([0, 255, 255, 255]));
    let p = Palette::new(theme, Some(&art));
    assert!(p.edge[0] > p.edge[1] && p.text[0] > p.text[1]);
    assert!(p.text.iter().all(|v| *v >= 200));
}

fn demo_job(out: PathBuf) -> Job {
    let t = Track::demo();
    Job {
        lyric_colors: None,
        colors: Palette::new(ACCENTS[1], None),
        audio: PathBuf::new(),
        out,
        title: format!("{} — {}", t.artist, t.title),
        h: 1080,
        words: lyrics(&t, LyricLookup::Offline).unwrap(),
        art: cover(&t, None).unwrap(),
        style: 0,
        density: 54,
        scale: 1.,
        align: 1,
        mode: 0,
        captions: true,
        progress: Default::default(),
        cancel: Default::default(),
    }
}

#[test]
fn failed_or_cancelled_export_preserves_destination() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("demo.mp4");
    fs::write(&path, b"old").unwrap();
    let mut job = demo_job(path.clone());
    job.audio = dir.path().join("missing.wav");
    assert_eq!(job.encode().unwrap_err(), msg::NO_AUDIO);
    job.cancel.store(true, Ordering::Relaxed);
    assert_eq!(job.encode().unwrap_err(), msg::EXPORT_CANCELLED);
    assert_eq!(fs::read(path).unwrap(), b"old");
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[test]
fn incremental_export_matches_a_fresh_frame_after_seeks() {
    use crate::spectrum::BANDS;
    let mut job = demo_job(PathBuf::new());
    job.h = 720;
    job.words.lines = vec![
        (0., "Первая строка".into()),
        (1., "Длинная строка с переносом и пробелами".into()),
        (2., String::new()),
    ];
    job.words.timed = true;
    let mut renderer = render::Renderer::new(&job, 3.).unwrap();
    let mut fresh = render::Renderer::new(&job, 3.).unwrap();
    let levels = std::array::from_fn(|i| (i % 5) as f32 * 0.25);
    let expected = fresh.frame(1.42, levels);
    for t in [0., 0.8, 1.4, 1.41, 1.8, 2.9, 0.2] {
        renderer.frame(t, [1.; BANDS]);
        renderer.frame(t, [0.; BANDS]);
        assert!(renderer.frame(1.42, levels) == expected, "t={t}");
    }
}

#[test]
#[ignore = "renders the bundled demo with local FFmpeg"]
fn render_mp4() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("demo.mp4");
    fs::write(&path, b"old").unwrap();
    let mut job = demo_job(path.clone());
    job.audio = audio(&Track::demo()).unwrap();
    job.encode().unwrap();
    assert_eq!(job.progress.load(Ordering::Relaxed), 1000);
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    let size = fs::metadata(&path).unwrap().len();
    let decoded = encoder()
        .args(["-v", "error", "-xerror", "-i"])
        .arg(&path)
        .args(["-map", "0:v:0", "-map", "0:a:0", "-f", "null", "-"])
        .status()
        .unwrap();
    assert!(size > 100_000 && decoded.success());
}
