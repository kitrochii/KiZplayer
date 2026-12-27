use super::proxy;
use std::{
    io::Read,
    sync::{LazyLock, Mutex},
    time::Duration,
};
use url::Url;

pub(super) fn get(url: &str) -> ureq::Request {
    static HTTP: LazyLock<ureq::Agent> = LazyLock::new(ureq::agent);
    HTTP.get(url)
        .timeout(Duration::from_secs(35))
        .set("User-Agent", "KiZplayer/1.0")
}

fn builder() -> ureq::AgentBuilder {
    ureq::AgentBuilder::new()
        .try_proxy_from_env(false)
        .https_only(true)
        .redirects(0)
        .timeout_connect(Duration::from_secs(8))
        .timeout_read(Duration::from_secs(30))
        .timeout_write(Duration::from_secs(30))
        .user_agent("KiZplayer/1.0")
}

fn agent(address: Option<String>) -> Result<ureq::Agent, &'static str> {
    static DIRECT: LazyLock<ureq::Agent> = LazyLock::new(|| builder().build());
    static PROXIED: Mutex<Option<(String, ureq::Agent)>> = Mutex::new(None);
    let Some(address) = address else {
        return Ok(DIRECT.clone());
    };
    let mut slot = PROXIED.lock().map_err(|_| "proxy")?;
    if let Some((current, client)) = &*slot {
        if *current == address {
            return Ok(client.clone());
        }
    }
    let proxy = ureq::Proxy::new(&address).map_err(|_| "proxy")?;
    let client = builder().proxy(proxy).build();
    *slot = Some((address, client.clone()));
    Ok(client)
}

pub(crate) fn https_get(url: &str) -> Result<ureq::Request, &'static str> {
    let url = Url::parse(url).map_err(|_| "url")?;
    if url.scheme() != "https" || !url.username().is_empty() || url.password().is_some() {
        return Err("transport");
    }
    let host = url.host_str().ok_or("url")?;
    Ok(agent(proxy::for_https(host))?.get(url.as_str()))
}

pub(crate) fn response_reader(
    response: ureq::Response,
    limit: u64,
) -> Result<impl Read, &'static str> {
    if response.status() != 200 {
        return Err("http");
    }
    if let Some(length) = response.header("Content-Length") {
        if length.parse::<u64>().map_err(|_| "size")? > limit {
            return Err("size");
        }
    }
    Ok(response.into_reader())
}

pub(crate) fn response_bytes(
    response: ureq::Response,
    limit: u64,
) -> Result<Vec<u8>, &'static str> {
    read_limited(response_reader(response, limit)?, limit)
}

pub(super) fn read_limited(reader: impl Read, limit: u64) -> Result<Vec<u8>, &'static str> {
    let mut bytes = Vec::new();
    reader
        .take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "http")?;
    (bytes.len() as u64 <= limit).then_some(bytes).ok_or("size")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_plaintext_and_credentials_before_connecting() {
        for url in [
            "http://example.test/",
            "https://login@example.test/",
            "https://user:pass@example.test/",
            "file:///test",
            "not a URL",
        ] {
            assert!(https_get(url).is_err());
        }
    }

    #[test]
    fn response_limit_is_inclusive_and_also_covers_chunked_reads() {
        assert_eq!(read_limited(&b"abc"[..], 3).unwrap(), b"abc");
        assert!(read_limited(&b"abcd"[..], 3).is_err());
    }
}
