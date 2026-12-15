use crate::catalog::{Res, Track};
use rodio::{Decoder, OutputStream, OutputStreamBuilder, Sink, Source};
#[cfg(windows)]
use std::time::{SystemTime, UNIX_EPOCH};
use std::{fs::File, path::Path, time::Duration};
#[cfg(windows)]
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Playback,
};

#[derive(Default)]
pub struct Deck {
    stream: Option<OutputStream>,
    pub sink: Option<Sink>,
    pub duration: f64,
    pub spectrum: crate::spectrum::Spectrum,
}
impl Deck {
    pub fn open(&mut self, path: &Path, volume: f32) -> Res<()> {
        let file = File::open(path).map_err(|_| "Файл не найден")?;
        let decoder = Decoder::try_from(file).map_err(|_| "Формат записи не поддерживается")?;
        if self.stream.is_none() {
            let mut stream = OutputStreamBuilder::open_default_stream()
                .map_err(|_| "Нет устройства воспроизведения")?;
            stream.log_on_drop(false);
            self.stream = Some(stream)
        }
        let sink = Sink::connect_new(self.stream.as_ref().unwrap().mixer());
        if let Some(time) = decoder.total_duration() {
            self.duration = time.as_secs_f64()
        }
        sink.set_volume(volume);
        sink.append(self.spectrum.tap(decoder));
        self.sink = Some(sink);
        Ok(())
    }
    pub fn stop(&mut self) {
        self.spectrum.reset();
        if let Some(s) = self.sink.take() {
            s.stop()
        }
    }
    pub fn seek(&self, time: f64) -> bool {
        self.sink
            .as_ref()
            .is_some_and(|s| s.try_seek(Duration::from_secs_f64(time)).is_ok())
    }
}
#[derive(Clone, Copy)]
pub enum Action {
    Read,
    Toggle,
    Next,
    Prev,
    Seek(f64),
}
pub struct Remote {
    pub track: Track,
    pub pos: f64,
    pub playing: bool,
}
#[cfg(not(windows))]
pub fn session(action: Action) -> Result<Remote, ()> {
    let run = |args: &[&str]| {
        let out = std::process::Command::new("playerctl")
            .args(args)
            .output()
            .map_err(|_| ())?;
        if !out.status.success() {
            return Err(());
        }
        Ok(String::from_utf8_lossy(&out.stdout).trim_end().to_owned())
    };
    match action {
        Action::Read => {}
        Action::Toggle => {
            run(&["play-pause"])?;
        }
        Action::Next => {
            run(&["next"])?;
        }
        Action::Prev => {
            run(&["previous"])?;
        }
        Action::Seek(t) => {
            run(&["position", &t.to_string()])?;
        }
    }
    let info = run(&[
        "metadata",
        "--format",
        "{{status}}\n{{position}}\n{{mpris:length}}\n{{artist}}\n{{title}}",
    ])?;
    let mut fields = info.lines();
    let playing = fields.next() == Some("Playing");
    let seconds = |s: Option<&str>| s.and_then(|v| v.parse::<f64>().ok()).unwrap_or_default() / 1e6;
    let pos = seconds(fields.next());
    let duration = seconds(fields.next()).round() as u64;
    let artist = fields.next().unwrap_or_default().to_owned();
    let title = fields.next().ok_or(())?.to_owned();
    Ok(Remote {
        track: Track {
            id: format!("{artist} - {title}"),
            artist,
            title,
            duration,
            source: "win".into(),
            ..Default::default()
        },
        pos,
        playing,
    })
}
#[cfg(windows)]
pub fn session(action: Action) -> windows::core::Result<Remote> {
    let session = Manager::RequestAsync()?.get()?.GetCurrentSession()?;
    match action {
        Action::Toggle => {
            session.TryTogglePlayPauseAsync()?.get()?;
        }
        Action::Next => {
            session.TrySkipNextAsync()?.get()?;
        }
        Action::Prev => {
            session.TrySkipPreviousAsync()?.get()?;
        }
        Action::Seek(t) => {
            session
                .TryChangePlaybackPositionAsync((t * 1e7) as i64)?
                .get()?;
        }
        Action::Read => {}
    }
    let m = session.TryGetMediaPropertiesAsync()?.get()?;
    let time = session.GetTimelineProperties()?;
    let playing = session.GetPlaybackInfo()?.PlaybackStatus()? == Playback::Playing;
    let duration = time.EndTime()?.Duration.max(0) as f64 / 1e7;
    let mut pos = time.Position()?.Duration as f64 / 1e7;
    if playing {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs_f64();
        let updated = time.LastUpdatedTime()?.UniversalTime as f64 / 1e7 - 11644473600.;
        if now - updated < duration {
            pos += (now - updated).max(0.)
        }
    }
    let artist = m
        .Artist()?
        .to_string()
        .trim_end_matches(" - Topic")
        .to_owned();
    let title = m.Title()?.to_string();
    Ok(Remote {
        track: Track {
            id: format!("{artist} - {title}"),
            title,
            artist,
            duration: duration.round() as u64,
            source: "win".into(),
            ..Default::default()
        },
        pos: pos.clamp(0., duration),
        playing,
    })
}
