use super::lrclib::{select, Row};
use super::matching::{queries_for, Matcher};
use super::{Res, Track};
use serde_json::{json, Value};

type Queries = [(String, String)];

fn synchronized(words: &Value) -> bool {
    words["lrc"].is_string()
        || words["lines"]
            .as_array()
            .is_some_and(|lines| !lines.is_empty())
}

fn consider(words: Option<Value>, plain: &mut Option<Value>) -> Option<Value> {
    let words = words?;
    if synchronized(&words) {
        return Some(words);
    }
    if plain.is_none() && words["text"].as_str().is_some_and(|s| !s.is_empty()) {
        *plain = Some(words);
    }
    None
}

fn native(
    named: &Queries,
    title_only: Option<&str>,
    duration: u64,
    previous: &str,
    plain: &mut Option<Value>,
    mut search: impl FnMut(&str, &str, bool) -> Res<Vec<Row>>,
) -> Res<Option<Value>> {
    for (title, artist) in named {
        let rows = search(title, artist, false)?;
        let words = select(title, artist, duration, &rows, previous);
        if let Some(words) = consider(words, plain) {
            return Ok(Some(words));
        }
    }
    if let Some((title, artist)) = named.first() {
        let rows = search(title, artist, true)?;
        for (name, author) in named {
            let words = select(name, author, duration, &rows, previous);
            if let Some(words) = consider(words, plain) {
                return Ok(Some(words));
            }
        }
    }
    if let Some(title) = title_only.filter(|_| duration > 0 && plain.is_none()) {
        let rows = search(title, "", false)?;
        let words = select(title, "", duration, &rows, previous);
        if let Some(words) = consider(words, plain).filter(|_| previous.is_empty()) {
            return Ok(Some(words));
        }
    }
    Ok(None)
}

fn candidate(
    named: &Queries,
    duration: u64,
    video: &str,
    youtube: &mut impl FnMut(Value) -> Res<Value>,
) -> Res<Option<Value>> {
    let (title, artist) = &named[0];
    let rows = youtube(json!({"query": format!("{artist} {title}")}))?;
    let Some(rows) = rows.as_array() else {
        return Ok(None);
    };
    let matchers: Vec<_> = named
        .iter()
        .map(|(name, author)| Matcher::new(name, author))
        .collect();
    let mut best = None;
    for row in rows {
        let Some(id) = row["id"]
            .as_str()
            .filter(|id| !id.is_empty() && *id != video)
        else {
            continue;
        };
        let distance = row["duration"]
            .as_u64()
            .unwrap_or_default()
            .abs_diff(duration);
        if duration > 0 && distance > 3 {
            continue;
        }
        let name = row["title"].as_str().unwrap_or_default();
        let author = row["artist"].as_str().unwrap_or_default();
        let rank = matchers
            .iter()
            .map(|m| m.rank(name, author, duration > 0))
            .max()
            .unwrap_or_default();
        if rank >= 3 && best.is_none_or(|(r, d, _)| rank > r || rank == r && distance < d) {
            best = Some((rank, distance, id));
        }
    }
    best.map(|(_, _, id)| youtube(json!({"video":id})))
        .transpose()
}

pub(super) fn lookup(
    track: &Track,
    previous: &str,
    search: impl FnMut(&str, &str, bool) -> Res<Vec<Row>>,
    mut youtube: impl FnMut(Value) -> Res<Value>,
) -> Res<Value> {
    let video = if track.source == "yt" { &track.id } else { "" };
    let allow_video = previous != "youtube";
    let mut plain = None;
    let mut failure = None;
    if allow_video
        && video.len() == 11
        && video
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    {
        match youtube(json!({"video":video})) {
            Ok(words) => {
                if let Some(words) = consider(Some(words), &mut plain) {
                    return Ok(words);
                }
            }
            Err(error) => failure = Some(error),
        }
    }
    let queries = queries_for(&track.title, &track.artist);
    let (named, title_only) = match queries.split_last() {
        Some(((title, artist), named)) if artist.is_empty() => (named, Some(title.as_str())),
        _ => (queries.as_slice(), None),
    };
    match native(
        named,
        title_only,
        track.duration,
        previous,
        &mut plain,
        search,
    ) {
        Ok(Some(words)) => return Ok(words),
        Ok(None) => {}
        Err(error) => failure = Some(error),
    }
    if allow_video && !named.is_empty() {
        match candidate(named, track.duration, video, &mut youtube) {
            Ok(words) => {
                if let Some(words) = consider(words, &mut plain) {
                    return Ok(words);
                }
            }
            Err(error) => {
                failure.get_or_insert(error);
            }
        }
    }
    match (plain, failure) {
        (Some(text), _) => Ok(text),
        (None, Some(error)) => Err(error),
        _ => Ok(json!({})),
    }
}
