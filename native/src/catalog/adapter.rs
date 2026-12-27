use super::{media_command, Res, Track};
use crate::{child, lang::msg};
use serde_json::Value;
use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, Stdio},
};

pub(super) const NO_RESPONSE: &str = msg::ADAPTER_TIMEOUT;

pub(super) fn spawn(action: &str, stderr: Stdio) -> Res<Child> {
    child::spawn_piped(media_command().args(["native/media.mjs", action]), stderr)
        .map_err(|_| msg::ADAPTER_START_ERROR.into())
}

fn start(action: &str, data: Value, stderr: Stdio) -> Res<Child> {
    let mut child = spawn(action, stderr)?;
    let sent = child
        .stdin
        .take()
        .is_some_and(|mut stdin| stdin.write_all(data.to_string().as_bytes()).is_ok());
    if !sent {
        child::terminate(&mut child);
        return Err(NO_RESPONSE.into());
    }
    Ok(child)
}

pub(super) fn request(action: &str, data: Value) -> Res<Value> {
    let out = start(action, data, Stdio::piped())?
        .wait_with_output()
        .map_err(|_| NO_RESPONSE)?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        if err.contains("MODULE_NOT_FOUND") {
            return Err(msg::SEARCH_COMPONENTS_MISSING.into());
        }
        return Err(NO_RESPONSE.into());
    }
    parse_output(action, &out.stdout)
}

pub(super) fn parse_output(action: &str, output: &[u8]) -> Res<Value> {
    let last = output
        .rsplit(|b| *b == b'\n')
        .find(|row| !row.iter().all(u8::is_ascii_whitespace))
        .ok_or(NO_RESPONSE)?;
    parse_line(action, last)?.ok_or_else(|| NO_RESPONSE.into())
}

fn parse_line(action: &str, line: &[u8]) -> Res<Option<Value>> {
    let Ok(value) = serde_json::from_slice::<Value>(line) else {
        return Ok(None);
    };
    if let Some(code) = value["error"].as_str() {
        return Err(service_error(action, code).into());
    }
    Ok(Some(value))
}

fn service_error(action: &str, code: &str) -> &'static str {
    match action {
        _ if code != "unavailable" => explanation(code),
        "combined-live" | "resolve" => explanation(code),
        _ if action.starts_with("sc-") => msg::SOUNDCLOUD_UNAVAILABLE,
        "combined" | "bandcamp" => msg::CATALOG_UNAVAILABLE,
        _ => msg::YOUTUBE_TIMEOUT,
    }
}

pub(super) fn stream(action: &str, data: Value, partial: impl FnMut(Vec<Track>)) -> Res<Value> {
    let mut child = start(action, data, Stdio::null())?;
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
        let Some(mut value) = parse_line(action, &line)? else {
            continue;
        };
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
    let report = request("probe", Value::Null)?;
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
    #[ignore = "requires Node.js and installed adapters"]
    fn oversized_media_request() {
        let query = format!("spotify:track:{}\n\0", "т".repeat(50_000));
        let data = json!({"query": query});
        assert_eq!(request("spotify-track", data.clone()).unwrap(), json!([]));
        let rows = stream("spotify-track", data, |_| panic!()).unwrap();
        assert_eq!(rows, json!([]));
    }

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
            parse_output("youtube-lyrics", unavailable).unwrap_err(),
            msg::YOUTUBE_TIMEOUT
        );
        assert_eq!(parse_output("search", b"").unwrap_err(), NO_RESPONSE);
        assert_eq!(
            parse_output("search", b"[]\ninvalid").unwrap_err(),
            NO_RESPONSE
        );
    }
}
