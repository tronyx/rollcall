//! HTTP fetching with SSRF guard, size cap and block detection.

use crate::config::ScraperConfig;
use crate::net::{PublicOnly, is_local_name, is_private_ip, is_private_literal};
use anyhow::{Result, anyhow, bail};
use reqwest::{Client, StatusCode, header, redirect};
use std::sync::Arc;
use url::Url;

pub struct Fetched {
    pub final_url: Url,
    pub status: StatusCode,
    pub body: String,
}

pub fn build_client(cfg: &ScraperConfig) -> Result<Client> {
    let allow_private = cfg.allows_private_hosts();
    let mut builder = Client::builder();
    if !allow_private {
        // Checked again for every name reqwest connects to, redirects
        // included, so a second DNS answer can't point somewhere local.
        // That only holds when Rollcall makes the connection itself: a
        // proxy from the environment (HTTPS_PROXY) would look the name up
        // on its side, so none is used here.
        builder = builder.dns_resolver(Arc::new(PublicOnly)).no_proxy();
    }
    Ok(builder
        .user_agent(&cfg.user_agent)
        .timeout(cfg.timeout)
        .redirect(redirect::Policy::custom(move |attempt| {
            if attempt.previous().len() >= 5 {
                attempt.error("too many redirects")
            } else if !allow_private && is_private_literal(attempt.url()) {
                attempt.error("redirect to a private address")
            } else {
                attempt.follow()
            }
        }))
        .default_headers({
            let mut h = header::HeaderMap::new();
            h.insert(
                header::ACCEPT,
                "text/html,application/xhtml+xml,application/json;q=0.9,*/*;q=0.8".parse()?,
            );
            h.insert(header::ACCEPT_LANGUAGE, "en-US,en;q=0.9".parse()?);
            h
        })
        .build()?)
}

/// Outcome of the pre-fetch safety check.
#[derive(Debug, PartialEq, Eq)]
pub enum Target {
    /// Safe to fetch.
    Ok,
    /// DNS lookup failed; skip the fetch and use URL-only hints.
    Unresolvable(String),
}

/// Rejects non-http(s) URLs and hosts that resolve to private addresses,
/// so the parser cannot be used to probe the local network.
pub async fn validate_target(url: &Url, allow_private: bool) -> Result<Target> {
    if !matches!(url.scheme(), "http" | "https") {
        bail!("only http and https URLs are supported");
    }
    let host = url.host_str().ok_or_else(|| anyhow!("URL has no host"))?;
    if allow_private {
        return Ok(Target::Ok);
    }
    if is_private_literal(url) || is_local_name(host) {
        bail!("refusing to fetch a local address");
    }
    let port = url.port_or_known_default().unwrap_or(443);
    let addrs = match tokio::net::lookup_host((host.trim_matches(['[', ']']), port)).await {
        Ok(a) => a.collect::<Vec<_>>(),
        // On a hosted Rollcall a name that doesn't resolve is answered as
        // one with a private address: told apart, the answers would say
        // which names the hosting's own DNS knows.
        Err(_) if crate::net::unknown_is_refused() => Vec::new(),
        Err(e) => {
            return Ok(Target::Unresolvable(format!(
                "could not resolve {host}: {e}"
            )));
        }
    };
    if addrs.iter().any(|a| is_private_ip(a.ip()))
        || (addrs.is_empty() && crate::net::unknown_is_refused())
    {
        bail!("refusing to fetch a private address");
    }
    Ok(Target::Ok)
}

/// A download kept as bytes, for pictures as well as pages.
pub struct FetchedBytes {
    pub final_url: Url,
    pub status: StatusCode,
    /// The `Content-Type` without its parameters, lowercased (`image/png`).
    pub content_type: Option<String>,
    pub body: Vec<u8>,
    /// The answer was longer than the limit: `body` holds its first part.
    pub truncated: bool,
}

pub async fn get(client: &Client, url: &Url, max_bytes: usize) -> Result<Fetched> {
    let page = get_bytes(client, url, max_bytes).await?;
    Ok(Fetched {
        final_url: page.final_url,
        status: page.status,
        body: String::from_utf8_lossy(&page.body).into_owned(),
    })
}

/// Downloads `url` with the parser's client (its address rules, redirects
/// and timeout), keeping at most `max_bytes` of the answer.
pub async fn get_bytes(client: &Client, url: &Url, max_bytes: usize) -> Result<FetchedBytes> {
    get_bytes_by_type(client, url, |_| max_bytes).await
}

/// As [`get_bytes`], with the limit chosen from the answer's content type
/// once its headers are in (a page and a picture have different limits).
pub async fn get_bytes_by_type(
    client: &Client,
    url: &Url,
    max_bytes: impl FnOnce(Option<&str>) -> usize,
) -> Result<FetchedBytes> {
    let mut resp = client.get(url.clone()).send().await?;
    let status = resp.status();
    let final_url = resp.url().clone();
    let content_type = resp
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(';').next())
        .map(|v| v.trim().to_ascii_lowercase())
        .filter(|v| !v.is_empty());
    let max_bytes = max_bytes(content_type.as_deref());
    let mut truncated = false;
    let mut body = Vec::new();
    while !truncated && let Some(chunk) = resp.chunk().await? {
        body.extend_from_slice(&chunk);
        if body.len() > max_bytes {
            body.truncate(max_bytes);
            truncated = true;
        }
    }
    Ok(FetchedBytes {
        final_url,
        status,
        content_type,
        body,
        truncated,
    })
}

/// Bot walls that still return 200.
pub fn looks_blocked(status: StatusCode, body: &str) -> bool {
    if matches!(status.as_u16(), 401 | 403 | 429 | 503) {
        return true;
    }
    let head = &body[..super::heuristics::floor_char_boundary(body, body.len().min(20_000))];
    let lower = head.to_ascii_lowercase();
    [
        "validatecaptcha",
        "robot check",
        "are you a human",
        "cf-challenge",
        "challenge-platform",
        "access denied",
        "enable javascript and cookies to continue",
    ]
    .iter()
    .any(|m| lower.contains(m))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn rejects_bad_targets() {
        let u = |s: &str| Url::parse(s).unwrap();
        assert!(
            validate_target(&u("file:///etc/passwd"), false)
                .await
                .is_err()
        );
        assert!(
            validate_target(&u("http://localhost:5432"), false)
                .await
                .is_err()
        );
        assert!(
            validate_target(&u("http://127.0.0.1/"), false)
                .await
                .is_err()
        );
        assert!(validate_target(&u("http://[::1]/"), false).await.is_err());
        assert_eq!(
            validate_target(&u("http://127.0.0.1/"), true)
                .await
                .unwrap(),
            Target::Ok
        );
        assert!(matches!(
            validate_target(&u("https://no-such-host.invalid/"), false)
                .await
                .unwrap(),
            Target::Unresolvable(_)
        ));
    }

    /// A server on 127.0.0.1: `/start` redirects to `to` (with `{port}` its
    /// own port), and anything else answers 200 "secret", so a followed
    /// redirect succeeds.
    async fn redirecting_to(to: &'static str) -> Url {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                let mut buf = [0u8; 2048];
                let n = sock.read(&mut buf).await.unwrap_or(0);
                let reply = if buf[..n].starts_with(b"GET /start ") {
                    let to = to.replace("{port}", &port.to_string());
                    format!(
                        "HTTP/1.1 302 Found\r\nLocation: {to}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                    )
                } else {
                    "HTTP/1.1 200 OK\r\nContent-Length: 6\r\nConnection: close\r\n\r\nsecret"
                        .to_string()
                };
                let _ = sock.write_all(reply.as_bytes()).await;
            }
        });
        Url::parse(&format!("http://127.0.0.1:{port}/start")).unwrap()
    }

    #[tokio::test]
    async fn a_redirect_to_a_private_address_is_refused() {
        // The first address is checked before the fetch; this is the check
        // on each later step, which a public page could otherwise use.
        let client = build_client(&ScraperConfig::default()).unwrap();
        for to in [
            "http://127.0.0.1:{port}/secret",
            "http://localhost:{port}/secret",
        ] {
            let start = redirecting_to(to).await;
            let got = get_bytes(&client, &start, 1024).await;
            assert!(got.is_err(), "followed a redirect to {to}");
        }
    }

    #[tokio::test]
    async fn a_redirect_is_followed_when_private_hosts_are_allowed() {
        let cfg = ScraperConfig {
            allow_private_hosts: true,
            ..ScraperConfig::default()
        };
        let client = build_client(&cfg).unwrap();
        let start = redirecting_to("http://127.0.0.1:{port}/secret").await;
        let got = get_bytes(&client, &start, 1024).await.unwrap();
        assert_eq!(got.body, b"secret");
    }

    #[test]
    fn block_detection() {
        assert!(looks_blocked(StatusCode::FORBIDDEN, ""));
        assert!(looks_blocked(StatusCode::OK, "<title>Robot Check</title>"));
        assert!(!looks_blocked(StatusCode::OK, "<title>PLA Basic</title>"));
    }
}
