use super::super::MAX_IMAGE_BYTES;
use crate::catalog::http::{https_get, response_bytes};
use std::time::Duration;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Resource {
    Image,
    Page,
    Metadata,
}

fn body(response: ureq::Response, kind: Resource) -> Option<Vec<u8>> {
    if kind == Resource::Image && !response.content_type().starts_with("image/") {
        return None;
    }
    let limit = match kind {
        Resource::Image => MAX_IMAGE_BYTES,
        Resource::Page => 2_000_000,
        Resource::Metadata => 256_000,
    };
    response_bytes(response, limit).ok()
}

pub(super) fn fetch(url: &str, kind: Resource) -> Option<Vec<u8>> {
    let response = https_get(url)
        .ok()?
        .timeout(Duration::from_secs(8))
        .call()
        .ok()?;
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
    }
}
