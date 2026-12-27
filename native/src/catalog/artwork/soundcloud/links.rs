use serde_json::Value;

pub(super) fn valid_id(id: &str) -> bool {
    (1..=20).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit())
}

fn https(image: &str) -> Option<String> {
    let tail = image
        .strip_prefix("https://")
        .or_else(|| image.strip_prefix("http://"))
        .or_else(|| image.strip_prefix("//"))?;
    let (host, rest) = tail.split_once('/')?;
    let subdomain = host.strip_suffix(".sndcdn.com")?.strip_prefix(['i', 'a'])?;
    if subdomain.is_empty() || !subdomain.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let path = rest.split('?').next()?;
    if image.len() > 8192
        || path.is_empty()
        || path.contains("images/default_avatar")
        || path.split('/').any(|p| p == "." || p == "..")
        || !path
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.%/".contains(&b))
        || rest
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || matches!(c, '#' | '\\'))
    {
        return None;
    }
    Some(format!("https://{tail}"))
}

pub(super) fn public(image: &str) -> Option<String> {
    let mut url = https(image)?;
    if let Some(query) = url.find('?') {
        url.truncate(query);
    }
    Some(url)
}

pub(super) fn variants(image: &str) -> Vec<String> {
    let Some(url) = https(image) else {
        return Vec::new();
    };
    let path = url.split('?').next().unwrap();
    let Some((stem, _)) = path.rsplit_once('.') else {
        return vec![url];
    };
    let Some((base, size)) = stem.rsplit_once('-') else {
        return vec![url];
    };
    if !matches!(
        size,
        "large" | "small" | "badge" | "crop" | "t300x300" | "t500x500"
    ) {
        return vec![url];
    }
    let suffix = &url[stem.len()..];
    let hd = format!("{base}-t500x500{suffix}");
    let large = format!("{base}-large{suffix}");
    vec![hd, url, large]
}

pub(super) fn permalink(value: &str) -> Option<String> {
    let clean = value.strip_prefix("https://")?.split(['?', '#']).next()?;
    let (host, path) = clean.split_once('/')?;
    if !matches!(
        host,
        "soundcloud.com" | "m.soundcloud.com" | "www.soundcloud.com"
    ) {
        return None;
    }
    let path = path.strip_suffix('/').unwrap_or(path);
    let (user, slug) = path.split_once('/')?;
    if [user, slug].iter().all(|s| {
        !s.is_empty()
            && s.chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_'))
    }) {
        Some(format!("https://soundcloud.com/{path}"))
    } else {
        None
    }
}

pub(super) fn page_artwork(page: &[u8], id: &str) -> Option<String> {
    let html = String::from_utf8_lossy(page);
    let json = html
        .split("window.__sc_hydration")
        .skip(1)
        .find_map(|tail| tail.trim_start().strip_prefix('='))?;
    let records = serde_json::Deserializer::from_str(json)
        .into_iter::<Vec<Value>>()
        .next()?
        .ok()?;
    for record in records {
        if record["hydratable"] != "sound" {
            continue;
        }
        let data = &record["data"];
        if data["id"].as_str() == Some(id)
            || data["id"].as_u64().is_some_and(|n| n.to_string() == id)
        {
            return data["artwork_url"]
                .as_str()
                .filter(|s| !s.is_empty())
                .or_else(|| data["user"]["avatar_url"].as_str())
                .map(str::to_owned);
        }
    }
    None
}
