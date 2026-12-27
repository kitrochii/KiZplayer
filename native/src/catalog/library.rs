use super::{data, recording_id, Track, ALL};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashMap},
    fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Serialize, Deserialize)]
pub struct List {
    pub name: String,
    pub tracks: Vec<Track>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Repeat {
    Off,
    All,
    One,
}

impl Repeat {
    pub fn next(self) -> Self {
        match self {
            Self::Off => Self::All,
            Self::All => Self::One,
            Self::One => Self::Off,
        }
    }

    fn read<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        match Value::deserialize(d)? {
            Value::Bool(true) => Ok(Self::One),
            Value::Bool(false) => Ok(Self::Off),
            v => serde_json::from_value(v).map_err(serde::de::Error::custom),
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct CustomTheme {
    pub name: String,
    pub background: [u8; 3],
    pub text: [u8; 3],
    pub accent: [u8; 3],
}

#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct Library {
    pub theme: usize,
    pub themes: Vec<CustomTheme>,
    pub auto_update: bool,
    pub proxy_port: u16,
    pub direct: bool,
    pub fallback: bool,
    pub browser_fallback: bool,
    pub eq: [i8; 5],
    pub eq_presets: BTreeMap<String, [i8; 5]>,
    pub active_preset: Option<String>,
    pub adaptive_lyrics: bool,
    pub quality: u8,
    pub animations: bool,
    pub english: bool,
    pub zoom: f32,
    #[serde(default)]
    pub cover_share: f32,
    pub captions: bool,
    pub hide_lyrics: bool,
    pub auto_lyrics: bool,
    pub adaptive_export: bool,
    pub discord: bool,
    pub discord_id: String,
    pub lists: Vec<List>,
    pub liked: Vec<Track>,
    pub replacements: BTreeMap<String, Track>,
    // Локальные замены не попадают в облачную копию.
    pub local_choices: BTreeMap<String, Track>,
    pub recordings: BTreeMap<String, String>,
    pub files: Vec<Track>,
    pub recent: Vec<Track>,
    pub last: Track,
    pub volume: f32,
    pub reveal: usize,
    pub density: u32,
    pub align: usize,
    pub flip: bool,
    pub art: usize,
    pub source: usize,
    pub shuffle: bool,
    #[serde(deserialize_with = "Repeat::read")]
    pub repeat: Repeat,
    pub tint: usize,
    pub scale: f32,
    pub custom_text: HashMap<String, PathBuf>,
    pub custom_art: HashMap<String, PathBuf>,
}

impl Default for Library {
    fn default() -> Self {
        Self {
            english: false,
            auto_update: true,
            proxy_port: 0,
            direct: false,
            fallback: true,
            browser_fallback: false,
            eq: [0; 5],
            eq_presets: Default::default(),
            active_preset: None,
            adaptive_lyrics: false,
            quality: 0,
            zoom: 1.,
            cover_share: 0.,
            captions: true,
            hide_lyrics: false,
            auto_lyrics: true,
            adaptive_export: false,
            animations: true,
            discord: false,
            discord_id: String::new(),
            lists: vec![],
            liked: vec![],
            replacements: Default::default(),
            local_choices: Default::default(),
            recordings: Default::default(),
            files: vec![],
            recent: vec![],
            last: Track::demo(),
            volume: 0.6,
            reveal: 0,
            density: 54,
            align: 1,
            flip: false,
            art: 0,
            source: ALL,
            shuffle: false,
            repeat: Repeat::Off,
            tint: 0,
            theme: 0,
            themes: vec![],
            scale: 1.0,
            custom_text: Default::default(),
            custom_art: Default::default(),
        }
    }
}

impl Library {
    pub fn recording(&self, t: &Track) -> String {
        // Сначала пробуем ручную замену, даже если для неё уже нашли другую запись.
        if matches!(t.source.as_str(), "yt" | "sc" | "bc")
            && self.replacements.values().any(|chosen| chosen.same(t))
        {
            return t.key();
        }
        self.recordings.get(&t.key()).cloned().unwrap_or_default()
    }

    pub fn remember_audio(&mut self, t: &Track, path: &Path) -> bool {
        if !matches!(t.source.as_str(), "yt" | "sp" | "bc" | "sc")
            || path.parent() != Some(data().join("Music").as_path())
        {
            return false;
        }
        let Some(target) = recording_id(path) else {
            return false;
        };
        let key = t.key();
        if key == target {
            return self.recordings.remove(&key).is_some();
        }
        if self.recordings.get(&key) == Some(&target) {
            return false;
        }
        self.recordings.insert(key, target);
        true
    }

    pub fn selected<'a>(&'a self, original: &'a Track) -> &'a Track {
        if self.local_choices.is_empty() && self.replacements.is_empty() {
            return original;
        }
        let key = original.key();
        self.local_choices
            .get(&key)
            .or_else(|| self.replacements.get(&key))
            .unwrap_or(original)
    }

    pub fn remember(&mut self, original: &Track, chosen: Track) {
        let key = original.key();
        if chosen.source == "file" && !matches!(original.source.as_str(), "file" | "win" | "demo") {
            self.local_choices.insert(key, chosen);
            return;
        }
        self.local_choices.remove(&key);
        let online =
            |source: &str| matches!(source, "yt" | "sp" | "sc" | "bc" | "au" | "it" | "dz");
        if original.same(&chosen) {
            self.replacements.remove(&key);
        } else if online(&original.source) && online(&chosen.source) {
            self.replacements.insert(key, chosen);
        }
    }

    pub fn read() -> Self {
        fs::read(data().join("native.json"))
            .ok()
            .and_then(|s| serde_json::from_slice(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) -> std::io::Result<()> {
        crate::storage::pretty_json(&data().join("native.json"), self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_settings_keep_automatic_search_and_boolean_repeat() {
        for (settings, repeat) in [
            ("{}", Repeat::Off),
            (r#"{"repeat":false}"#, Repeat::Off),
            (r#"{"repeat":true}"#, Repeat::One),
            (r#"{"repeat":"All"}"#, Repeat::All),
        ] {
            let library: Library = serde_json::from_str(settings).unwrap();
            assert!(library.auto_lyrics);
            assert_eq!(library.repeat, repeat);
        }
    }

    #[test]
    fn local_override_preserves_remote_choice_until_reset() {
        let original = Track {
            source: "sp".into(),
            id: "original".into(),
            ..Default::default()
        };
        let remote = Track {
            source: "sc".into(),
            id: "replacement".into(),
            ..Default::default()
        };
        let file = Track {
            source: "file".into(),
            id: "local.flac".into(),
            ..Default::default()
        };
        let mut library = Library::default();
        library.remember(&original, remote.clone());
        library.remember(&original, file.clone());
        assert_eq!(library.selected(&original), &file);
        assert_eq!(library.replacements.get(&original.key()), Some(&remote));
        library.remember(&original, original.clone());
        assert_eq!(library.selected(&original), &original);
        assert!(library.local_choices.is_empty());
        assert!(library.replacements.is_empty());
    }
}
