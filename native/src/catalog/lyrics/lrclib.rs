use super::matching::{clean_title, compact, Matcher};
use super::{LyricChoice, Res};
use crate::{
    catalog::http::{https_get, response_bytes},
    lang::msg,
};
use ring::digest::{digest, SHA256};
use serde_json::{json, Value};
use std::{error::Error as _, io, time::Duration};

const LIMIT: u64 = 8 * 1024 * 1024;
const API: &str = "https://lrclib.net/api/search";

#[derive(Default, Debug, Clone)]
pub(super) struct Row {
    pub title: String,
    pub artist: String,
    pub duration: f64,
    pub lrc: String,
    pub text: String,
}

fn request(title: &str, artist: &str, broad: bool) -> Res<ureq::Request> {
    let get = https_get(API)
        .map_err(|code| {
            if code == "proxy" {
                msg::PROXY_ERROR
            } else {
                msg::LRCLIB_ERROR
            }
        })?
        .timeout(Duration::from_secs(11));
    if broad {
        return Ok(get.query("q", format!("{artist} {title}").trim()));
    }
    let get = get.query("track_name", title);
    Ok(if artist.is_empty() {
        get
    } else {
        get.query("artist_name", artist)
    })
}

fn failure(error: ureq::Error) -> &'static str {
    match error {
        ureq::Error::Status(403, _) => msg::FORBIDDEN,
        ureq::Error::Status(429, _) => msg::RATE_LIMITED,
        ureq::Error::Transport(e) => match e.kind() {
            ureq::ErrorKind::Dns => msg::DNS_ERROR,
            ureq::ErrorKind::InvalidProxyUrl
            | ureq::ErrorKind::ProxyConnect
            | ureq::ErrorKind::ProxyUnauthorized => msg::PROXY_ERROR,
            _ if e
                .source()
                .and_then(|source| source.downcast_ref::<io::Error>())
                .is_some_and(|err| err.kind() == io::ErrorKind::TimedOut) =>
            {
                msg::TIMEOUT
            }
            _ => msg::LRCLIB_ERROR,
        },
        _ => msg::LRCLIB_ERROR,
    }
}

pub(super) fn search(title: &str, artist: &str, broad: bool) -> Res<Vec<Row>> {
    decode(request(title, artist, broad)?.call().map_err(failure)?)
}

fn field(value: &mut Value) -> String {
    match value.take() {
        Value::String(s) if !s.trim().is_empty() => s,
        _ => String::new(),
    }
}

fn decode(response: ureq::Response) -> Res<Vec<Row>> {
    let bytes = response_bytes(response, LIMIT).map_err(|_| msg::LRCLIB_ERROR)?;
    let data: Vec<Value> = serde_json::from_slice(&bytes).map_err(|_| msg::LRCLIB_ERROR)?;
    Ok(data
        .into_iter()
        .filter(Value::is_object)
        .map(|mut row| {
            let duration = &row["duration"];
            let duration = duration
                .as_f64()
                .or_else(|| duration.as_str()?.trim().parse().ok())
                .filter(|&n| n > 0. && n <= 9_007_199_254_740_991.)
                .unwrap_or_default();
            Row {
                title: field(&mut row["trackName"]),
                artist: field(&mut row["artistName"]),
                duration,
                lrc: field(&mut row["syncedLyrics"]),
                text: field(&mut row["plainLyrics"]),
            }
        })
        .collect())
}

pub(super) fn manual(
    title: &str,
    artist: &str,
    duration: u64,
    mut fetch: impl FnMut(&str, &str, bool) -> Res<Vec<Row>>,
) -> Res<Vec<LyricChoice>> {
    let (title, artist) = (title.trim(), artist.trim());
    let mut rows = fetch(title, artist, false)?;
    if rows.is_empty() {
        rows = fetch(&clean_title(title), artist, true)?;
    }
    let target = compact(title);
    let mut ranked: Vec<_> = rows
        .into_iter()
        .filter(|r| !r.title.is_empty() && (!r.lrc.is_empty() || !r.text.is_empty()))
        .map(|r| {
            let priority = (compact(&r.title) != target, r.lrc.is_empty());
            let distance = if duration == 0 {
                0.
            } else {
                (r.duration - duration as f64).abs()
            };
            (priority, distance, r)
        })
        .collect();
    ranked.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.total_cmp(&b.1)));
    Ok(ranked
        .into_iter()
        .take(20)
        .map(|(_, _, row)| {
            let timed = !row.lrc.is_empty();
            LyricChoice {
                artist: row.artist,
                title: row.title,
                duration: row.duration.round() as u64,
                timed,
                text: if timed { row.lrc } else { row.text },
            }
        })
        .collect())
}

pub(super) fn select(
    title: &str,
    artist: &str,
    duration: u64,
    rows: &[Row],
    previous: &str,
) -> Option<Value> {
    if rows.is_empty() || (artist.is_empty() && rows.len() >= 20) {
        return None;
    }
    let matcher = Matcher::new(title, artist);
    let mut matches = Vec::new();
    for row in rows {
        let distance = (row.duration - duration as f64).abs();
        let rank = matcher.rank(&row.title, &row.artist, duration > 0 && distance <= 3.);
        if rank > 0 {
            matches.push((rank, distance, row));
        }
    }
    if artist.is_empty() {
        let credit = compact(&matches.first()?.2.artist);
        if matches.len() > 5
            || credit.is_empty()
            || matches
                .iter()
                .skip(1)
                .any(|(_, _, row)| compact(&row.artist) != credit)
        {
            return None;
        }
    }
    matches.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.total_cmp(&b.1)));
    let mut plain = None;
    for (rank, distance, row) in matches {
        let aligned = if duration > 0 {
            distance <= 3.
        } else {
            rank >= 4
        };
        if !aligned && artist.is_empty() {
            continue;
        }
        if aligned && !row.lrc.is_empty() {
            let value = row
                .lrc
                .trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
            let fingerprint = hex::encode(digest(&SHA256, value.as_bytes()));
            if fingerprint != previous {
                return Some(json!({"source":"LRCLIB","lrc":row.lrc,"fingerprint":fingerprint}));
            }
        }
        if plain.is_none() && !row.text.is_empty() {
            plain = Some(&row.text);
        }
    }
    plain.map(|text| json!({"source":"LRCLIB","text":text}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_parameters_are_escaped_and_not_mixed() {
        let params = |artist, broad| {
            let req = request("А & Б", artist, broad).unwrap();
            let url = req.request_url().unwrap();
            let url = url.as_url();
            assert_eq!(url.origin().ascii_serialization(), "https://lrclib.net");
            assert_eq!(url.path(), "/api/search");
            url.query_pairs().into_owned().collect::<Vec<_>>()
        };
        assert_eq!(
            params("X+Y", false),
            [
                ("track_name".into(), "А & Б".into()),
                ("artist_name".into(), "X+Y".into())
            ]
        );
        assert_eq!(params("X+Y", true), [("q".into(), "X+Y А & Б".into())]);
        assert_eq!(params("", false), [("track_name".into(), "А & Б".into())]);
    }

    #[test]
    fn malformed_fields_are_ignored_and_oversized_responses_rejected() {
        let response = |status, headers: &str, body: &str| {
            decode(
                format!("HTTP/1.1 {status} Status\r\n{headers}\r\n\r\n{body}")
                    .parse()
                    .unwrap(),
            )
        };
        let rows = response(200, "Content-Type: application/json",r#"[null,8,[],{"trackName":"Номер","artistName":"Группа","duration":"180.5","syncedLyrics":"[00:02]fixture","plainLyrics":"plain"},{"artistName":7,"duration":-1,"plainLyrics":" " }]"#).unwrap();
        assert_eq!(rows.len(), 2);
        let row = &rows[0];
        assert_eq!(row.title, "Номер");
        assert_eq!(row.artist, "Группа");
        assert_eq!(row.duration, 180.5);
        assert_eq!(row.lrc, "[00:02]fixture");
        assert_eq!(row.text, "plain");
        assert_eq!(rows[1].duration, 0.);
        assert!(rows[1].artist.is_empty() && rows[1].text.is_empty());
        for (code, h, body) in [
            (200, "Content-Length: 8388609", "[]"),
            (200, "Content-Length: 2", "{}"),
            (302, "Location: https://example.invalid", "[]"),
        ] {
            assert_eq!(response(code, h, body).unwrap_err(), msg::LRCLIB_ERROR);
        }
    }
}
