use super::{adapter, data, val, Res, Track};
use crate::lang::msg;
use serde::Deserialize;
use serde_json::{json, Value};
use std::{fs, path::Path};

#[derive(Default, Clone)]
pub struct Lyrics {
    pub lines: Vec<(f64, String)>,
    pub source: String,
    pub timed: bool,
}
#[derive(Deserialize)]
pub struct LyricChoice {
    pub artist: String,
    pub title: String,
    pub duration: u64,
    pub timed: bool,
    pub text: String,
}
pub fn lyric_search(title: &str, artist: &str, duration: u64) -> Res<Vec<LyricChoice>> {
    let query = json!({"title": title, "artist": artist, "duration": duration});
    serde_json::from_value(adapter::request("lyric-search", query)?)
        .map_err(|_| msg::LRCLIB_ERROR.into())
}
impl Lyrics {
    pub fn missing(&self) -> bool {
        self.lines.is_empty() && self.source != msg::LOOKING_FOR_LYRICS
    }
    pub fn file(p: &Path) -> Res<Self> {
        let text = fs::read_to_string(p).map_err(|_| msg::UTF8_REQUIRED)?;
        Ok(Self::parse(&text, msg::FILE))
    }
    pub fn parse(text: &str, source: &str) -> Self {
        let mut lines = vec![];
        let mut offset = 0.;
        for row in text.lines() {
            let mut rest = row.trim_start_matches('\u{feff}').trim();
            let mut times = vec![];
            while let Some((tag, tail)) = rest.strip_prefix('[').and_then(|s| s.split_once(']')) {
                rest = tail;
                if let Some((m, s)) = tag.split_once(':') {
                    if m == "offset" {
                        offset = s.parse::<f64>().unwrap_or(0.) / 1000.;
                        continue;
                    }
                    if let (Ok(m), Ok(s)) = (m.parse::<u32>(), s.replace(':', ".").parse::<f64>()) {
                        if s.is_finite() {
                            times.push(m as f64 * 60. + s)
                        }
                    }
                }
            }
            for time in times {
                lines.push((time, rest.trim().to_owned()))
            }
        }
        lines.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (time, _) in &mut lines {
            *time = (*time - offset).max(0.)
        }
        let timed = !lines.is_empty();
        if !timed {
            lines = text.lines().map(|s| (0., s.to_owned())).collect()
        }
        Self {
            lines,
            source: source.into(),
            timed,
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LyricLookup {
    Offline,
    Automatic,
    Refresh,
}

pub fn lyrics(t: &Track, mode: LyricLookup) -> Res<Lyrics> {
    let refresh = mode == LyricLookup::Refresh;
    if t.source == "demo" {
        return Ok(crate::demo::words());
    }
    if matches!(t.source.as_str(), "it" | "dz") {
        return Ok(Lyrics {
            source: msg::PREVIEW_NO_SYNC.into(),
            ..Default::default()
        });
    }
    if !refresh && t.source == "file" {
        for ext in ["lrc", "txt"] {
            let path = Path::new(&t.id).with_extension(ext);
            if path
                .metadata()
                .is_ok_and(|m| m.is_file() && m.len() <= 2 * 1024 * 1024)
            {
                let words = Lyrics::file(&path)?;
                if !words.lines.is_empty() {
                    return Ok(words);
                }
            }
        }
    }
    let cache = match t.source.as_str() {
        "yt" => Some(data().join(format!("lyrics-{}.json", t.safe_id()))),
        "sc" | "bc" | "au" | "sp" => {
            Some(data().join(format!("lyrics-{}-{}.json", t.source, t.safe_id())))
        }
        _ => None,
    };
    let cached = cache
        .as_ref()
        .and_then(|path| fs::read(path).ok())
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok());
    if let Some(v) = cached.as_ref().filter(|v| {
        !refresh
            && v["match_version"] == 3
            && (t.duration == 0
                || v["duration"]
                    .as_u64()
                    .is_some_and(|d| d.abs_diff(t.duration) <= 3))
    }) {
        return decode(v);
    }
    if mode == LyricLookup::Offline {
        return Ok(Lyrics::default());
    }
    let v = {
        let video = if t.source == "yt" { &t.id } else { "" };
        let previous = if refresh {
            cached
                .as_ref()
                .map(|v| {
                    if v["lines"].is_array() {
                        "youtube"
                    } else {
                        v["fingerprint"].as_str().unwrap_or("")
                    }
                })
                .unwrap_or("")
        } else {
            ""
        };
        let query = json!({
            "video": video,
            "title": t.title,
            "artist": t.artist,
            "duration": t.duration,
            "previous": previous,
        });
        let result = adapter::request("lyrics", query);
        match result {
            Ok(mut v)
                if v.get("source").is_some()
                    && (previous.is_empty() || v["lrc"].is_string() || v["lines"].is_array()) =>
            {
                v["match_version"] = Value::from(3);
                v["duration"] = Value::from(t.duration);
                if let Some(path) = cache.filter(|_| t.duration > 0 || t.source == "yt") {
                    let _ = crate::storage::json(&path, &v);
                }
                v
            }
            _ if cached.is_some() && !refresh => cached.unwrap(),
            Ok(_) if refresh => return Err(msg::NO_OTHER_LYRICS.into()),
            other => other?,
        }
    };
    decode(&v)
}

fn decode(v: &Value) -> Res<Lyrics> {
    let source = val(&v["source"]);
    if let Some(rows) = v["lines"].as_array() {
        return Ok(Lyrics {
            source,
            timed: true,
            lines: rows
                .iter()
                .map(|row| (row[0].as_f64().unwrap_or(0.), val(&row[1])))
                .collect(),
        });
    }
    Ok(Lyrics::parse(
        v["lrc"].as_str().or(v["text"].as_str()).unwrap_or_default(),
        &source,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timed_lyrics_sort_repeat_and_apply_offset() {
        let words = Lyrics::parse(
            "\u{feff}[00:02.50][00:05.00]припев\n[00:00.02]старт\n[offset:100]",
            "LRC",
        );
        assert!(words.timed);
        assert_eq!(
            words.lines,
            vec![
                (0., "старт".into()),
                (2.4, "припев".into()),
                (4.9, "припев".into())
            ]
        );
    }

    #[test]
    fn offline_prefers_lrc_then_txt_and_never_needs_an_adapter() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("song.flac");
        let track = Track::local(path.clone());
        assert!(lyrics(&track, LyricLookup::Offline).unwrap().missing());
        fs::write(path.with_extension("txt"), "Пример").unwrap();
        let plain = lyrics(&track, LyricLookup::Automatic).unwrap();
        assert!(!plain.timed);
        assert_eq!(plain.lines[0].1, "Пример");
        fs::write(path.with_extension("lrc"), "[00:01.20]Строка").unwrap();
        let synced = lyrics(&track, LyricLookup::Offline).unwrap();
        assert!(synced.timed);
        assert_eq!(synced.lines[0], (1.2, "Строка".into()));
    }
}
