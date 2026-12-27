use mio::{net::TcpListener, Events, Interest, Poll, Token};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    io::{self, Read, Write},
    net::{Ipv4Addr, TcpStream},
    sync::mpsc::{Receiver, TryRecvError},
    time::{Duration, Instant},
};
use subtle::ConstantTimeEq;

#[cfg(test)]
mod tests;

const PAGE: &str = r#"<!doctype html><meta charset=utf-8><title>KiZplayer</title>
<meta name=kizplayer content=playback-v1><h2>KiZplayer</h2>
<p>Если вкладка не переключилась, включите расширение KiZplayer и повторите запуск из плеера.</p>
<p>If this tab stays open, enable the KiZplayer extension and retry from the player.</p>"#;
const MAX_HEADERS: usize = 8192;
const MAX_BODY: usize = 256;
const IO_TIMEOUT: Duration = Duration::from_secs(1);
const BAD_REQUEST: &str = "400 Bad Request";
const OK: &str = "200 OK";

pub(super) enum Command {
    Play(bool),
    Seek(f64),
    Volume(f32),
}

#[derive(Default, Serialize)]
struct Pending {
    #[serde(skip_serializing_if = "Option::is_none")]
    play: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    seek: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    volume: Option<f32>,
}

#[derive(Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(super) enum Playback {
    Ready,
    Waiting,
    Playing,
    Paused,
    Ended,
    Error,
}

#[derive(Debug, Deserialize)]
pub(super) struct State {
    pub status: Playback,
    #[serde(default)]
    pub pos: f64,
    #[serde(default)]
    pub duration: f64,
}

enum Request {
    Page,
    Update(State),
}

pub(super) struct Bridge {
    listener: TcpListener,
    poll: Poll,
    host: String,
    path: String,
    target: String,
    pending: Pending,
    deadline: Instant,
    stopping: bool,
}

impl Bridge {
    pub fn bind(target: String, pos: f64, volume: f32) -> io::Result<Self> {
        let mut listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0).into())?;
        let poll = Poll::new()?;
        poll.registry()
            .register(&mut listener, Token(0), Interest::READABLE)?;
        let mut token = [0; 24];
        getrandom::fill(&mut token).map_err(io::Error::other)?;
        Ok(Self {
            host: listener.local_addr()?.to_string(),
            listener,
            poll,
            path: format!("/kizplayer/{}", hex::encode(token)),
            target,
            pending: Pending {
                play: Some(true),
                seek: Some(pos),
                volume: Some(volume),
            },
            deadline: Instant::now() + Duration::from_secs(35),
            stopping: false,
        })
    }

    pub fn endpoint(&self) -> String {
        format!("http://{}{}", self.host, self.path)
    }

    fn commands(&mut self, input: &Receiver<Command>) {
        while !self.stopping {
            match input.try_recv() {
                Ok(Command::Play(play)) => self.pending.play = Some(play),
                Ok(Command::Seek(pos)) => self.pending.seek = Some(pos),
                Ok(Command::Volume(volume)) => self.pending.volume = Some(volume),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.stopping = true;
                    self.deadline = self.deadline.min(Instant::now() + Duration::from_secs(2));
                }
            }
        }
    }

    pub fn run(mut self, input: Receiver<Command>, mut publish: impl FnMut(State)) {
        let mut events = Events::with_capacity(2);
        while Instant::now() < self.deadline {
            self.commands(&input);
            let mut stream = match self.listener.accept() {
                Ok((stream, _)) => TcpStream::from(stream),
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                    let wait = self
                        .deadline
                        .saturating_duration_since(Instant::now())
                        .min(Duration::from_secs(1));
                    if let Err(e) = self.poll.poll(&mut events, Some(wait)) {
                        if e.kind() != io::ErrorKind::Interrupted {
                            break;
                        }
                    }
                    continue;
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(_) => break,
            };
            if stream.set_nonblocking(false).is_err()
                || stream.set_write_timeout(Some(IO_TIMEOUT)).is_err()
            {
                continue;
            }
            let state = match self.read(&mut stream) {
                Ok(Request::Page) => {
                    let _ = reply(&mut stream, OK, "text/html; charset=utf-8", PAGE);
                    continue;
                }
                Err(code) => {
                    let _ = reply(&mut stream, code, "application/json", "{}");
                    continue;
                }
                Ok(Request::Update(state)) => state,
            };
            self.commands(&input);
            if self.stopping || matches!(state.status, Playback::Ended | Playback::Error) {
                let _ = send(&mut stream, &json!({"stop": true}));
                if !self.stopping {
                    publish(state);
                }
                break;
            }
            if state.status == Playback::Ready {
                let _ = send(&mut stream, &json!({"target": self.target}));
            } else {
                let delivered = send(&mut stream, &self.pending).is_ok();
                // Пока вкладка ждёт загрузки, расширение ещё не применяет команды.
                if state.status == Playback::Waiting {
                    continue;
                }
                if delivered {
                    self.pending = Pending::default();
                }
                self.deadline = Instant::now() + Duration::from_secs(15);
            }
            publish(state);
        }
    }

    fn read(&self, stream: &mut TcpStream) -> Result<Request, &'static str> {
        let deadline = self.deadline.min(Instant::now() + IO_TIMEOUT);
        let mut read = |buf: &mut [u8]| {
            let timeout = deadline.saturating_duration_since(Instant::now());
            stream
                .set_read_timeout(Some(timeout))
                .map_err(|_| BAD_REQUEST)?;
            match stream.read(buf) {
                Ok(0) | Err(_) => Err(BAD_REQUEST),
                Ok(n) => Ok(n),
            }
        };
        let mut buf = [0; MAX_HEADERS + MAX_BODY];
        let mut size = 0;
        let (start, end) = loop {
            if size == MAX_HEADERS {
                return Err(BAD_REQUEST);
            }
            size += read(&mut buf[size..MAX_HEADERS])?;
            let mut headers = [httparse::EMPTY_HEADER; 64];
            let mut req = httparse::Request::new(&mut headers);
            let httparse::Status::Complete(start) =
                req.parse(&buf[..size]).map_err(|_| BAD_REQUEST)?
            else {
                continue;
            };
            let header = |name: &str| {
                let mut values = req
                    .headers
                    .iter()
                    .filter(|h| h.name.eq_ignore_ascii_case(name));
                let first = values.next()?;
                values.next().is_none().then_some(first.value)
            };
            let valid = header("Host") == Some(self.host.as_bytes())
                && bool::from(
                    self.path
                        .as_bytes()
                        .ct_eq(req.path.unwrap_or_default().as_bytes()),
                );
            if req.method == Some("GET") {
                return valid.then_some(Request::Page).ok_or("404 Not Found");
            }
            if !valid || req.method != Some("POST") || header("X-KiZplayer") != Some(b"1") {
                return Err("403 Forbidden");
            }
            if req
                .headers
                .iter()
                .any(|h| h.name.eq_ignore_ascii_case("Transfer-Encoding"))
            {
                return Err(BAD_REQUEST);
            }
            let length = header("Content-Length")
                .and_then(|v| std::str::from_utf8(v).ok())
                .and_then(|v| v.parse::<usize>().ok())
                .filter(|n| (1..=MAX_BODY).contains(n))
                .ok_or(BAD_REQUEST)?;
            break (start, start + length);
        };
        while size < end {
            size += read(&mut buf[size..end])?;
        }
        let state: State = serde_json::from_slice(&buf[start..end]).map_err(|_| BAD_REQUEST)?;
        if [state.pos, state.duration]
            .iter()
            .all(|v| (0.0..=604800.).contains(v))
        {
            Ok(Request::Update(state))
        } else {
            Err(BAD_REQUEST)
        }
    }
}

fn send(stream: &mut TcpStream, data: &impl Serialize) -> io::Result<()> {
    reply(
        stream,
        OK,
        "application/json",
        &serde_json::to_string(data)?,
    )
}

fn reply(stream: &mut TcpStream, status: &str, mime: &str, body: &str) -> io::Result<()> {
    let response = format!(
        "HTTP/1.1 {status}\r\nConnection: close\r\nContent-Type: {mime}\r\nContent-Length: {}\r\n\
         Cache-Control: no-store\r\nReferrer-Policy: no-referrer\r\n\
         Content-Security-Policy: default-src 'none'; frame-ancestors 'none'\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(response.as_bytes())
}
