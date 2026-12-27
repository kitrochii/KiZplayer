use super::super::{read_limited, MAX_IMAGE_BYTES};
use crate::catalog::proxy;
use std::{
    sync::{LazyLock, Mutex},
    time::Duration,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Resource {
    Image,
    Page,
    Metadata,
}

fn builder() -> ureq::AgentBuilder {
    ureq::AgentBuilder::new()
        .try_proxy_from_env(false)
        .https_only(true)
        .redirects(0)
        .timeout_connect(Duration::from_secs(3))
        .timeout_read(Duration::from_secs(5))
        .timeout(Duration::from_secs(8))
        .user_agent("KiZplayer/1.0")
}

fn agent(host: &str) -> Option<ureq::Agent> {
    static DIRECT: LazyLock<ureq::Agent> = LazyLock::new(|| builder().build());
    static PROXIED: Mutex<Option<(String, ureq::Agent)>> = Mutex::new(None);
    let Some(address) = proxy::for_https(host) else {
        return Some(DIRECT.clone());
    };
    let mut slot = PROXIED.lock().ok()?;
    if let Some((current, client)) = &*slot {
        if *current == address {
            return Some(client.clone());
        }
    }
    let proxy = ureq::Proxy::new(&address).ok()?;
    let client = builder().proxy(proxy).build();
    *slot = Some((address, client.clone()));
    Some(client)
}

fn body(response: ureq::Response, kind: Resource) -> Option<Vec<u8>> {
    if response.status() != 200
        || (kind == Resource::Image && !response.content_type().starts_with("image/"))
    {
        return None;
    }
    let limit = match kind {
        Resource::Image => MAX_IMAGE_BYTES,
        Resource::Page => 2_000_000,
        Resource::Metadata => 256_000,
    };
    if let Some(size) = response.header("Content-Length") {
        if size.parse::<u64>().ok()? > limit {
            return None;
        }
    }
    read_limited(response.into_reader(), limit)
}

pub(super) fn fetch(url: &str, kind: Resource) -> Option<Vec<u8>> {
    let (host, _) = url.strip_prefix("https://")?.split_once('/')?;
    let response = agent(host)?.get(url).call().ok()?;
    body(response, kind)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn response_must_be_successful_bounded_and_have_expected_content_type() {
        let reply = |status, headers: &str, kind| {
            let raw = format!("HTTP/1.1 {status} Status\r\n{headers}\r\n\r\nbody");
            body(raw.parse().unwrap(), kind)
        };
        let image = "Content-Type: image/png";
        assert_eq!(reply(200, image, Resource::Image).unwrap(), b"body");
        assert!(reply(200, "Content-Type: text/html", Resource::Image).is_none());
        for status in [206, 301, 302, 307, 308, 404, 500] {
            assert!(reply(status, image, Resource::Image).is_none());
        }
        assert!(reply(200, "Content-Length: 2000001", Resource::Page).is_none());
        assert!(reply(200, "Content-Length: 256001", Resource::Metadata).is_none());
        assert!(reply(
            200,
            "Content-Type: image/png\r\nContent-Length: 6000001",
            Resource::Image
        )
        .is_none());
        assert!(read_limited(&b"12345"[..], 4).is_none());
    }
}
