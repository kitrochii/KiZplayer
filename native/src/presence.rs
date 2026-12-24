//! Discord desktop IPC. Only the worker touches the pipe; no audio or local paths are sent.
use crate::{app::App, catalog::Track, lang::tr};
use serde_json::{json, Value};
const PROJECT: &str = "https://github.com/kitrochii/KiZplayer";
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
                    socket.set_write_timeout(Some(Duration::from_secs(2)))?;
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
// A synchronous Windows pipe has no read timeout. Only read bytes already
// buffered, with one deadline for the entire reply (including ping frames).
fn receive(pipe: &mut Pipe, mut buf: &mut [u8], deadline: Instant) -> io::Result<()> {
    while !buf.is_empty() {
        if Instant::now() >= deadline {
            return Err(io::ErrorKind::TimedOut.into());
        }
        #[cfg(windows)]
        let len = {
            use std::{os::windows::io::AsRawHandle, ptr::null_mut};
            use windows_sys::Win32::System::Pipes::PeekNamedPipe;
            let mut available = 0;
            // The worker exclusively owns the handle and the output buffer.
            if unsafe {
                PeekNamedPipe(
                    pipe.as_raw_handle(),
                    null_mut(),
                    0,
                    null_mut(),
                    &mut available,
                    null_mut(),
                )
            } == 0
            {
                return Err(io::Error::last_os_error());
            }
            if available == 0 {
                std::thread::sleep(Duration::from_millis(10));
                continue;
            }
            buf.len().min(available as usize)
        };
        #[cfg(not(windows))]
        let len = {
            pipe.set_read_timeout(Some(deadline.saturating_duration_since(Instant::now())))?;
            buf.len()
        };
        let n = pipe.read(&mut buf[..len])?;
        if n == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        buf = &mut buf[n..];
    }
    Ok(())
}
fn exchange(pipe: &mut Pipe, op: u32, data: Value) -> io::Result<()> {
    send(pipe, op, &data)?;
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        let mut head = [0; 8];
        receive(pipe, &mut head, deadline)?;
        let code = u32::from_le_bytes(head[..4].try_into().unwrap());
        let size = u32::from_le_bytes(head[4..].try_into().unwrap());
        if size > 1024 * 1024 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let mut body = vec![0; size as usize];
        receive(pipe, &mut body, deadline)?;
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
        a["buttons"] = json!([{"label":tr("Открыть трек"),"url":url},{"label":tr("KiZplayer на GitHub"),"url":PROJECT}]);
        let image = if t.image.starts_with("https://")
            && !t.image.contains("/images/default_avatar")
            && t.image.len() <= 256
        {
            t.image.clone()
        } else if t.source == "yt" {
            format!("https://i.ytimg.com/vi/{}/hqdefault.jpg", t.safe_id())
        } else {
            String::new()
        };
        if !image.is_empty() {
            a["assets"] = json!({"large_image":image,"large_url":PROJECT,"large_text":"github.com/kitrochii/KiZplayer"})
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
        Self::connect(id, open)
    }
    fn connect(id: String, open: impl Fn() -> io::Result<Pipe> + Send + 'static) -> Self {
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
            let mut delay = Duration::from_secs(60);
            loop {
                match rx.recv_timeout(delay) {
                    Ok(v) => last = v,
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    Err(_) => (),
                }
                // Coalesce a burst of slider events, keeping the last position.
                if !last.is_null() && pipe.is_some() {
                    std::thread::sleep(Duration::from_millis(100));
                    for v in rx.try_iter() {
                        last = v;
                    }
                }
                // A local track change normally opens the new decoder within
                // one frame. Avoid spending two Discord updates on clear + set.
                if last.is_null() && pipe.is_some() {
                    match rx.recv_timeout(Duration::from_millis(300)) {
                        Ok(v) => last = v,
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                        Err(_) => (),
                    }
                }
                delay = Duration::from_secs(3);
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
                // Handshake or reconnect may have taken longer than a skip.
                for v in rx.try_iter() {
                    last = v
                }
                serial += 1;
                let request = json!({"cmd":"SET_ACTIVITY","args":{"pid":std::process::id(),"activity":last},"nonce":serial.to_string()});
                if exchange(pipe.as_mut().unwrap(), 1, request).is_err() {
                    state.store(2, Ordering::Relaxed);
                    pipe = None;
                    delay = Duration::from_secs(1);
                } else {
                    delay = Duration::from_secs(60);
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
    duration: u64,
    paused: Option<(String, Instant)>,
    artwork: Option<(String, mpsc::Receiver<Option<String>>)>,
    image: Option<String>,
}
impl Presence {
    pub fn cover_ready(&mut self, t: &Track) {
        if matches!(t.source.as_str(), "sc" | "sp") {
            self.artwork = None;
        }
    }
    fn pause_remaining(&mut self, key: &str, playing: bool, now: Instant) -> Option<Duration> {
        if key.is_empty() || playing {
            self.paused = None;
            return None;
        }
        if self.paused.as_ref().is_none_or(|(k, _)| k != key) {
            self.paused = Some((key.into(), now));
        }
        Some(
            Duration::from_secs(300)
                .saturating_sub(now.duration_since(self.paused.as_ref().unwrap().1)),
        )
    }

    fn resolve_image(&mut self, track: &Track, key: &str, ctx: &eframe::egui::Context) {
        if !matches!(track.source.as_str(), "sc" | "sp") {
            self.artwork = None;
            self.image = None;
            return;
        }
        if self.artwork.as_ref().is_none_or(|(k, _)| k != key) {
            let (tx, rx) = mpsc::channel();
            self.artwork = Some((key.into(), rx));
            self.image = None;
            let t = track.clone();
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                let _ = tx.send(crate::catalog::public_artwork(&t));
                ctx.request_repaint();
            });
        }
        if let Some(Ok(Some(url))) = self.artwork.as_ref().map(|(_, rx)| rx.try_recv()) {
            if url != track.image {
                self.image = Some(url);
                self.invalidate();
            }
        }
    }
    pub fn invalidate(&mut self) {
        self.sent = None;
    }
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
        let active = self.deck.active();
        let mut key = if active {
            self.current.key()
        } else {
            String::new()
        };
        let playing = self.playing();
        if let Some(left) = self.presence.pause_remaining(&key, playing, Instant::now()) {
            if left.is_zero() {
                key.clear();
            } else {
                self.ctx.request_repaint_after(left);
            }
        }
        let visible = !key.is_empty();
        if visible {
            self.presence.resolve_image(&self.current, &key, &self.ctx);
        }
        let pos = if visible { self.pos() } else { 0. };
        let duration = if visible {
            self.deck.duration.round() as u64
        } else {
            0
        };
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
            if key == *k
                && playing == *play
                && en == *lang
                && duration == self.presence.duration
                && (pos - predicted).abs() < if playing { 1.0 } else { 0.01 }
            {
                return;
            }
        }
        let data = if visible {
            let mut track = self.current.clone();
            if let Some(url) = &self.presence.image {
                track.image.clone_from(url);
            }
            activity(
                &track,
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
        self.presence.duration = duration;
    }
}
#[test]
fn continuous_pause_expires_even_after_a_seek() {
    let mut p = Presence::default();
    let now = Instant::now();
    let at = |s| now + Duration::from_secs(s);
    assert_eq!(
        p.pause_remaining("a", false, now),
        Some(Duration::from_secs(300))
    );
    p.invalidate();
    assert_eq!(
        p.pause_remaining("a", false, at(299)),
        Some(Duration::from_secs(1))
    );
    assert_eq!(p.pause_remaining("a", false, at(300)), Some(Duration::ZERO));
    assert_eq!(p.pause_remaining("a", true, at(301)), None);
    assert_eq!(
        p.pause_remaining("a", false, at(310)),
        Some(Duration::from_secs(300))
    );
    assert_eq!(
        p.pause_remaining("b", false, at(320)),
        Some(Duration::from_secs(300))
    );
}
#[test]
fn discord_clock_and_private_files() {
    let mut t = Track {
        source: "yt".into(),
        id: "8qFiG1SjtgI".into(),
        artist: "greyrock".into(),
        title: "фобии".into(),
        ..Default::default()
    };
    let a = activity(&t, true, 53., 107., 100000);
    assert_eq!(a["assets"]["large_text"], "github.com/kitrochii/KiZplayer");
    assert_eq!(a["assets"]["large_url"], PROJECT);
    assert_eq!(a["buttons"][1]["url"], PROJECT);
    crate::lang::set(true);
    let english = activity(&t, false, 53., 107., 100000);
    crate::lang::set(false);
    assert_eq!(english["buttons"][0]["label"], "Open track");
    assert_eq!(english["buttons"][1]["label"], "KiZplayer on GitHub");
    assert!(english["state"].as_str().unwrap().starts_with("Paused "));
    assert_eq!(
        activity(&t, true, 53., 107., 100000)["buttons"][1]["label"],
        "KiZplayer на GitHub"
    );
    assert_eq!(a["timestamps"], json!({"start":47000,"end":154000}));
    assert_eq!(
        a["details_url"],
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

#[cfg(all(test, windows))]
fn test_pair(index: usize) -> (Pipe, Pipe) {
    use std::os::windows::io::FromRawHandle;
    use windows_sys::Win32::{
        Foundation::INVALID_HANDLE_VALUE,
        Storage::FileSystem::PIPE_ACCESS_DUPLEX,
        System::Pipes::{CreateNamedPipeW, PIPE_REJECT_REMOTE_CLIENTS},
    };
    let name = format!(r"\\.\pipe\kizplayer-test-{}-{index}", std::process::id());
    let wide: Vec<_> = name.encode_utf16().chain([0]).collect();
    // Unique local test endpoint, owned by the returned File.
    let handle = unsafe {
        CreateNamedPipeW(
            wide.as_ptr(),
            PIPE_ACCESS_DUPLEX,
            PIPE_REJECT_REMOTE_CLIENTS,
            1,
            4096,
            4096,
            0,
            std::ptr::null(),
        )
    };
    assert_ne!(handle, INVALID_HANDLE_VALUE);
    let server = unsafe { Pipe::from_raw_handle(handle) };
    let client = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(name)
        .unwrap();
    (server, client)
}

#[test]
fn stalled_discord_reconnects_with_latest_pause() {
    fn read(p: &mut Pipe) -> Value {
        let until = Instant::now() + Duration::from_secs(6);
        let mut header = [0; 8];
        receive(p, &mut header, until).unwrap();
        let mut body = vec![0; u32::from_le_bytes(header[4..].try_into().unwrap()) as usize];
        receive(p, &mut body, until).unwrap();
        serde_json::from_slice(&body).unwrap()
    }
    let (tx, rx) = mpsc::channel();
    let worker = Worker::connect("123".into(), move || {
        rx.recv().map_err(|_| io::ErrorKind::NotConnected.into())
    });
    let connect = |_index| {
        #[cfg(windows)]
        let (mut server, client) = test_pair(_index);
        #[cfg(not(windows))]
        let (mut server, client) = Pipe::pair().unwrap();
        tx.send(client).unwrap();
        assert_eq!(read(&mut server)["client_id"], "123");
        send(&mut server, 1, &json!({"evt":"READY"})).unwrap();
        server
    };
    worker.tx.send(json!({"details":"first"})).unwrap();
    let mut stalled = connect(0);
    assert_eq!(read(&mut stalled)["args"]["activity"]["details"], "first");
    // Keep the first pipe open without acknowledging SET_ACTIVITY.
    worker.tx.send(json!({"details":"second"})).unwrap();
    let paused = activity(
        &Track {
            title: "second".into(),
            ..Default::default()
        },
        false,
        12.,
        100.,
        123000,
    );
    worker.tx.send(paused.clone()).unwrap();
    let mut next = connect(1);
    let request = read(&mut next);
    assert_eq!(request["args"]["activity"], paused);
    send(&mut next, 1, &json!({"nonce":request["nonce"]})).unwrap();
    worker.tx.send(json!({"details":"third"})).unwrap();
    assert_eq!(read(&mut next)["args"]["activity"]["details"], "third");
}
