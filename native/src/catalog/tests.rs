use super::*;
use rodio::{Decoder, Source};
use std::fs;

#[test]
#[ignore = "uses live search and decodes public audio"]
fn alternative_catalogs() {
    for i in 2..=4 {
        let list = search("greyrock фобии", i).unwrap();
        let t = list.first().expect("no results");
        let sound = Decoder::try_from(fs::File::open(audio(t).unwrap()).unwrap()).unwrap();
        assert!(
            sound.take(48000 * 5).any(|v| v.abs() > 0.001),
            "{}",
            t.origin()
        );
        println!("{}: {}", t.origin(), t.title);
    }
}

#[test]
#[ignore = "calls the live catalog"]
fn spotify_covers_and_lyrics() {
    for (id, artist, title) in [
        (
            "1JSTJqkT5qHq8MDJnJbRE1",
            "The Police",
            "Every Breath You Take",
        ),
        ("json-test", "pyatno", "Осколки"),
    ] {
        let t = Track {
            source: "sp".into(),
            id: id.into(),
            artist: artist.into(),
            title: title.into(),
            ..Default::default()
        };
        let img = cover(&t, None).expect(title);
        assert!(img.width() >= 600, "{title}: {}", img.width());
    }
    assert!(lyric_search("Осколки", "pyatno", 132)
        .unwrap()
        .iter()
        .any(|r| r.timed));
}

#[test]
#[ignore = "uses live search and decodes public audio"]
fn online_sources() {
    let songs = search("Sqwore Barry Dylan", 0).unwrap();
    assert!(songs.iter().any(|t| t.id == "thIdYTuAr0M"));
    let tracks = search("synthwave", 1).unwrap();
    let t = &tracks[0];
    let file = audio(t).unwrap();
    assert_eq!(t.cached().unwrap(), file);
    let sound = Decoder::try_from(fs::File::open(file).unwrap()).unwrap();
    assert!(
        sound
            .total_duration()
            .unwrap()
            .as_secs()
            .abs_diff(t.duration)
            < 3
    );
}
