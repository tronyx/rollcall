//! Pairing: the connector gives Rollcall a code the customer made there, and
//! gets the key it connects with from then on.
//!
//! Also what Rollcall's address is ([`normalise`]): always HTTPS.

use crate::state::is_key;
use rustls::ClientConfig;
use serde::{Deserialize, Serialize};
use std::fmt;
use std::sync::Arc;
use std::time::Duration;
use url::Url;
use uuid::Uuid;

/// How long the whole pairing request may take.
const TIMEOUT: Duration = Duration::from_secs(30);
/// The wait when Rollcall says "later" without saying how long.
const DEFAULT_WAIT: u64 = 60;
/// The most of Rollcall's answer that is read: a key and an id are far
/// smaller.
const MAX_ANSWER: usize = 16 * 1024;

/// Why what was typed can't be Rollcall's address.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AddressError {
    #[error("Type Rollcall's address, as its Settings page shows it.")]
    Empty,
    #[error(
        "Rollcall's address must start with https://. The Rollcall Connector never connects without HTTPS."
    )]
    NotHttps,
    #[error(
        "That isn't an address the Rollcall Connector can use. Copy it from Rollcall's Settings page, for example https://rollcall.example.com."
    )]
    Invalid,
}

/// Rollcall's address as the connector keeps it, from what the customer
/// typed: without spaces around it or a `/` at its end, with the scheme
/// and the host in lower case. A path stays (a Rollcall under
/// `/rollcall`). Anything but `https://` is refused.
pub fn normalise(address: &str) -> Result<Url, AddressError> {
    parse(address, false)
}

/// [`normalise`] for the address the state file holds, which a person can
/// have changed by hand. An `http://` address passes here, so that the
/// connection is what refuses it and the page can say why; everything
/// else is held to the same rules.
pub(crate) fn saved(address: &str) -> Result<Url, AddressError> {
    parse(address, true)
}

fn parse(address: &str, plain: bool) -> Result<Url, AddressError> {
    let address = address.trim();
    if address.is_empty() {
        return Err(AddressError::Empty);
    }
    let lower = address.to_ascii_lowercase();
    let scheme = if plain && lower.starts_with("http://") {
        "http"
    } else if lower.starts_with("https://") {
        "https"
    } else {
        // `http://`, another scheme, or none at all.
        return Err(AddressError::NotHttps);
    };
    let mut url = Url::parse(address).map_err(|_| AddressError::Invalid)?;
    // A name and password in an address would end up in a log, and a
    // query or fragment is no part of where Rollcall is.
    if url.scheme() != scheme
        || url.host_str().is_none_or(str::is_empty)
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(AddressError::Invalid);
    }
    let path = url.path().trim_end_matches('/').to_owned();
    url.set_path(&path);
    Ok(url)
}

/// The address as it is kept and shown: no `/` at the end.
pub fn text(address: &Url) -> String {
    address.as_str().trim_end_matches('/').to_owned()
}

/// Where `path` (`api/connector/pair`) is under Rollcall's address, whatever
/// path the address has itself.
pub fn endpoint(address: &Url, path: &str) -> Url {
    let mut url = address.clone();
    let base = address.path().trim_end_matches('/');
    url.set_path(&format!("{base}/{path}"));
    url.set_query(None);
    url.set_fragment(None);
    url
}

/// How long a `Retry-After` of `value` says to wait, counted from `now`.
/// Either a number of seconds, as Rollcall writes it, or a date, as a
/// proxy in front of it may; a date that is past is no wait.
pub(crate) fn retry_after(value: &str, now: std::time::SystemTime) -> Option<Duration> {
    let value = value.trim();
    if let Ok(seconds) = value.parse::<u64>() {
        return Some(Duration::from_secs(seconds));
    }
    let at = httpdate::parse_http_date(value).ok()?;
    Some(at.duration_since(now).unwrap_or_default())
}

/// What pairing gives.
#[derive(Clone, PartialEq, Eq)]
pub struct Paired {
    /// The key the tunnel connects with. Rollcall says it this once.
    pub key: String,
    /// Which connector this is in Rollcall.
    pub connector_id: Uuid,
}

impl fmt::Debug for Paired {
    /// Without the key: a result can end up in a log.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Paired")
            .field("connector_id", &self.connector_id)
            .finish_non_exhaustive()
    }
}

/// Why pairing didn't work.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PairError {
    #[error("That pairing code isn't right, or it has run out. Make a new one in Rollcall.")]
    Code,
    /// Too many tries; how many seconds to wait.
    #[error("Too many tries. Wait {0} seconds, then try again.")]
    Wait(u64),
    #[error(transparent)]
    Address(#[from] AddressError),
    #[error(
        "Rollcall's certificate isn't one this Rollcall Connector trusts. If Rollcall has a certificate of your own, paste it into Rollcall's certificate."
    )]
    Certificate,
    #[error(
        "The Rollcall Connector couldn't reach Rollcall at that address. Check the address and that this machine can reach it."
    )]
    Unreachable,
    /// Something answered, but not as Rollcall does; its status.
    #[error(
        "What answered at that address isn't Rollcall, or is a version without Rollcall Connectors (status {0}). Check the address."
    )]
    NotRollcall(u16),
}

#[derive(Serialize)]
struct Ask<'a> {
    code: &'a str,
    platform: String,
    version: &'static str,
}

#[derive(Deserialize)]
struct Answer {
    key: String,
    connector_id: Uuid,
}

/// Gives Rollcall at `address` the pairing `code` and returns the key it
/// answers with. Over HTTPS only, trusting what `tls` trusts.
pub async fn pair(address: &Url, code: &str, tls: Arc<ClientConfig>) -> Result<Paired, PairError> {
    if address.scheme() != "https" {
        return Err(AddressError::NotHttps.into());
    }
    let client = builder()
        .https_only(true)
        .use_preconfigured_tls((*tls).clone())
        .build()
        .map_err(|_| PairError::Unreachable)?;
    send(&client, address, code).await
}

/// Tests only: [`pair`] with a Rollcall that has no TLS, on this machine.
#[cfg(feature = "test-plain")]
pub async fn pair_plain(address: &Url, code: &str) -> Result<Paired, PairError> {
    let client = builder().build().map_err(|_| PairError::Unreachable)?;
    send(&client, address, code).await
}

pub(crate) fn builder() -> reqwest::ClientBuilder {
    reqwest::Client::builder()
        .timeout(TIMEOUT)
        // The code goes to the address the customer typed and nowhere
        // that address points on to.
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy()
        .user_agent(concat!("rollcall-connector/", env!("CARGO_PKG_VERSION")))
}

async fn send(client: &reqwest::Client, address: &Url, code: &str) -> Result<Paired, PairError> {
    let ask = Ask {
        code,
        platform: crate::platform(),
        version: crate::VERSION,
    };
    let body = serde_json::to_vec(&ask).map_err(|_| PairError::Unreachable)?;
    // No `Origin`: Rollcall takes a request without one as not from a
    // browser. The client adds none on its own.
    let mut answer = client
        .post(endpoint(address, "api/connector/pair"))
        .header(reqwest::header::CONTENT_TYPE, "application/json")
        .body(body)
        .send()
        .await
        .map_err(|error| {
            if distrusted(&error) {
                PairError::Certificate
            } else {
                PairError::Unreachable
            }
        })?;
    let status = answer.status().as_u16();
    match status {
        200 => {}
        401 => return Err(PairError::Code),
        429 => {
            let wait = answer
                .headers()
                .get(reqwest::header::RETRY_AFTER)
                .and_then(|value| value.to_str().ok())
                .and_then(|value| retry_after(value, std::time::SystemTime::now()))
                // A part of a second is a whole one to wait.
                .map_or(DEFAULT_WAIT, |wait| {
                    wait.as_secs() + u64::from(wait.subsec_nanos() > 0)
                });
            return Err(PairError::Wait(wait));
        }
        other => return Err(PairError::NotRollcall(other)),
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = answer.chunk().await.map_err(|_| PairError::Unreachable)? {
        if bytes.len() + chunk.len() > MAX_ANSWER {
            return Err(PairError::NotRollcall(status));
        }
        bytes.extend_from_slice(&chunk);
    }
    let answer: Answer =
        serde_json::from_slice(&bytes).map_err(|_| PairError::NotRollcall(status))?;
    if !is_key(&answer.key) {
        return Err(PairError::NotRollcall(status));
    }
    Ok(Paired {
        key: answer.key,
        connector_id: answer.connector_id,
    })
}

/// Whether the request failed because of the server's certificate.
pub(crate) fn distrusted(error: &reqwest::Error) -> bool {
    let mut source = std::error::Error::source(error);
    while let Some(error) = source {
        if crate::trust::is_distrust(error) {
            return true;
        }
        source = error.source();
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::{HeaderMap, StatusCode, header};
    use axum::response::IntoResponse;
    use axum::routing::post;
    use axum::{Json, Router};
    use std::sync::Mutex;

    const KEY: &str = "rch_0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    const ID: &str = "018f4c1e-0000-7000-8000-000000000001";

    #[test]
    fn address_is_normalised_or_refused() {
        let ok = |typed: &str| text(&normalise(typed).unwrap());
        assert_eq!(
            ok("https://rollcall.example.com"),
            "https://rollcall.example.com"
        );
        // A slash at the end, spaces around, capitals.
        assert_eq!(
            ok("https://rollcall.example.com/"),
            "https://rollcall.example.com"
        );
        assert_eq!(
            ok("  https://rollcall.example.com//\n"),
            "https://rollcall.example.com"
        );
        assert_eq!(
            ok("HTTPS://RollCall.Example.COM"),
            "https://rollcall.example.com"
        );
        // A path stays, in the case it was typed in; so does a port.
        assert_eq!(
            ok("https://Example.com/Rollcall/"),
            "https://example.com/Rollcall"
        );
        assert_eq!(
            ok("https://example.com:8443/a/b/"),
            "https://example.com:8443/a/b"
        );
        assert_eq!(ok("https://192.168.1.5:8443"), "https://192.168.1.5:8443");
        assert_eq!(ok("https://[FD12::5]/"), "https://[fd12::5]");

        // Without HTTPS: never.
        for typed in [
            "http://rollcall.example.com",
            "HTTP://rollcall.example.com/",
            "  http://192.168.1.5:8080/rollcall",
            "rollcall.example.com",
            "rollcall.example.com:8443",
            "ws://rollcall.example.com",
            "//rollcall.example.com",
        ] {
            let error = normalise(typed).unwrap_err();
            assert_eq!(error, AddressError::NotHttps, "{typed}");
            assert_eq!(
                error.to_string(),
                "Rollcall's address must start with https://. The Rollcall Connector never connects without HTTPS."
            );
        }
        assert_eq!(normalise("  ").unwrap_err(), AddressError::Empty);
        for typed in [
            "https://",
            "https://user:secret@rollcall.example.com",
            "https://user@rollcall.example.com",
            "https://rollcall.example.com/?next=1",
            "https://rollcall.example.com/#top",
            "https://exa mple.com",
        ] {
            assert_eq!(
                normalise(typed).unwrap_err(),
                AddressError::Invalid,
                "{typed}"
            );
        }

        // Where the connector's two requests go.
        let at = |typed: &str, path: &str| endpoint(&normalise(typed).unwrap(), path).to_string();
        assert_eq!(
            at("https://rollcall.example.com/", "api/connector/pair"),
            "https://rollcall.example.com/api/connector/pair"
        );
        assert_eq!(
            at("https://example.com/rollcall/", "api/connector/tunnel"),
            "https://example.com/rollcall/api/connector/tunnel"
        );
    }

    /// What the pretend Rollcall was sent.
    #[derive(Default)]
    struct Seen {
        headers: Option<HeaderMap>,
        body: Option<serde_json::Value>,
    }

    /// A pretend Rollcall without TLS under `/base`, answering the pairing
    /// request with `answer`. Its address.
    async fn rollcall<R>(seen: Arc<Mutex<Seen>>, answer: fn() -> R) -> Url
    where
        R: IntoResponse + 'static,
    {
        let app = Router::new().route(
            "/base/api/connector/pair",
            post(
                move |headers: HeaderMap, Json(body): Json<serde_json::Value>| async move {
                    let mut seen = seen.lock().unwrap();
                    seen.headers = Some(headers);
                    seen.body = Some(body);
                    answer()
                },
            ),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}/base", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        Url::parse(&address).unwrap()
    }

    async fn ask(address: &Url) -> Result<Paired, PairError> {
        send(&builder().build().unwrap(), address, "ABCD-EFGH-JKLM").await
    }

    #[tokio::test]
    async fn pair_sends_no_origin_and_maps_errors() {
        let seen = Arc::new(Mutex::new(Seen::default()));
        let address = rollcall(seen.clone(), || {
            Json(serde_json::json!({ "key": KEY, "connector_id": ID }))
        })
        .await;
        let paired = ask(&address).await.unwrap();
        assert_eq!(paired.key, KEY);
        assert_eq!(paired.connector_id, Uuid::parse_str(ID).unwrap());
        // The key isn't in what a log would show.
        assert!(!format!("{paired:?}").contains("0123456789abcdef"));
        {
            let seen = seen.lock().unwrap();
            let headers = seen.headers.as_ref().unwrap();
            // Nothing a browser would send, so Rollcall takes the request
            // as not from one.
            assert!(headers.get(header::ORIGIN).is_none());
            assert!(headers.get("sec-fetch-site").is_none());
            assert!(headers.get(header::REFERER).is_none());
            assert!(headers.get(header::COOKIE).is_none());
            assert!(headers.get(header::AUTHORIZATION).is_none());
            assert_eq!(headers[header::CONTENT_TYPE], "application/json");
            assert_eq!(
                seen.body.as_ref().unwrap(),
                &serde_json::json!({
                    "code": "ABCD-EFGH-JKLM",
                    "platform": crate::platform(),
                    "version": env!("CARGO_PKG_VERSION"),
                })
            );
        }

        // A wrong, used or old code.
        let none = Arc::new(Mutex::new(Seen::default()));
        let address = rollcall(none.clone(), || {
            let body = serde_json::json!({"error": {"code": "unauthorized", "message": "no"}});
            (StatusCode::UNAUTHORIZED, Json(body))
        })
        .await;
        let error = ask(&address).await.unwrap_err();
        assert_eq!(error, PairError::Code);
        assert_eq!(
            error.to_string(),
            "That pairing code isn't right, or it has run out. Make a new one in Rollcall."
        );

        // Too many tries: how long Rollcall says to wait.
        let address = rollcall(none.clone(), || {
            (StatusCode::TOO_MANY_REQUESTS, [(header::RETRY_AFTER, "30")])
        })
        .await;
        assert_eq!(ask(&address).await.unwrap_err(), PairError::Wait(30));
        let address = rollcall(none.clone(), || StatusCode::TOO_MANY_REQUESTS).await;
        assert_eq!(ask(&address).await.unwrap_err(), PairError::Wait(60));

        // Not Rollcall, or one without connectors; an answer that is no key;
        // a redirect, which the code doesn't follow.
        let address = rollcall(none.clone(), || StatusCode::NOT_FOUND).await;
        assert_eq!(
            ask(&address).await.unwrap_err(),
            PairError::NotRollcall(404)
        );
        let address = rollcall(none.clone(), || {
            Json(serde_json::json!({ "key": "rch_short", "connector_id": ID }))
        })
        .await;
        assert_eq!(
            ask(&address).await.unwrap_err(),
            PairError::NotRollcall(200)
        );
        let address = rollcall(none.clone(), || Json(serde_json::json!({ "ok": true }))).await;
        assert_eq!(
            ask(&address).await.unwrap_err(),
            PairError::NotRollcall(200)
        );
        let address = rollcall(none.clone(), || {
            (
                StatusCode::TEMPORARY_REDIRECT,
                [(header::LOCATION, "http://127.0.0.1:9/")],
            )
        })
        .await;
        assert_eq!(
            ask(&address).await.unwrap_err(),
            PairError::NotRollcall(307)
        );

        // Nothing there.
        let gone = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = Url::parse(&format!("http://{}", gone.local_addr().unwrap())).unwrap();
        drop(gone);
        assert_eq!(ask(&address).await.unwrap_err(), PairError::Unreachable);
    }

    #[tokio::test]
    async fn pair_never_goes_out_without_https() {
        let seen = Arc::new(Mutex::new(Seen::default()));
        let address = rollcall(seen.clone(), || StatusCode::OK).await;
        let tls = crate::trust::client_config(None).unwrap();
        let error = pair(&address, "ABCD-EFGH-JKLM", tls).await.unwrap_err();
        assert_eq!(error, PairError::Address(AddressError::NotHttps));
        assert!(seen.lock().unwrap().headers.is_none());
    }

    /// The real thing: HTTPS with the connector's own trust, against a server
    /// with a certificate of its own.
    #[tokio::test]
    async fn pair_trusts_what_the_connector_trusts() {
        use crate::trust::tests::{self_signed, server_config};
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let made =
            self_signed(rcgen::CertificateParams::new(vec!["localhost".to_owned()]).unwrap());
        let acceptor =
            tokio_rustls::TlsAcceptor::from(server_config(&made, &[&rustls::version::TLS13]));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            loop {
                let (tcp, _) = listener.accept().await.unwrap();
                let Ok(mut tls) = acceptor.accept(tcp).await else {
                    continue;
                };
                // The whole request: its head, then the body it says it has.
                let mut request = Vec::new();
                let mut buf = [0u8; 4096];
                loop {
                    let n = tls.read(&mut buf).await.unwrap();
                    request.extend_from_slice(&buf[..n]);
                    let text = String::from_utf8_lossy(&request).to_ascii_lowercase();
                    if let Some(head) = text.find("\r\n\r\n") {
                        let length = text[..head]
                            .lines()
                            .find_map(|line| line.strip_prefix("content-length:"))
                            .map_or(0, |n| n.trim().parse::<usize>().unwrap());
                        if request.len() >= head + 4 + length {
                            break;
                        }
                    }
                    assert!(n > 0, "the request was cut short");
                }
                let body = format!(r#"{{"key":"{KEY}","connector_id":"{ID}"}}"#);
                let answer = format!(
                    "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                );
                tls.write_all(answer.as_bytes()).await.unwrap();
                let _ = tls.shutdown().await;
            }
        });
        let address = normalise(&format!("https://localhost:{port}/")).unwrap();

        let tls = crate::trust::client_config(Some(&made.pem)).unwrap();
        let paired = pair(&address, "ABCD-EFGH-JKLM", tls).await.unwrap();
        assert_eq!(paired.key, KEY);

        // Without the certificate, the code isn't sent at all.
        let tls = crate::trust::client_config(None).unwrap();
        let error = pair(&address, "ABCD-EFGH-JKLM", tls).await.unwrap_err();
        assert_eq!(error, PairError::Certificate);

        // Nor to a server that only speaks TLS 1.2, trusted or not.
        let old = tokio_rustls::TlsAcceptor::from(server_config(&made, &[&rustls::version::TLS12]));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let shook = Arc::new(Mutex::new(Vec::new()));
        let hands = shook.clone();
        tokio::spawn(async move {
            loop {
                let (tcp, _) = listener.accept().await.unwrap();
                let ok = old.accept(tcp).await.is_ok();
                hands.lock().unwrap().push(ok);
            }
        });
        let address = normalise(&format!("https://localhost:{port}/")).unwrap();
        let tls = crate::trust::client_config(Some(&made.pem)).unwrap();
        let error = pair(&address, "ABCD-EFGH-JKLM", tls).await.unwrap_err();
        assert_eq!(error, PairError::Unreachable);
        let shook = shook.lock().unwrap();
        assert!(!shook.is_empty());
        assert!(shook.iter().all(|ok| !ok), "a TLS 1.2 handshake was made");
    }
}
