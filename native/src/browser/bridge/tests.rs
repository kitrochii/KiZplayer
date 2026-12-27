use super::*;
use serde_json::Value;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::thread;

const TARGET: &str = "https://www.youtube.com/watch?v=abcdefghijk";
const TIMEOUT: Duration = Duration::from_secs(3);

struct Session {
    host: String,
    path: String,
    commands: Option<Sender<Command>>,
    events: Receiver<State>,
}

impl Session {
    fn new() -> Self {
        let bridge = Bridge::bind(TARGET.into(), 8., 0.6).unwrap();
        let (commands, input) = mpsc::channel();
        let (tx, events) = mpsc::channel();
        let session = Self {
            host: bridge.host.clone(),
            path: bridge.path.clone(),
            commands: Some(commands),
            events,
        };
        thread::spawn(move || bridge.run(input, |event| tx.send(event).unwrap()));
        session
    }

    fn request(&self, method: &str, path: &str, host: &str, headers: &str, body: &str) -> String {
        let mut stream = TcpStream::connect_timeout(&self.host.parse().unwrap(), TIMEOUT).unwrap();
        stream.set_read_timeout(Some(TIMEOUT)).unwrap();
        let request = format!(
            "{method} {path} HTTP/1.1\r\nHost: {host}\r\n{headers}Content-Length: {}\r\n\r\n{body}",
            body.len()
        );
        stream.write_all(request.as_bytes()).unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).unwrap();
        response
    }

    fn post(&self, body: &str) -> Value {
        let response = self.request("POST", &self.path, &self.host, "x-kizplayer: 1\r\n", body);
        assert!(response.starts_with("HTTP/1.1 200"), "{response}");
        serde_json::from_str(response.split_once("\r\n\r\n").unwrap().1).unwrap()
    }

    fn event(&self) -> State {
        self.events.recv_timeout(TIMEOUT).unwrap()
    }

    fn assert_closed(&self) {
        assert!(matches!(
            self.events.recv_timeout(TIMEOUT),
            Err(RecvTimeoutError::Disconnected)
        ));
    }
}

#[test]
fn playback_lifecycle_and_coalesced_commands() {
    let s = Session::new();
    assert!(s.host.starts_with("127.0.0.1:"));
    let token = s.path.strip_prefix("/kizplayer/").unwrap();
    assert_eq!(token.len(), 48);
    assert!(token
        .bytes()
        .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));
    let page = s.request("GET", &s.path, &s.host, "", "");
    assert!(page.contains("meta name=kizplayer content=playback-v1"));
    assert!(page.contains(msg::BROWSER_EXTENSION_HINT));
    assert!(page.contains(english(msg::BROWSER_EXTENSION_HINT)));
    assert!(page.contains("Referrer-Policy: no-referrer"));
    assert!(page.contains("Cache-Control: no-store"));
    assert!(page.contains("frame-ancestors 'none'"));
    assert!(!page.contains(TARGET));
    assert_eq!(s.post(r#"{"status":"ready"}"#), json!({"target": TARGET}));
    assert_eq!(s.event().status, Playback::Ready);
    let input = s.commands.as_ref().unwrap();
    input.send(Command::Seek(10.)).unwrap();
    input.send(Command::Seek(14.)).unwrap();
    input.send(Command::Volume(0.42)).unwrap();
    let initial = json!({"play":true, "seek":14., "volume":0.42});
    assert_eq!(s.post(r#"{"status":"waiting"}"#), initial);
    assert_eq!(
        s.post(r#"{"status":"paused","duration":50,"extra":"private"}"#),
        initial
    );
    let state = s.event();
    assert_eq!(state.status, Playback::Paused);
    assert_eq!((state.pos, state.duration), (0., 50.));
    assert_eq!(s.post(r#"{"status":"playing","pos":14}"#), json!({}));
    assert_eq!(s.event().pos, 14.);
    input.send(Command::Play(false)).unwrap();
    assert_eq!(s.post(r#"{"status":"playing"}"#), json!({"play":false}));
    assert_eq!(s.event().status, Playback::Playing);
    assert_eq!(s.post(r#"{"status":"ended"}"#), json!({"stop":true}));
    assert_eq!(s.event().status, Playback::Ended);
    s.assert_closed();
}

#[test]
fn rejects_invalid_endpoints_headers_and_payloads() {
    let s = Session::new();
    let ready = r#"{"status":"ready"}"#;
    let key = "X-KiZplayer: 1\r\n";
    assert!(s
        .request("GET", "/kizplayer/wrong", &s.host, "", "")
        .starts_with("HTTP/1.1 404"));
    for (path, host, headers) in [
        (s.path.as_str(), s.host.as_str(), ""),
        ("/kizplayer/wrong", &s.host, key),
        (&s.path, "invalid.test", key),
        (&s.path, &s.host, "Host: invalid.test\r\nX-KiZplayer: 1\r\n"),
        (&s.path, &s.host, "X-KiZplayer: 1\r\nX-KiZplayer: 1\r\n"),
    ] {
        let response = s.request("POST", path, host, headers, ready);
        assert!(response.starts_with("HTTP/1.1 403"), "{response}");
        assert!(!response.contains(TARGET));
    }
    for (headers, body) in [
        ("Content-Length: 1\r\nX-KiZplayer: 1\r\n", ready),
        ("Transfer-Encoding: chunked\r\nX-KiZplayer: 1\r\n", ready),
        (key, ""),
        (key, &"a".repeat(MAX_BODY + 1)),
        (key, r#"{"status":"unknown"}"#),
        (key, r#"{"status":"playing","pos":1e999}"#),
        (key, r#"{"status":"playing","pos":-1}"#),
        (key, r#"{"status":"playing","duration":604801}"#),
    ] {
        let response = s.request("POST", &s.path, &s.host, headers, body);
        assert!(response.starts_with("HTTP/1.1 400"), "{response}");
    }
    assert_eq!(s.post(r#"{"status":"error"}"#), json!({"stop":true}));
    assert_eq!(s.event().status, Playback::Error);
    s.assert_closed();
}

#[test]
fn dropping_player_stops_even_a_waiting_tab() {
    let mut s = Session::new();
    drop(s.commands.take());
    assert_eq!(s.post(r#"{"status":"waiting"}"#), json!({"stop":true}));
    s.assert_closed();
}

#[test]
fn unfinished_request_cannot_extend_the_session() {
    let mut bridge = Bridge::bind(TARGET.into(), 0., 1.).unwrap();
    let mut client = TcpStream::connect(&bridge.host).unwrap();
    client.write_all(b"POST /").unwrap();
    let (_commands, input) = mpsc::channel();
    let (closed, done) = mpsc::channel();
    bridge.deadline = Instant::now() + Duration::from_millis(100);
    thread::spawn(move || {
        bridge.run(input, |_| panic!("unexpected event"));
        closed.send(()).unwrap();
    });
    done.recv_timeout(TIMEOUT).unwrap();
}
