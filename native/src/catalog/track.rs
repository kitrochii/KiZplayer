use crate::lang::{msg, tr};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const AUDIO_EXTENSIONS: &[&str] = &["mp3", "flac", "wav", "ogg", "m4a", "aac"];

pub(crate) fn is_audio_extension(extension: &str) -> bool {
    AUDIO_EXTENSIONS
        .iter()
        .any(|e| extension.eq_ignore_ascii_case(e))
}

pub(super) fn id_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')
}

pub(crate) fn valid_slug(id: &str) -> bool {
    !id.is_empty() && id.bytes().all(id_byte)
}

pub(crate) fn valid_spotify_id(id: &str) -> bool {
    id.len() == 22 && id.bytes().all(|b| b.is_ascii_alphanumeric())
}

#[derive(Default, Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(default)]
pub struct Track {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub image: String,
    pub source: String,
    pub duration: u64,
    pub url: String,
}

impl Track {
    #[cfg(test)]
    pub(crate) fn stub(source: &str, id: &str) -> Self {
        Self {
            source: source.into(),
            id: id.into(),
            ..Self::default()
        }
    }

    pub(crate) fn is_device_only(&self) -> bool {
        matches!(self.source.as_str(), "file" | "win")
    }

    pub(crate) fn is_local(&self) -> bool {
        self.is_device_only() || self.source == "demo"
    }

    pub(crate) fn is_preview(&self) -> bool {
        matches!(self.source.as_str(), "it" | "dz")
    }

    pub(crate) fn is_online(&self) -> bool {
        super::uses_resolver(&self.source) || self.source == "au" || self.is_preview()
    }

    pub fn link(&self) -> Option<String> {
        let id = self.safe_id();
        Some(match self.source.as_str() {
            "yt" => format!("https://music.youtube.com/watch?v={id}"),
            "sp" if id.len() == 22 => format!("https://open.spotify.com/track/{id}"),
            "bc" if bandcamp_track(&self.url) => self.url.clone(),
            "it" => format!("https://music.apple.com/song/{id}"),
            "dz" => format!("https://www.deezer.com/track/{id}"),
            "sc" if self.url.starts_with("https://soundcloud.com/") => self.url.clone(),
            "sc" => format!(
                "https://w.soundcloud.com/player/?url=https%3A%2F%2Fapi.soundcloud.com%2Ftracks%2F{id}"
            ),
            "au" if self.url.starts_with("https://audius.co/") => self.url.clone(),
            "au" => format!("https://audius.co/tracks/{id}"),
            _ => return None,
        })
    }

    pub fn key(&self) -> String {
        [self.source.as_str(), ":", self.id.as_str()].concat()
    }

    pub fn same(&self, t: &Self) -> bool {
        self.source == t.source && self.id == t.id
    }

    pub fn display_artist(&self) -> &str {
        if self.source == "file"
            && self.artist == msg::LOCAL_FILE
            && Path::new(&self.id)
                .file_stem()
                .and_then(|s| s.to_str())
                .is_some_and(|name| !name.contains(" - "))
        {
            tr(msg::LOCAL_FILE)
        } else {
            &self.artist
        }
    }

    pub fn display_title(&self) -> String {
        format!("{} — {}", self.display_artist(), self.title)
    }

    pub fn origin(&self) -> &str {
        match self.source.as_str() {
            "yt" => "YouTube Music",
            "sp" => "Spotify",
            "au" => "Audius",
            "sc" => "SoundCloud",
            "bc" => "Bandcamp",
            "dz" => msg::DEEZER_PREVIEW,
            "it" => msg::ITUNES_PREVIEW,
            "demo" => crate::APP_NAME,
            _ => msg::ON_DEVICE,
        }
    }

    pub fn demo() -> Self {
        Self {
            id: "first-light".into(),
            title: "First Light".into(),
            artist: crate::APP_NAME.into(),
            source: "demo".into(),
            duration: 24,
            ..Default::default()
        }
    }

    pub fn local(path: PathBuf) -> Self {
        let name = path.file_stem().unwrap_or_default().to_string_lossy();
        let (artist, title) = name.split_once(" - ").unwrap_or((msg::LOCAL_FILE, &name));
        Self {
            id: path.to_string_lossy().into(),
            title: title.into(),
            artist: artist.into(),
            source: "file".into(),
            image: Self::local_image(&path),
            duration: 0,
            url: String::new(),
        }
    }

    pub fn local_image(path: &Path) -> String {
        ["jpg", "png", "webp", "jpeg"]
            .iter()
            .map(|ext| path.with_extension(ext))
            .find(|p| p.is_file())
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default()
    }

    pub fn safe_id(&self) -> String {
        self.id
            .bytes()
            .filter(|&b| id_byte(b))
            .take(64)
            .map(char::from)
            .collect()
    }
}

fn bandcamp_track(url: &str) -> bool {
    let Some((host, path)) = url.strip_prefix("https://").and_then(|s| s.split_once('/')) else {
        return false;
    };
    host.ends_with(".bandcamp.com")
        && host
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-'))
        && path.starts_with("track/")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn artist_labels_preserve_names_and_saved_metadata() {
        let saved = serde_json::json!({
            "id": "song.mp3", "title": "song", "artist": msg::LOCAL_FILE, "source": "file"
        });
        let mut track: Track = serde_json::from_value(saved).unwrap();
        let before = track.clone();
        let label = track.display_title();
        assert!(label == format!("{} — song", msg::LOCAL_FILE) || label == "Local file — song");
        assert_eq!(track, before);
        track.source = "sp".into();
        assert_eq!(track.display_artist(), msg::LOCAL_FILE);
        let named = Track::local(format!("{} - song.mp3", msg::LOCAL_FILE).into());
        assert_eq!(named.display_artist(), msg::LOCAL_FILE);
        let other = Track::local(format!("{} - song.mp3", msg::QUEUE).into());
        assert_eq!(other.display_artist(), msg::QUEUE);
    }

    #[test]
    fn identity_ignores_metadata_but_equality_includes_it() {
        let original = Track::demo();
        let mut edited = original.clone();
        edited.duration += 1;
        assert!(original.same(&edited));
        assert_ne!(original, edited);
        edited.source = "file".into();
        assert!(!original.same(&edited));
    }

    #[test]
    fn bandcamp_links_only_open_artist_track_pages() {
        let mut track = Track {
            source: "bc".into(),
            url: "https://my-band.bandcamp.com/track/live".into(),
            ..Default::default()
        };
        assert_eq!(track.link().as_deref(), Some(track.url.as_str()));
        for invalid in [
            "https://my-band.bandcamp.com/album/live",
            "https://my-band.bandcamp.com.example.org/track/live",
            "https://user@my-band.bandcamp.com/track/live",
            "http://my-band.bandcamp.com/track/live",
        ] {
            track.url = invalid.into();
            assert!(track.link().is_none());
        }
    }
}
