use super::{data, Track, FALLBACK};
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    sync::atomic::Ordering,
};

pub(crate) fn uses_resolver(source: &str) -> bool {
    matches!(source, "yt" | "sp" | "sc" | "bc")
}

impl Track {
    pub fn preview_file(&self) -> Option<PathBuf> {
        self.cached().filter(|path| match self.source.as_str() {
            "it" | "dz" | "file" | "demo" => path.is_file(),
            _ => recording_id(path).as_deref() == Some(self.key().as_str()),
        })
    }

    pub fn cached(&self) -> Option<PathBuf> {
        if self.source == "file" {
            return Some(PathBuf::from(&self.id));
        }
        self.cached_in(&data().join("Music"), FALLBACK.load(Ordering::Relaxed))
    }

    fn cached_in(&self, music: &Path, fallback: bool) -> Option<PathBuf> {
        if !uses_resolver(&self.source) {
            let path = match self.source.as_str() {
                "demo" => music.join("first-light.wav"),
                "it" | "dz" => {
                    music.join(format!("{}-{}.preview.wav", self.source, self.safe_id()))
                }
                "au" => music.join(format!("au-{}.mp3", self.safe_id())),
                _ => music.join(format!("{}.m4a", self.safe_id())),
            };
            return path.is_file().then_some(path);
        }
        let stem = self.cache_stem();
        let direct = ["m4a", "mp3"]
            .iter()
            .map(|ext| music.join(format!("{stem}.{ext}")))
            .find(|path| nonempty(path));
        if direct.is_some() || (!fallback && self.source != "sp") {
            return direct;
        }
        read_alias(music, &self.alias_name()).filter(|path| nonempty(path))
    }

    fn cache_stem(&self) -> String {
        if self.source == "yt" {
            self.safe_id()
        } else {
            format!("{}-{}", self.source, self.safe_id())
        }
    }

    fn alias_name(&self) -> String {
        format!("{}-{}.alt", self.source, self.safe_id())
    }

    pub(super) fn save_alias(&self, music: &Path, file: &Path) {
        if file.file_stem().and_then(|s| s.to_str()) != Some(self.cache_stem().as_str()) {
            if let Some(name) = file.file_name().and_then(|name| name.to_str()) {
                let _ = crate::storage::bytes(&music.join(self.alias_name()), name);
            }
        }
    }
}

fn nonempty(path: &Path) -> bool {
    path.metadata().is_ok_and(|m| m.is_file() && m.len() > 0)
}

fn read_alias(music: &Path, alias: &str) -> Option<PathBuf> {
    let name = fs::read_to_string(music.join(alias)).ok()?;
    if !name
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
        || !(name.ends_with(".mp3") || name.ends_with(".m4a"))
    {
        return None;
    }
    Some(music.join(name))
}

pub fn audio_origin(path: &Path) -> &'static str {
    let name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or_default();
    if name.starts_with("sc-") {
        "SoundCloud"
    } else if name.starts_with("au-") {
        "Audius"
    } else if name.starts_with("bc-") {
        "Bandcamp"
    } else {
        "YouTube Music"
    }
}

pub(super) fn recording_id(path: &Path) -> Option<String> {
    let stem = path.file_stem()?.to_str()?;
    if !matches!(path.extension()?.to_str()?, "mp3" | "m4a")
        || !stem
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    {
        return None;
    }
    match stem.split_once('-') {
        Some((service @ ("sc" | "au" | "bc"), id)) if !id.is_empty() && id.len() <= 64 => {
            Some(format!("{service}:{id}"))
        }
        _ if stem.len() == 11 => Some(format!("yt:{stem}")),
        _ => None,
    }
}

// Старые версии сохраняли выбранные записи только в файлах Music/*.alt.
pub fn saved_recordings(keys: Vec<String>) -> Vec<(String, String)> {
    read_recordings(&data().join("Music"), keys)
}

fn read_recordings(music: &Path, keys: Vec<String>) -> Vec<(String, String)> {
    let Ok(files) = fs::read_dir(music) else {
        return vec![];
    };
    let aliases: HashSet<_> = files
        .flatten()
        .filter_map(|file| {
            let name = file.file_name().into_string().ok()?;
            name.ends_with(".alt").then_some(name)
        })
        .collect();
    if aliases.is_empty() {
        return vec![];
    }
    keys.into_iter()
        .filter_map(|key| {
            let (source, id) = key.split_once(':')?;
            if !uses_resolver(source)
                || !id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
            {
                return None;
            }
            let alias = format!("{source}-{id}.alt");
            if !aliases.contains(&alias) {
                return None;
            }
            let path = read_alias(music, &alias)?;
            let target = recording_id(&path)?;
            (target != key).then_some((key, target))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(source: &str) -> Track {
        Track {
            source: source.into(),
            id: "abcdefghijk".into(),
            ..Default::default()
        }
    }

    #[test]
    fn original_wins_over_fallback_and_empty_files_are_skipped() {
        let dir = tempfile::tempdir().unwrap();
        let music = dir.path();
        let original = track("yt");
        let path = music.join("abcdefghijk.m4a");
        let alt = music.join("sc-42.mp3");
        fs::write(&path, b"").unwrap();
        fs::write(&alt, b"cached").unwrap();
        original.save_alias(music, &alt);
        assert!(original.cached_in(music, false).is_none());
        assert_eq!(original.cached_in(music, true), Some(alt.clone()));
        let spotify = track("sp");
        spotify.save_alias(music, &alt);
        assert_eq!(spotify.cached_in(music, false), Some(alt));
        fs::write(&path, b"original").unwrap();
        assert_eq!(original.cached_in(music, true), Some(path));
    }

    #[test]
    fn legacy_aliases_only_reference_other_recordings_in_music() {
        let dir = tempfile::tempdir().unwrap();
        let music = dir.path().join("Music");
        fs::create_dir(&music).unwrap();
        fs::write(dir.path().join("sc-42.mp3"), b"outside").unwrap();
        let original = track("yt");
        fs::write(music.join(original.alias_name()), "../sc-42.mp3").unwrap();
        assert!(original.cached_in(&music, true).is_none());
        fs::write(music.join("sc-1.alt"), "sc-1.mp3").unwrap();
        fs::write(music.join("bc-2.alt"), "abcdefghijk.m4a").unwrap();
        let keys = vec![
            original.key(),
            "sc:1".into(),
            "bc:2".into(),
            "file:local".into(),
        ];
        assert_eq!(
            read_recordings(&music, keys),
            [("bc:2".into(), original.key())]
        );
    }
}
