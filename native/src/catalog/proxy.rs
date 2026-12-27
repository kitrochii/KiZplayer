use super::{DIRECT, PROXY};
use std::sync::atomic::Ordering;

#[cfg(any(windows, test))]
fn windows_server(server: &str) -> Option<String> {
    let mut http = None;
    let mut https = None;
    let mut fallback = None;
    for item in server.split(';').map(str::trim).filter(|v| !v.is_empty()) {
        match item.split_once('=') {
            Some((name, value)) if name.trim().eq_ignore_ascii_case("https") => {
                https = Some(value.trim());
            }
            Some((name, value)) if name.trim().eq_ignore_ascii_case("http") => {
                http = Some(value.trim());
            }
            None => fallback = Some(item),
            _ => {}
        }
    }
    let value = [https, fallback, http]
        .into_iter()
        .flatten()
        .find(|v| !v.is_empty())?;
    Some(if value.contains("://") {
        value.to_owned()
    } else {
        format!("http://{value}")
    })
}

#[cfg(windows)]
pub(super) fn system() -> Option<String> {
    let settings = windows_registry::CURRENT_USER
        .open(r"Software\Microsoft\Windows\CurrentVersion\Internet Settings")
        .ok()?;
    if settings.get_u32("ProxyEnable").ok()? == 0 {
        return None;
    }
    windows_server(&settings.get_string("ProxyServer").ok()?)
}

#[cfg(not(windows))]
pub(super) fn system() -> Option<String> {
    None
}

fn bypass(host: &str, exceptions: &str) -> bool {
    exceptions.split(',').map(str::trim).any(|item| {
        let pattern = item.strip_suffix(":443").unwrap_or(item);
        let suffix = pattern
            .trim_start_matches("*.")
            .trim_start_matches('.')
            .to_ascii_lowercase();
        pattern == "*"
            || host == suffix
            || host.strip_suffix(&suffix).is_some_and(|s| s.ends_with('.'))
    })
}

fn resolve(
    host: &str,
    direct: bool,
    port: u16,
    env: impl Fn(&str) -> Option<String>,
    windows: impl FnOnce() -> Option<String>,
) -> Option<String> {
    if direct {
        return None;
    }
    if port != 0 {
        return Some(format!("http://127.0.0.1:{port}"));
    }
    let variable = |lower: &str| {
        env(lower)
            .filter(|s| !s.is_empty())
            .or_else(|| env(&lower.to_ascii_uppercase()).filter(|s| !s.is_empty()))
    };
    if variable("no_proxy").is_some_and(|values| bypass(host, &values)) {
        return None;
    }
    variable("https_proxy")
        .or_else(|| variable("all_proxy"))
        .or_else(|| variable("http_proxy"))
        .or_else(windows)
}

pub(super) fn for_https(host: &str) -> Option<String> {
    resolve(
        host,
        DIRECT.load(Ordering::Relaxed),
        PROXY.load(Ordering::Relaxed),
        |name| std::env::var(name).ok(),
        system,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_supports_one_server_and_per_protocol_servers() {
        for (setting, expected) in [
            ("127.0.0.1:8080", "http://127.0.0.1:8080"),
            ("http=web:80; https=secure:3128", "http://secure:3128"),
            (
                "HTTPS=http://address:9090;http=other:88",
                "http://address:9090",
            ),
            ("ftp=ftp:21;http=web:80", "http://web:80"),
        ] {
            assert_eq!(windows_server(setting).as_deref(), Some(expected));
        }
        assert!(windows_server("ftp=ftp:21").is_none());
        assert!(windows_server(";;").is_none());
    }

    #[test]
    fn explicit_route_wins_and_system_settings_are_the_last_resort() {
        let host = "i1.sndcdn.com";
        let env = |name: &str| match name {
            "HTTPS_PROXY" => Some("https".to_owned()),
            "all_proxy" => Some("all".to_owned()),
            _ => None,
        };
        let system = || Some("system".to_owned());
        assert_eq!(resolve(host, true, 8888, env, system), None);
        assert_eq!(
            resolve(host, false, 8888, env, system).as_deref(),
            Some("http://127.0.0.1:8888")
        );
        assert_eq!(
            resolve(host, false, 0, env, system).as_deref(),
            Some("https")
        );
        assert_eq!(
            resolve(host, false, 0, |_| None, system).as_deref(),
            Some("system")
        );
        assert_eq!(
            resolve(
                host,
                false,
                0,
                |k| (k == "NO_PROXY").then(|| ".sndcdn.com".into()),
                system
            ),
            None
        );
    }

    #[test]
    fn proxy_exceptions_respect_hostname_boundaries_and_https_port() {
        for pattern in [
            "*",
            ".sndcdn.com",
            "*.SNDCdn.COM",
            "localhost, i1.sndcdn.com:443",
        ] {
            assert!(bypass("i1.sndcdn.com", pattern));
        }
        assert!(!bypass("i1.sndcdn.com", "cdn.com, sndcdn.com:80"));
        assert!(!bypass("evilsndcdn.com", "sndcdn.com"));
    }
}
