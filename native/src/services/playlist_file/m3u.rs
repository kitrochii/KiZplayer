use super::{Preview, READ};
use crate::catalog::{Track, AUDIO_EXTENSIONS};
use std::path::{Path, PathBuf};

pub(super) fn parse(bytes: &[u8], path: &Path) -> Result<Preview, &'static str> {
    let text = std::str::from_utf8(bytes).map_err(|_| "Сохраните плейлист в UTF-8")?;
    let base = path.parent().ok_or(READ)?;
    let mut result = Preview::new(
        path.file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into(),
    );
    let mut info = None;
    for line in text.trim_start_matches('\u{feff}').lines().map(str::trim) {
        if let Some(title) = line.strip_prefix("#PLAYLIST:") {
            if !title.trim().is_empty() {
                result.list.name = title.trim().to_owned();
            }
        } else if let Some(value) = line.strip_prefix("#EXTINF:") {
            info = value.split_once(',');
        } else if !line.is_empty() && !line.starts_with('#') {
            let metadata = info.take();
            let Some(file) = local_audio(base, line) else {
                result.skipped += 1;
                continue;
            };
            let mut track = Track::local(file);
            if let Some((duration, label)) = metadata {
                track.duration = duration
                    .trim()
                    .parse::<u64>()
                    .unwrap_or_default()
                    .min(86400);
                let (artist, title) = label.trim().split_once(" - ").unwrap_or(("", label));
                if !artist.trim().is_empty() {
                    track.artist = artist.trim().into();
                }
                if !title.trim().is_empty() {
                    track.title = title.trim().into();
                }
            }
            result.list.tracks.push(track);
        }
    }
    if result.list.tracks.is_empty() {
        return Err("В плейлисте нет доступных локальных аудиофайлов");
    }
    Ok(result)
}

fn local_entry(line: &str) -> Option<&str> {
    let line = line.trim_matches('"');
    if line.contains("://") || matches!(line.as_bytes(), [b'/' | b'\\', b'/' | b'\\', ..]) {
        return None;
    }
    Some(line)
}

fn local_audio(base: &Path, line: &str) -> Option<PathBuf> {
    let line = local_entry(line)?;
    #[cfg(not(windows))]
    let line = line.replace('\\', "/");
    let file = base.join(line);
    let ext = file.extension()?.to_str()?;
    (AUDIO_EXTENSIONS.iter().any(|e| ext.eq_ignore_ascii_case(e)) && file.is_file()).then_some(file)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::playlist_file::read;

    #[test]
    fn m3u_rejects_network_paths_before_accessing_files() {
        for prefix in [r"\\", "//", r"\/", r"/\"] {
            let path = format!("{prefix}server/share/song.mp3");
            assert_eq!(local_entry(&path), None);
            assert_eq!(local_entry(&format!("\"{path}\"")), None);
        }
        assert_eq!(local_entry("https://example.com/song.mp3"), None);
        for path in ["/music/song.mp3", r"C:\Music\song.mp3", r"sub\song.mp3"] {
            assert_eq!(local_entry(path), Some(path));
        }
    }

    #[test]
    fn m3u_resolves_local_paths_and_preserves_duplicates() {
        let dir = tempfile::tempdir().unwrap();
        let audio = dir.path().join("А - Песня.MP3");
        let playlist = dir.path().join("list.M3U8");
        std::fs::write(&audio, []).unwrap();
        let text = format!("\u{feff}#EXTM3U\r\n#PLAYLIST: Мой список\r\n#EXTINF:65,Б - Другая\nА - Песня.MP3\n#EXTINF:10,Пропуск\nmissing.wav\nhttps://example.com/song.mp3\nlist.M3U8\n\"{}\"", audio.display());
        std::fs::write(&playlist, text).unwrap();
        let preview = read(&playlist).unwrap().remove(0);
        assert_eq!(preview.list.name, "Мой список");
        assert_eq!(preview.skipped, 3);
        let tracks = preview.list.tracks;
        assert_eq!(tracks.len(), 2);
        assert!(tracks[0].same(&tracks[1]));
        assert_eq!(tracks[0].artist, "Б");
        assert_eq!(tracks[0].title, "Другая");
        assert_eq!(tracks[0].duration, 65);
        assert_eq!(tracks[1].title, "Песня");
        assert_eq!(tracks[1].duration, 0);
        assert!(parse(b"#EXTM3U", &audio).is_err());
        assert!(parse(&[0xff], &audio).is_err());
    }
}
