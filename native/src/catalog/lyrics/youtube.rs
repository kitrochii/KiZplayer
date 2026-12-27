use crate::{
    catalog::{adapter::parse_output, media_command, Res},
    lang::msg,
};
use serde_json::Value;
use std::{
    io::{BufRead, BufReader, Read, Write},
    process::{Child, Stdio},
    sync::mpsc::{self, Receiver, Sender},
    time::Duration,
};

const ACTION: &str = "youtube-lyrics";
const NO_RESPONSE: &str = msg::ADAPTER_TIMEOUT;
const MAX_REPLY: u64 = 8 * 1024 * 1024;

struct Session {
    child: Child,
    input: Sender<Value>,
    output: Receiver<Res<Value>>,
}

fn exchange(input: &mut impl Write, output: &mut impl BufRead, value: &Value) -> Res<Value> {
    writeln!(input, "{value}").map_err(|_| NO_RESPONSE)?;
    let mut line = Vec::new();
    output
        .take(MAX_REPLY)
        .read_until(b'\n', &mut line)
        .map_err(|_| NO_RESPONSE)?;
    if !line.ends_with(b"\n") {
        return Err(NO_RESPONSE.into());
    }
    parse_output(ACTION, &line)
}

impl Session {
    fn start() -> Res<Self> {
        let mut child = media_command()
            .args(["native/media.mjs", ACTION])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| msg::ADAPTER_START_ERROR)?;
        let mut stdin = child.stdin.take().ok_or(NO_RESPONSE)?;
        let mut stdout = BufReader::new(child.stdout.take().ok_or(NO_RESPONSE)?);
        let (input, requests) = mpsc::channel();
        let (replies, output) = mpsc::channel();
        let session = Self {
            child,
            input,
            output,
        };
        std::thread::Builder::new()
            .spawn(move || {
                for request in requests {
                    let reply = exchange(&mut stdin, &mut stdout, &request);
                    let failed = reply.is_err();
                    if replies.send(reply).is_err() || failed {
                        break;
                    }
                }
            })
            .map_err(|_| msg::ADAPTER_START_ERROR)?;
        Ok(session)
    }

    fn send(&self, value: Value) -> Res<Value> {
        self.input.send(value).map_err(|_| NO_RESPONSE)?;
        self.output
            .recv_timeout(Duration::from_secs(30))
            .map_err(|_| NO_RESPONSE)?
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if self.child.kill().is_ok() {
            let _ = self.child.wait();
        } else {
            let _ = self.child.try_wait();
        }
    }
}

pub(super) fn requests() -> impl FnMut(Value) -> Res<Value> {
    let mut session = None;
    move |value| {
        let result = match session.get_or_insert_with(Session::start) {
            Ok(child) => child.send(value),
            Err(error) => return Err(error.clone()),
        };
        if let Err(error) = &result {
            session = Some(Err(error.clone()));
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    #[ignore = "requires Node.js and installed adapters"]
    fn youtube_lyrics_channel() {
        let session = Session::start().unwrap();
        assert_eq!(session.send(json!({"video":"invalid"})).unwrap(), json!({}));
        assert_eq!(session.send(json!({"query":""})).unwrap(), json!([]));
        assert_eq!(session.send(json!({"video":""})).unwrap(), json!({}));
    }

    #[test]
    fn replies_are_separated_and_broken_channels_fail() {
        let mut sent = Vec::new();
        let mut replies = &b"[]\n{\"source\":\"test\"}\n{}"[..];
        let query = json!({"query":"x\ny"});
        assert_eq!(
            exchange(&mut sent, &mut replies, &query).unwrap(),
            json!([])
        );
        assert_eq!(sent, b"{\"query\":\"x\\ny\"}\n");
        assert_eq!(
            exchange(&mut sent, &mut replies, &query).unwrap()["source"],
            "test"
        );
        assert_eq!(
            exchange(&mut sent, &mut replies, &query).unwrap_err(),
            NO_RESPONSE
        );
        assert!(exchange(&mut sent, &mut replies, &query).is_err());
        assert!(exchange(&mut &mut [][..], &mut &b"{}\n"[..], &query).is_err());
    }
}
