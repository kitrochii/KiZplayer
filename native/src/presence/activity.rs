use crate::{
    catalog::Track,
    lang::{msg, tr},
};
use serde_json::{json, Value};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

const PROJECT: &str = "https://github.com/kitrochii/KiZplayer";

pub(super) struct Playback {
    key: String,
    playing: bool,
    english: bool,
    pos: f64,
    duration: f64,
    sampled: Instant,
}

impl Playback {
    pub(super) fn new(key: String, playing: bool, english: bool, pos: f64, duration: f64) -> Self {
        Self {
            key,
            playing,
            english,
            pos,
            duration,
            sampled: Instant::now(),
        }
    }

    pub(super) fn matches(&self, current: &Self) -> bool {
        let predicted = if self.playing {
            self.pos + current.sampled.duration_since(self.sampled).as_secs_f64()
        } else {
            self.pos
        };
        self.key == current.key
            && self.playing == current.playing
            && self.english == current.english
            && self.duration.round() as u64 == current.duration.round() as u64
            && (current.pos - predicted).abs() < if current.playing { 1. } else { 0.01 }
    }

    pub(super) fn payload(&self, t: &Track, image: Option<&str>) -> Value {
        if self.key.is_empty() {
            return Value::Null;
        }
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64;
        activity(t, image, self.playing, self.pos, self.duration, now)
    }
}

fn time(t: f64) -> String {
    format!("{:02}:{:02}", t as u64 / 60, t as u64 % 60)
}

fn activity(
    t: &Track,
    image: Option<&str>,
    playing: bool,
    pos: f64,
    duration: f64,
    now: u64,
) -> Value {
    let cut = |s: &str| s.chars().take(120).collect::<String>();
    let artist = t.display_artist();
    let mut a = json!({"type": 2, "details": cut(&t.title), "state": cut(artist)});
    if playing {
        let start = now.saturating_sub((pos * 1000.) as u64);
        a["timestamps"] = json!({"start":start});
        if duration > pos {
            a["timestamps"]["end"] = json!(start + (duration * 1000.) as u64)
        }
    } else {
        a["state"] = json!(format!(
            "{} {} / {} · {}",
            tr(msg::PAUSED),
            time(pos),
            time(duration),
            artist.chars().take(80).collect::<String>()
        ));
    }
    if let Some(url) = t.link() {
        a["details_url"] = json!(url);
        a["buttons"] = json!([
            {"label": tr(msg::OPEN_TRACK), "url": url},
            {"label": tr(msg::PROJECT_LINK), "url": PROJECT}
        ]);
        let source = image.unwrap_or(&t.image);
        let image = if source.starts_with("https://")
            && !source.contains("/images/default_avatar")
            && source.len() <= 256
        {
            source.to_owned()
        } else if t.source == "yt" {
            format!("https://i.ytimg.com/vi/{}/hqdefault.jpg", t.safe_id())
        } else {
            String::new()
        };
        if !image.is_empty() {
            a["assets"] = json!({
                "large_image": image,
                "large_url": PROJECT,
                "large_text": "github.com/kitrochii/KiZplayer"
            });
        }
    }
    a
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn refreshes_after_seeks_or_changes_but_not_for_normal_playback() {
        let sent = Playback::new("x".into(), true, false, 1., 90.);
        let mut current = Playback::new("x".into(), true, false, 6., 90.3);
        current.sampled = sent.sampled + Duration::from_secs(5);
        assert!(sent.matches(&current));
        current.pos = 7.;
        assert!(!sent.matches(&current));
        current.pos = 6.;
        current.english = true;
        assert!(!sent.matches(&current));
        current.english = false;
        current.duration = 90.7;
        assert!(!sent.matches(&current));
        current.duration = 90.;
        current.playing = false;
        assert!(!sent.matches(&current));
        let paused = Playback::new("x".into(), false, false, 6., 90.);
        assert!(paused.matches(&current));
        current.pos = 6.1;
        assert!(!paused.matches(&current));
    }

    #[test]
    fn payload_uses_public_cover_only_for_visible_online_tracks() {
        let public = "https://example.org/cover.jpg";
        let mut track = Track {
            source: "yt".into(),
            id: "8qFiG1SjtgI".into(),
            image: "original".into(),
            ..Default::default()
        };
        let mut playback = Playback::new(track.key(), true, false, 1., 90.);
        let data = playback.payload(&track, Some(public));
        assert_eq!(data["assets"]["large_image"], public);
        assert_eq!(track.image, "original");
        track.source = "file".into();
        playback.key = track.key();
        assert!(playback.payload(&track, Some(public))["assets"].is_null());
        playback.key.clear();
        assert!(playback.payload(&track, Some(public)).is_null());
    }

    #[test]
    fn discord_clock_and_private_files() {
        let mut t = Track {
            source: "yt".into(),
            id: "8qFiG1SjtgI".into(),
            artist: "greyrock".into(),
            title: "фобии".into(),
            ..Default::default()
        };
        let a = activity(&t, None, true, 53., 107., 100000);
        assert_eq!(a["assets"]["large_text"], "github.com/kitrochii/KiZplayer");
        assert_eq!(a["assets"]["large_url"], PROJECT);
        assert_eq!(a["buttons"][1]["url"], PROJECT);
        let local = Track::local("song.mp3".into());
        crate::lang::set(true);
        let english = activity(&t, None, false, 53., 107., 100000);
        let local_playing = activity(&local, None, true, 0., 0., 100000);
        let local_paused = activity(&local, None, false, 0., 0., 100000);
        crate::lang::set(false);
        assert_eq!(local_playing["state"], "Local file");
        assert_eq!(local_paused["state"], "Paused 00:00 / 00:00 · Local file");
        assert_eq!(local.display_artist(), msg::LOCAL_FILE);
        assert_eq!(english["buttons"][0]["label"], "Open track");
        assert_eq!(english["buttons"][1]["label"], "KiZplayer on GitHub");
        assert!(english["state"].as_str().unwrap().starts_with("Paused "));
        assert_eq!(
            activity(&t, None, true, 53., 107., 100000)["buttons"][1]["label"],
            msg::PROJECT_LINK
        );
        assert_eq!(a["timestamps"], json!({"start":47000,"end":154000}));
        assert_eq!(
            a["details_url"],
            "https://music.youtube.com/watch?v=8qFiG1SjtgI"
        );
        t.source = "file".into();
        t.id = "private/path".into();
        t.image = t.id.clone();
        let a = activity(&t, None, false, 53., 107., 100000);
        assert!(
            !a.to_string().contains("private")
                && a["assets"].is_null()
                && a["timestamps"].is_null()
        );
        assert!(a["state"].as_str().unwrap().contains("00:53"));
    }
}
