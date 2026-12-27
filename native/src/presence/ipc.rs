use crate::lang::msg;
use serde_json::{json, Value};
use std::{
    io::{self, Read, Write},
    sync::{
        atomic::{AtomicU8, Ordering},
        mpsc, Arc,
    },
    time::{Duration, Instant},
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

// На Windows читаем только готовые байты, соблюдая общий тайм-аут ответа с учётом пингов.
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

pub(super) struct Worker {
    pub(super) id: String,
    tx: mpsc::Sender<Value>,
    state: Arc<AtomicU8>,
}

impl Worker {
    pub(super) fn new(id: String) -> Self {
        Self::connect(id, open)
    }

    pub(super) fn publish(&self, activity: Value) {
        let _ = self.tx.send(activity);
    }

    pub(super) fn status(&self) -> &'static str {
        match self.state.load(Ordering::Relaxed) {
            1 => msg::DISCORD_WAITING,
            2 => msg::DISCORD_REJECTED,
            3 => msg::DISCORD_CONNECTED,
            _ => msg::CONNECTING,
        }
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
                if !last.is_null() && pipe.is_some() {
                    std::thread::sleep(Duration::from_millis(100));
                    for v in rx.try_iter() {
                        last = v;
                    }
                }
                // При смене трека даём декодеру время открыться, чтобы не отправлять пустой статус.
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
                for v in rx.try_iter() {
                    last = v
                }
                serial += 1;
                let request = json!({
                    "cmd": "SET_ACTIVITY",
                    "args": {"pid": std::process::id(), "activity": last},
                    "nonce": serial.to_string()
                });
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{catalog::Track, presence::activity::Playback};

    #[cfg(windows)]
    fn test_pair(index: usize) -> (Pipe, Pipe) {
        use std::os::windows::io::FromRawHandle;
        use windows_sys::Win32::{
            Foundation::INVALID_HANDLE_VALUE,
            Storage::FileSystem::PIPE_ACCESS_DUPLEX,
            System::Pipes::{CreateNamedPipeW, PIPE_REJECT_REMOTE_CLIENTS},
        };
        let name = format!(r"\\.\pipe\kizplayer-test-{}-{index}", std::process::id());
        let wide: Vec<_> = name.encode_utf16().chain([0]).collect();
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
        worker.tx.send(json!({"details":"second"})).unwrap();
        let paused = Playback::new("second".into(), false, false, 12., 100.).payload(
            &Track {
                title: "second".into(),
                ..Default::default()
            },
            None,
        );
        worker.tx.send(paused.clone()).unwrap();
        let mut next = connect(1);
        let request = read(&mut next);
        assert_eq!(request["args"]["activity"], paused);
        send(&mut next, 1, &json!({"nonce":request["nonce"]})).unwrap();
        worker.tx.send(json!({"details":"third"})).unwrap();
        assert_eq!(read(&mut next)["args"]["activity"]["details"], "third");
    }
}
