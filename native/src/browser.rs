use crate::catalog::{music_command, root, Track};
use eframe::egui::{Context, OpenUrl};
use serde_json::{json, Value};
use std::{
    io::{BufRead, BufReader, Write},
    process::{ChildStdin, Stdio},
    sync::mpsc,
    thread,
};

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
    input: ChildStdin,
    events: mpsc::Receiver<Value>,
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
        let mut child = music_command()
            .args(["-B", "-X", "utf8"])
            .arg(root().join("native/bridge.py"))
            .arg(url)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let input = child.stdin.take().unwrap();
        let output = child.stdout.take().unwrap();
        let (tx, events) = mpsc::channel();
        thread::spawn(move || {
            for line in BufReader::new(output).lines().map_while(Result::ok) {
                if let Ok(v) = serde_json::from_str(&line) {
                    if tx.send(v).is_err() {
                        break;
                    }
                    ctx.request_repaint();
                }
            }
            let _ = child.wait();
            drop(tx);
            ctx.request_repaint();
        });
        let mut tab = Self {
            input,
            events,
            playing: false,
            connected: false,
            attached: false,
            pos,
        };
        tab.send(json!({"volume":volume,"seek":pos}));
        Ok(tab)
    }

    fn send(&mut self, command: Value) {
        let _ = writeln!(self.input, "{command}");
    }
    pub fn toggle(&mut self) {
        self.send(json!({"play":!self.playing}));
    }
    pub fn seek(&mut self, pos: f64) {
        self.send(json!({"seek":pos}));
    }
    pub fn volume(&mut self, volume: f32) {
        self.send(json!({"volume":volume}));
    }
    pub fn poll(&mut self, ctx: &Context, duration: &mut f64) -> Status {
        loop {
            let v = match self.events.try_recv() {
                Ok(v) => v,
                Err(mpsc::TryRecvError::Empty) => return Status::Active,
                Err(mpsc::TryRecvError::Disconnected) => return Status::Lost,
            };
            if let Some(url) = v["url"]
                .as_str()
                .filter(|s| s.starts_with("http://127.0.0.1:"))
            {
                ctx.open_url(OpenUrl::new_tab(url));
                continue;
            }
            match v["status"].as_str() {
                Some("attached") => self.attached = true,
                Some("ended") => return Status::Ended,
                Some("playing" | "paused") => {
                    self.connected = true;
                    self.playing = v["status"] == "playing";
                    self.pos = v["pos"].as_f64().unwrap_or(self.pos);
                    if let Some(n) = v["duration"].as_f64().filter(|n| *n > 0.) {
                        *duration = n;
                    }
                }
                _ => return Status::Lost,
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
