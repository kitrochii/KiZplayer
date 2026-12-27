use super::{music_command, root, Res, Track};
use crate::lang::msg;
use serde_json::Value;
use std::{
    io::{BufRead, BufReader},
    process::{Command, Stdio},
};

const LAUNCH_ERROR: &str = msg::ADAPTER_START_ERROR;
const NO_RESPONSE: &str = msg::ADAPTER_TIMEOUT;

pub(super) fn command() -> Command {
    let mut command = music_command();
    command
        .args(["-B", "-X", "utf8"])
        .arg(root().join("native/youtube.py"));
    command
}

pub(super) fn request(args: &[&str]) -> Res<Value> {
    let action = *args.first().ok_or(NO_RESPONSE)?;
    if action == "resolve" {
        return stream(args, |_| {});
    }
    let out = command().args(args).output().map_err(|_| LAUNCH_ERROR)?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        if err.contains("ModuleNotFoundError") || err.contains("ImportError") {
            return Err(msg::SEARCH_COMPONENTS_MISSING.into());
        }
        return Err(NO_RESPONSE.into());
    }
    parse_output(action, &out.stdout)
}

fn parse_output(action: &str, output: &[u8]) -> Res<Value> {
    let last = output
        .rsplit(|b| *b == b'\n')
        .find(|row| !row.iter().all(u8::is_ascii_whitespace))
        .ok_or(NO_RESPONSE)?;
    let value: Value = serde_json::from_slice(last).map_err(|_| NO_RESPONSE)?;
    let Some(code) = value["error"].as_str() else {
        return Ok(value);
    };
    Err(service_error(action, code).into())
}

fn service_error(action: &str, code: &str) -> &'static str {
    match action {
        _ if code != "unavailable" => explanation(code),
        "combined-live" | "resolve" => explanation(code),
        "lyrics" | "lyric-search" => msg::LRCLIB_ERROR,
        _ if action.starts_with("sc-") => msg::SOUNDCLOUD_UNAVAILABLE,
        "combined" | "bandcamp" => msg::CATALOG_UNAVAILABLE,
        _ => msg::YOUTUBE_TIMEOUT,
    }
}

pub(super) fn stream(args: &[&str], partial: impl FnMut(Vec<Track>)) -> Res<Value> {
    let action = *args.first().ok_or(NO_RESPONSE)?;
    let mut child = command()
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| LAUNCH_ERROR)?;
    let reader = BufReader::new(child.stdout.take().unwrap());
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    read_stream(action, reader, partial)
}

fn read_stream(
    action: &str,
    mut reader: impl BufRead,
    mut partial: impl FnMut(Vec<Track>),
) -> Res<Value> {
    let mut line = Vec::new();
    loop {
        line.clear();
        if reader
            .read_until(b'\n', &mut line)
            .map_err(|_| NO_RESPONSE)?
            == 0
        {
            return Err(NO_RESPONSE.into());
        }
        let Ok(mut value) = serde_json::from_slice::<Value>(&line) else {
            continue;
        };
        if let Some(code) = value["error"].as_str() {
            return Err(service_error(action, code).into());
        }
        if let Some(rows) = value.get_mut("partial") {
            if let Ok(rows) = serde_json::from_value(rows.take()) {
                partial(rows);
            }
        } else if value.is_string() || value.is_array() {
            return Ok(value);
        }
    }
}

fn explanation(code: &str) -> &'static str {
    match code {
        "OK" => "OK",
        "direct" => msg::DIRECT,
        "system" => msg::SYSTEM_NETWORK,
        "manual-proxy" => msg::PLAYER_PROXY,
        "system-proxy" => msg::SYSTEM_PROXY_DETECTED,
        "login" => msg::YOUTUBE_LOGIN_REQUIRED,
        "tls" => msg::TLS_ERROR,
        "tls-reset" => msg::TLS_DISCONNECTED,
        "tls-protocol" => msg::TLS_PROTOCOL,
        "tls-host" => msg::TLS_HOST,
        "tls-date" => msg::TLS_EXPIRED,
        "tls-trust" => msg::TLS_INVALID,
        "dns" => msg::DNS_ERROR,
        "proxy" => msg::PROXY_ERROR,
        "timeout" => msg::TIMEOUT,
        "403" => msg::FORBIDDEN,
        "429" => msg::RATE_LIMITED,
        "disk" => msg::CACHE_ACCESS_ERROR,
        "ffmpeg" => msg::AUDIO_PROCESSING_ERROR,
        "empty" => msg::NO_RESULTS,
        "missing" => msg::COMPONENT_ERROR,
        _ => msg::TRACK_UNAVAILABLE,
    }
}

pub fn probe() -> Res<Vec<(String, String)>> {
    let report = request(&["probe", "test"])?;
    Ok(report
        .as_object()
        .ok_or(msg::CATALOG_UNAVAILABLE)?
        .iter()
        .map(|(name, code)| {
            (
                match name.split_once(':') {
                    Some(("search", service)) => {
                        format!("{} · {service}", crate::lang::tr(msg::SEARCH))
                    }
                    Some(("audio", service)) => {
                        format!("{} · {service}", crate::lang::tr(msg::AUDIO))
                    }
                    _ => name.clone(),
                },
                explanation(code.as_str().unwrap_or_default()).to_string(),
            )
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn stream_yields_partial_tracks_before_final_list() {
        let input = br#"diagnostic
{"partial":[{"id":"one","source":"sc"}]}
{"partial":false}
[{"id":"two","source":"yt"}]
{"error":"late"}
"#;
        let mut early = Vec::new();
        let result = read_stream("combined-live", &input[..], |rows| early.extend(rows)).unwrap();
        assert_eq!(early.len(), 1);
        assert_eq!(early[0].key(), "sc:one");
        assert_eq!(result, json!([{"id":"two","source":"yt"}]));
    }

    #[test]
    fn stream_handles_resolved_path_failure_and_missing_result() {
        let read = |input: &str| read_stream("resolve", input.as_bytes(), |_| panic!());
        assert_eq!(read(r#""song.m4a""#).unwrap(), "song.m4a");
        assert_eq!(
            read(r#"{"error":"disk"}"#).unwrap_err(),
            explanation("disk")
        );
        assert_eq!(read("diagnostic\n").unwrap_err(), NO_RESPONSE);
    }

    #[test]
    fn streaming_search_keeps_the_selected_catalog_error() {
        let input = br#"{"error":"unavailable"}"#;
        for action in ["sc-search", "search", "bandcamp"] {
            let result = read_stream(action, &input[..], |_| panic!());
            assert_eq!(result, parse_output(action, input));
        }
    }

    #[test]
    fn output_uses_final_json_line_and_service_error() {
        let output = b"diagnostic\r\n[]\r\n\r\n";
        assert_eq!(parse_output("search", output).unwrap(), json!([]));
        let unavailable = br#"{"error":"unavailable"}"#;
        assert_eq!(
            parse_output("lyrics", unavailable).unwrap_err(),
            msg::LRCLIB_ERROR
        );
        assert_eq!(parse_output("search", b"").unwrap_err(), NO_RESPONSE);
    }
}
