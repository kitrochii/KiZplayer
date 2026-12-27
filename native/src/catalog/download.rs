use super::{
    adapter,
    audio_cache::{recording_id, uses_resolver},
    encoder, get, music_dir, previews, Res, Track, DIRECT, FALLBACK, PROXY,
};
use crate::lang::msg;
use serde_json::json;
use std::{
    collections::HashMap,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{atomic::Ordering, Arc, LazyLock, Mutex, OnceLock},
};
use tempfile::{NamedTempFile, TempPath};

const MAX_AUDIO_BYTES: u64 = 120_000_000;

#[cfg(test)]
pub fn audio(t: &Track) -> Res<PathBuf> {
    download(t, 0, "")
}

pub fn download(t: &Track, quality: u8, recording: &str) -> Res<PathBuf> {
    type Job = Arc<OnceLock<Res<PathBuf>>>;
    static JOBS: LazyLock<Mutex<HashMap<String, Job>>> = LazyLock::new(Default::default);
    if !uses_resolver(&t.source) {
        return direct(t);
    }
    let key = format!(
        "{}:{}:{}:{}:{}:{recording}",
        t.key(),
        quality,
        FALLBACK.load(Ordering::Relaxed),
        PROXY.load(Ordering::Relaxed),
        DIRECT.load(Ordering::Relaxed)
    );
    let job = JOBS.lock().unwrap().entry(key.clone()).or_default().clone();
    let result = job.get_or_init(|| resolve(t, quality, recording)).clone();
    let mut jobs = JOBS.lock().unwrap();
    if jobs.get(&key).is_some_and(|j| Arc::ptr_eq(j, &job)) {
        jobs.remove(&key);
    }
    result
}

fn resolve(t: &Track, quality: u8, recording: &str) -> Res<PathBuf> {
    let exact = !recording.is_empty() && recording == t.key();
    let fallback = match t.cached() {
        Some(file) if !exact || recording_id(&file).as_deref() == Some(recording) => {
            return existing(file);
        }
        cached => cached,
    };
    let quality = match quality {
        1 => "96",
        2 => "64",
        _ => "best",
    };
    let payload = json!({
        "track": t,
        "quality": quality,
        "fallback": FALLBACK.load(Ordering::Relaxed),
        "recording": recording,
    });
    let response = adapter::stream("resolve", payload, |_| {});
    let file = match response {
        Ok(value) => PathBuf::from(value.as_str().ok_or(msg::CACHE_ERROR)?),
        Err(error) => return fallback.ok_or(error),
    };
    if !file.is_file() {
        return Err(msg::CACHE_ERROR.into());
    }
    t.save_alias(music_dir(), &file);
    Ok(file)
}

fn existing(path: PathBuf) -> Res<PathBuf> {
    if path.is_file() {
        Ok(path)
    } else {
        Err(msg::FILE_MISSING.into())
    }
}

fn direct(t: &Track) -> Res<PathBuf> {
    if let Some(path) = t.cached() {
        return existing(path);
    }
    if t.source == "demo" {
        return crate::demo::audio();
    }
    let preview = t.is_preview();
    if !preview && t.source != "au" {
        return Err(msg::FILE_MISSING.into());
    }
    let dir = music_dir();
    fs::create_dir_all(dir).map_err(|_| msg::CACHE_ACCESS_ERROR)?;
    let id = t.safe_id();
    let path = t.download_path(dir, &id);
    let url = if preview {
        previews::url(&id, t.source == "it")?
    } else {
        format!("https://api.audius.co/v1/tracks/{id}/stream")
    };
    let stream = get(&url)
        .call()
        .map_err(|_| msg::TRACK_UNAVAILABLE)?
        .into_reader();
    let mut file = save_stream(stream, dir)?;
    if preview {
        file = decode_preview(&file, dir)?;
    }
    file.persist(&path).map_err(|_| msg::CACHE_ERROR)?;
    Ok(path)
}

fn save_stream(reader: impl Read, dir: &Path) -> Res<TempPath> {
    let mut file = NamedTempFile::new_in(dir).map_err(|_| msg::CREATE_FILE_ERROR)?;
    let mut input = reader.take(MAX_AUDIO_BYTES + 1);
    let size = std::io::copy(&mut input, &mut file).map_err(|_| msg::DOWNLOAD_INTERRUPTED)?;
    if !(1..=MAX_AUDIO_BYTES).contains(&size) {
        return Err(msg::TRACK_SIZE_ERROR.into());
    }
    file.flush().map_err(|_| msg::WRITE_ERROR)?;
    Ok(file.into_temp_path())
}

fn decode_preview(input: &Path, dir: &Path) -> Res<TempPath> {
    let decoded = tempfile::Builder::new()
        .suffix(".wav")
        .tempfile_in(dir)
        .map_err(|_| msg::CREATE_FILE_ERROR)?
        .into_temp_path();
    let status = encoder()
        .args(["-y", "-v", "error", "-i"])
        .arg(input)
        .args(["-vn", "-t", "90", "-ac", "2", "-ar", "44100"])
        .arg(&decoded)
        .status()
        .map_err(|_| msg::PREVIEW_FFMPEG)?;
    if !status.success() {
        return Err(msg::PREVIEW_UNAVAILABLE.into());
    }
    Ok(decoded)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rodio::{Decoder, Source};
    use std::time::Duration;

    #[test]
    fn bundled_track_decodes_and_seeks() {
        let mut sound =
            Decoder::try_from(fs::File::open(audio(&Track::demo()).unwrap()).unwrap()).unwrap();
        assert!(
            sound
                .total_duration()
                .unwrap()
                .as_secs()
                .abs_diff(Track::demo().duration)
                < 2
        );
        sound.try_seek(Duration::from_secs(12)).unwrap();
        assert!(sound.take(48000).any(|v| v.abs() > 0.005));
    }

    #[test]
    fn failed_or_abandoned_streams_leave_no_files() {
        let dir = tempfile::tempdir().unwrap();
        assert!(save_stream(std::io::empty(), dir.path()).is_err());
        let file = save_stream(&b"partial"[..], dir.path()).unwrap();
        assert_eq!(fs::read(&file).unwrap(), b"partial");
        drop(file);
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[test]
    fn legacy_tracks_use_only_the_local_cache() {
        let dir = music_dir();
        fs::create_dir_all(dir).unwrap();
        let file = tempfile::Builder::new()
            .prefix("legacy-")
            .suffix(".m4a")
            .tempfile_in(dir)
            .unwrap();
        fs::write(file.path(), b"cached").unwrap();
        let id = file.path().file_stem().unwrap().to_string_lossy();
        let tracks = ["win", "unknown"].map(|source| Track::stub(source, &id));
        for t in &tracks {
            assert_eq!(audio(t).unwrap(), file.path());
        }
        file.close().unwrap();
        for t in &tracks {
            assert_eq!(audio(t).unwrap_err(), msg::FILE_MISSING);
        }
    }

    #[test]
    fn local_file_is_checked_without_an_adapter() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("local.flac");
        let track = Track::local(path.clone());
        assert!(audio(&track).is_err());
        fs::write(&path, b"local").unwrap();
        assert_eq!(audio(&track).unwrap(), path);
    }

    #[test]
    #[ignore = "requires local FFmpeg"]
    fn preview_wav_is_seekable_and_replaces_the_destination() {
        let dir = tempfile::tempdir().unwrap();
        let demo = fs::File::open(audio(&Track::demo()).unwrap()).unwrap();
        let source = save_stream(demo, dir.path()).unwrap();
        let file = decode_preview(&source, dir.path()).unwrap();
        let path = dir.path().join("test.preview.wav");
        fs::write(&path, b"old").unwrap();
        file.persist(&path).unwrap();
        drop(source);
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
        let mut sound = Decoder::try_from(fs::File::open(path).unwrap()).unwrap();
        assert_eq!(sound.sample_rate(), 44_100);
        assert_eq!(sound.channels(), 2);
        sound.try_seek(Duration::from_secs(8)).unwrap();
        assert!(sound.take(44_100).any(|v| v.abs() > 0.005));
    }
}
