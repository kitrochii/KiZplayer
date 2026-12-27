mod bridge;

use crate::catalog::Track;
use bridge::{Bridge, Command, Playback, State};
use eframe::egui::{Context, OpenUrl};
use std::{sync::mpsc, thread};

pub fn target(t: &Track) -> Option<String> {
    let slug = |s: &str| {
        !s.is_empty()
            && s.bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
    };
    match t.source.as_str() {
        "yt" if t.id.len() == 11 && slug(&t.id) => {
            Some(format!("https://www.youtube.com/watch?v={}", t.id))
        }
        "sc" => {
            let path = t
                .url
                .strip_prefix("https://soundcloud.com/")?
                .trim_end_matches('/');
            let (artist, song) = path.split_once('/')?;
            (slug(artist) && slug(song)).then(|| format!("https://soundcloud.com/{path}"))
        }
        _ => None,
    }
}

pub struct Tab {
    input: mpsc::Sender<Command>,
    events: mpsc::Receiver<State>,
    pub playing: bool,
    pub connected: bool,
    pub attached: bool,
    pub pos: f64,
}

pub enum Status {
    Active,
    Ended,
    Lost,
}

impl Tab {
    pub fn open(ctx: Context, url: String, pos: f64, volume: f32) -> std::io::Result<Self> {
        let server = Bridge::bind(url, pos, volume)?;
        let endpoint = server.endpoint();
        let (input, commands) = mpsc::channel();
        let (tx, events) = mpsc::channel();
        let repaint = ctx.clone();
        thread::Builder::new()
            .name("browser-playback".into())
            .spawn(move || {
                server.run(commands, |state| {
                    let _ = tx.send(state);
                    repaint.request_repaint();
                });
                drop(tx);
                repaint.request_repaint();
            })?;
        ctx.open_url(OpenUrl::new_tab(endpoint));
        Ok(Self {
            input,
            events,
            playing: false,
            connected: false,
            attached: false,
            pos,
        })
    }

    pub fn toggle(&mut self) {
        let _ = self.input.send(Command::Play(!self.playing));
    }
    pub fn seek(&mut self, pos: f64) {
        let _ = self.input.send(Command::Seek(pos));
    }
    pub fn volume(&mut self, volume: f32) {
        let _ = self.input.send(Command::Volume(volume));
    }
    pub fn poll(&mut self, duration: &mut f64) -> Status {
        loop {
            let state = match self.events.try_recv() {
                Ok(v) => v,
                Err(mpsc::TryRecvError::Empty) => return Status::Active,
                Err(mpsc::TryRecvError::Disconnected) => return Status::Lost,
            };
            match state.status {
                Playback::Ready => self.attached = true,
                Playback::Ended => return Status::Ended,
                Playback::Playing | Playback::Paused => {
                    self.connected = true;
                    self.playing = state.status == Playback::Playing;
                    self.pos = state.pos;
                    if state.duration > 0. {
                        *duration = state.duration;
                    }
                }
                Playback::Error => return Status::Lost,
                Playback::Waiting => {}
            }
        }
    }
}

#[cfg(test)]
#[test]
fn only_track_pages() {
    let mut t = Track {
        source: "yt".into(),
        id: "abcdefghijk".into(),
        ..Default::default()
    };
    assert!(target(&t).is_some());
    t.id = "abcde&x=123".into();
    assert!(target(&t).is_none());
    t.source = "sc".into();
    for path in [
        "https://soundcloud.com.evil/a/b",
        "https://soundcloud.com/a/../b",
        "https://soundcloud.com/a/b#fragment",
    ] {
        t.url = path.into();
        assert!(target(&t).is_none());
    }
    t.url = "https://soundcloud.com/a/b-c".into();
    assert!(target(&t).is_some());
}
