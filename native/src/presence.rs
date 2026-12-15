//! Discord desktop IPC. Only the worker touches the pipe; no audio or local paths are sent.
use crate::{app::App, catalog::Track, lang::tr};
use serde_json::{json, Value};
use std::{
    io::{self, Read, Write},
    sync::{
        atomic::{AtomicU8, Ordering},
        mpsc, Arc,
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

#[cfg(windows)]
type Pipe = std::fs::File;
#[cfg(not(windows))]
type Pipe = std::os::unix::net::UnixStream;
fn open() -> io::Result<Pipe> {
    for i in 0..10 {
        #[cfg(windows)]
        if let Ok(file) = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(format!(r"\\.\pipe\discord-ipc-{i}"))
        {
            return Ok(file);
        }
        #[cfg(not(windows))]
        {
            let base = std::env::var_os("XDG_RUNTIME_DIR")
                .map(std::path::PathBuf::from)
                .unwrap_or_else(std::env::temp_dir);
            for dir in ["", "app/com.discordapp.Discord", "snap.discord"] {
                if let Ok(socket) = Pipe::connect(base.join(dir).join(format!("discord-ipc-{i}"))) {
                    socket.set_read_timeout(Some(Duration::from_secs(5)))?;
                    socket.set_write_timeout(Some(Duration::from_secs(5)))?;
                    return Ok(socket);
                }
            }
        }
    }
    Err(io::ErrorKind::NotConnected.into())
}
fn send(pipe: &mut impl Write, op: u32, data: &Value) -> io::Result<()> {
    let bytes = data.to_string().into_bytes();
    let mut frame = Vec::with_capacity(8 + bytes.len());
    frame.extend(op.to_le_bytes());
    frame.extend((bytes.len() as u32).to_le_bytes());
    frame.extend(bytes);
    pipe.write_all(&frame)
}
fn exchange(pipe: &mut (impl Read + Write), op: u32, data: Value) -> io::Result<()> {
    send(pipe, op, &data)?;
    loop {
        let mut head = [0; 8];
        pipe.read_exact(&mut head)?;
        let code = u32::from_le_bytes(head[..4].try_into().unwrap());
        let size = u32::from_le_bytes(head[4..].try_into().unwrap());
        if size > 1024 * 1024 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let mut body = vec![0; size as usize];
        pipe.read_exact(&mut body)?;
        let reply: Value = serde_json::from_slice(&body)?;
        if code == 3 {
            send(pipe, 4, &reply)?;
            continue;
        }
        if code != 1 || reply["evt"] == "ERROR" {
            return Err(io::ErrorKind::InvalidData.into());
        }
        if (op == 0 && reply["evt"] == "READY") || (op == 1 && reply["nonce"] == data["nonce"]) {
            return Ok(());
        }
    }
}
fn time(t: f64) -> String {
    format!("{:02}:{:02}", t as u64 / 60, t as u64 % 60)
}
fn activity(t: &Track, playing: bool, pos: f64, duration: f64, now: u64) -> Value {
    let cut = |s: &str| s.chars().take(120).collect::<String>();
    let mut a = json!({"type":2,"details":cut(&t.title),"state":cut(&t.artist)});
    if playing {
        let start = now.saturating_sub((pos * 1000.) as u64);
        a["timestamps"] = json!({"start":start});
        if duration > pos {
            a["timestamps"]["end"] = json!(start + (duration * 1000.) as u64)
        }
    } else {
        a["state"] = json!(format!(
            "{} {} / {} · {}",
            tr("Пауза"),
            time(pos),
            time(duration),
            t.artist.chars().take(80).collect::<String>()
        ));
    }
    if let Some(url) = t.link() {
        a["details_url"] = json!(url);
        a["buttons"] = json!([{"label":tr("Открыть трек"),"url":url}]);
        let image = if t.image.starts_with("https://") {
            t.image.clone()
        } else if t.source == "yt" {
            format!("https://i.ytimg.com/vi/{}/hqdefault.jpg", t.safe_id())
        } else {
            String::new()
        };
        if !image.is_empty() {
            a["assets"] = json!({"large_image":image,"large_url":url,"large_text":cut(&format!("{} — {}",t.artist,t.title))})
        }
    }
    a
}
struct Worker {
    id: String,
    tx: mpsc::Sender<Value>,
    state: Arc<AtomicU8>,
}
impl Worker {
    fn new(id: String) -> Self {
        let (tx, rx) = mpsc::channel::<Value>();
        let state = Arc::new(AtomicU8::new(0));
        let worker = Self {
            id: id.clone(),
            tx,
            state: state.clone(),
        };
        std::thread::spawn(move || {
            let mut pipe = None;
            let mut last = Value::Null;
            let mut serial = 0u64;
            loop {
                let mut changed = true;
                match rx.recv_timeout(Duration::from_secs(15)) {
                    Ok(v) => last = v,
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    Err(_) => changed = false,
                }
                for v in rx.try_iter() {
                    last = v
                }
                if !changed && pipe.is_some() && serial % 4 != 0 {
                    serial += 1;
                    continue;
                }
                if pipe.is_none() {
                    let Ok(mut p) = open() else {
                        state.store(1, Ordering::Relaxed);
                        continue;
                    };
                    if exchange(&mut p, 0, json!({"v":1,"client_id":id})).is_err() {
                        state.store(2, Ordering::Relaxed);
                        continue;
                    }
                    pipe = Some(p)
                }
                serial += 1;
                let request = json!({"cmd":"SET_ACTIVITY","args":{"pid":std::process::id(),"activity":last},"nonce":serial.to_string()});
                if exchange(pipe.as_mut().unwrap(), 1, request).is_err() {
                    state.store(2, Ordering::Relaxed);
                    pipe = None
                } else {
                    state.store(3, Ordering::Relaxed)
                }
            }
        });
        worker
    }
}
#[derive(Default)]
pub struct Presence {
    worker: Option<Worker>,
    sent: Option<(String, bool, bool, Instant, f64)>,
}
impl Presence {
    pub fn status(&self) -> &'static str {
        match self
            .worker
            .as_ref()
            .map(|w| w.state.load(Ordering::Relaxed))
        {
            None => "Введите Application ID",
            Some(1) => "Ожидание Discord…",
            Some(2) => "Discord отклонил запрос. Проверьте ID.",
            Some(3) => "Discord подключён",
            _ => "Подключение…",
        }
    }
}
impl App {
    pub fn update_presence(&mut self) {
        let id = self.library.discord_id.trim();
        if !self.library.discord
            || !(17..=20).contains(&id.len())
            || !id.bytes().all(|b| b.is_ascii_digit())
        {
            self.presence = Presence::default();
            return;
        }
        if self.presence.worker.as_ref().is_none_or(|w| w.id != id) {
            self.presence.worker = Some(Worker::new(id.to_string()));
            self.presence.sent = None;
        }
        let active = self.deck.sink.is_some() || self.remote.is_some();
        let key = if active {
            self.current.key()
        } else {
            String::new()
        };
        let playing = self.playing();
        let pos = self.pos();
        let en = self.library.english;
        if self.studio {
            self.ctx.request_repaint_after(Duration::from_secs(1))
        }
        if let Some((k, play, lang, when, start)) = &self.presence.sent {
            let predicted = start
                + if *play {
                    when.elapsed().as_secs_f64()
                } else {
                    0.
                };
            if key == *k && playing == *play && en == *lang && (pos - predicted).abs() < 1.2 {
                return;
            }
        }
        let data = if active {
            activity(
                &self.current,
                playing,
                pos,
                self.deck.duration,
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_millis() as u64,
            )
        } else {
            Value::Null
        };
        let _ = self.presence.worker.as_ref().unwrap().tx.send(data);
        self.presence.sent = Some((key, playing, en, Instant::now(), pos));
    }
}
#[test]
fn discord_clock_and_private_files() {
    let mut t = Track {
        source: "yt".into(),
        id: "8qFiG1SjtgI".into(),
        ..Default::default()
    };
    let a = activity(&t, true, 53., 107., 100000);
    assert_eq!(a["timestamps"], json!({"start":47000,"end":154000}));
    assert_eq!(
        a["assets"]["large_url"],
        "https://music.youtube.com/watch?v=8qFiG1SjtgI"
    );
    t.source = "file".into();
    t.id = "private/path".into();
    t.image = t.id.clone();
    let a = activity(&t, false, 53., 107., 100000);
    assert!(
        !a.to_string().contains("private") && a["assets"].is_null() && a["timestamps"].is_null()
    );
    assert!(a["state"].as_str().unwrap().contains("00:53"));
}
