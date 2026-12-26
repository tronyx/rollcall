//! Asking a range of addresses what they are: for a network where nothing
//! is heard (Rollcall in a container on its own network, or printers that
//! don't announce themselves).
//!
//! Only addresses on a home or office network are asked, a /24 at most, and
//! only on the ports a printer listens on ([`PORTS`], and port 990 as well
//! at an address that looks like a Bambu Lab printer). [`parse_range`] is
//! where that is checked: [`scan`] asks whatever it is given.

use super::{Found, MAX_FOUND, Report, clean, default_port, is_lan_host, merge};
use crate::{connect::tls, models::ConnectionKind, net::Reach};
use std::{
    net::{IpAddr, Ipv4Addr},
    sync::Arc,
    time::Duration,
};
use tokio::{net::TcpStream, sync::Semaphore, task::JoinSet, time::timeout};

/// The ports asked: Bambu Lab (MQTT over TLS), Moonraker, a web interface
/// (PrusaLink, or OctoPrint or Moonraker behind a web server), and OctoPrint
/// itself. Port 990 (FTPS) is also contacted, at an address that looks like
/// a Bambu Lab printer on 8883, to check it is one.
pub const PORTS: [u16; 4] = [BAMBU_PORT, 7125, 80, 5000];

const BAMBU_PORT: u16 = 8883;
/// Where a Bambu Lab printer serves its files (FTPS).
const BAMBU_FTPS_PORT: u16 = 990;
/// The most addresses asked in one scan: a /24.
const MAX_HOSTS: usize = 256;
/// How long an address has to accept a connection.
const CONNECT: Duration = Duration::from_millis(500);
/// How long it then has for each answer.
const ANSWER: Duration = Duration::from_secs(2);
/// How many address-and-port pairs are asked at once.
const AT_ONCE: usize = 64;
/// How much of an answer is read.
const MAX_BODY: usize = 64 * 1024;
/// The realm PrusaLink asks for a password in.
const PRUSALINK_REALM: &str = "Printer API";

/// Why a range isn't scanned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RangeError {
    /// Not an address, a from-to pair or an address with a prefix length.
    NotParsed,
    /// Not wholly on a home or office network ([`is_lan_host`]).
    NotPrivate,
    /// More than one /24 (256 addresses).
    TooBig,
}

/// "192.168.1.0/24", "192.168.1.20", or "192.168.1.20-192.168.1.40" (same /24).
pub fn parse_range(s: &str) -> Result<Vec<Ipv4Addr>, RangeError> {
    let s = s.trim();
    let address = |text: &str| {
        text.trim()
            .parse::<Ipv4Addr>()
            .map(u32::from)
            .map_err(|_| RangeError::NotParsed)
    };
    let (first, last) = if let Some((ip, prefix)) = s.split_once('/') {
        let ip = address(ip)?;
        let prefix: u32 = prefix.trim().parse().map_err(|_| RangeError::NotParsed)?;
        if prefix > 32 {
            return Err(RangeError::NotParsed);
        }
        // The host bits: all of them for /0, which a shift by 32 can't say.
        let hosts = u32::MAX.checked_shr(prefix).unwrap_or(0);
        let (network, broadcast) = (ip & !hosts, ip | hosts);
        // A network of four or more keeps its first address for itself and
        // its last for broadcasts: no printer is at either.
        if prefix <= 30 {
            (network + 1, broadcast - 1)
        } else {
            (network, broadcast)
        }
    } else if let Some((from, to)) = s.split_once('-') {
        let (from, to) = (address(from)?, address(to)?);
        if from > to {
            return Err(RangeError::NotParsed);
        }
        (from, to)
    } else {
        let ip = address(s)?;
        (ip, ip)
    };
    // The three home network blocks each hold whole /24s, so a range inside
    // one /24 whose ends are both on a home network is wholly on one.
    let lan = |ip: u32| is_lan_host(IpAddr::V4(Ipv4Addr::from(ip)));
    if !lan(first) || !lan(last) {
        return Err(RangeError::NotPrivate);
    }
    if first >> 8 != last >> 8 {
        return Err(RangeError::TooBig);
    }
    Ok((first..=last).map(Ipv4Addr::from).collect())
}

/// What answers at `hosts` on `ports`, within `limit`: when that runs out,
/// what was found by then, with a note that says so.
///
/// Port 8883 is asked for a Bambu Lab printer's certificate, any other port
/// what kind of web server it is. Nothing here checks the addresses: give it
/// what [`parse_range`] returned. Of more than 256, only the first 256 are
/// asked.
pub async fn scan(mut hosts: Vec<Ipv4Addr>, ports: &[u16], limit: Duration) -> Report {
    hosts.truncate(MAX_HOSTS);
    let ports: Vec<(u16, Speaks)> = ports.iter().map(|&p| (p, Speaks::on(p))).collect();
    ask_all(hosts, &ports, limit).await
}

/// What a port is asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Speaks {
    /// TLS, for the certificate a Bambu Lab printer shows. `ftps` is the
    /// port the same printer must also be listening on.
    Tls { ftps: u16 },
    /// HTTP, for Moonraker, OctoPrint and PrusaLink.
    Http,
}

impl Speaks {
    fn on(port: u16) -> Self {
        if port == BAMBU_PORT {
            Self::Tls {
                ftps: BAMBU_FTPS_PORT,
            }
        } else {
            Self::Http
        }
    }
}

async fn ask_all(hosts: Vec<Ipv4Addr>, ports: &[(u16, Speaks)], limit: Duration) -> Report {
    let deadline = tokio::time::Instant::now() + limit;
    // No redirects, so nothing is asked but the addresses given, and no
    // proxy, which couldn't reach them.
    let Ok(client) = Reach::Anywhere
        .client(reqwest::Client::builder())
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        // Answers are small, so nothing is gained by unpacking a packed one,
        // and no connection is kept once its answer is in.
        .no_gzip()
        .no_brotli()
        .pool_max_idle_per_host(0)
        .connect_timeout(CONNECT)
        .timeout(ANSWER)
        .build()
    else {
        return Report::default();
    };
    let config = tls::printer_config();
    let at_once = Arc::new(Semaphore::new(AT_ONCE));

    let mut asking = JoinSet::new();
    for (host_at, &ip) in hosts.iter().enumerate() {
        for (port_at, &(port, speaks)) in ports.iter().enumerate() {
            let (client, config, at_once) = (client.clone(), config.clone(), at_once.clone());
            asking.spawn(async move {
                let _turn = at_once.acquire_owned().await.ok()?;
                let (kind, serial) = match speaks {
                    Speaks::Tls { ftps } => (
                        ConnectionKind::Bambu,
                        Some(bambu_serial(&config, ip, port, ftps).await?),
                    ),
                    Speaks::Http => (web_server(&client, ip, port).await?, None),
                };
                Some(((host_at, port_at), (ip, port, kind, serial)))
            });
        }
    }

    let mut answers = Vec::new();
    let mut notes = Vec::new();
    loop {
        match tokio::time::timeout_at(deadline, asking.join_next()).await {
            Ok(Some(Ok(Some(answer)))) => answers.push(answer),
            // Nothing there, or nothing Rollcall knows.
            Ok(Some(_)) => {}
            Ok(None) => break,
            // Out of time: what is still being asked is dropped with `asking`.
            Err(_) => {
                notes.push(cut_short(limit));
                break;
            }
        }
    }
    // In the order asked for, whichever answered first.
    answers.sort_by_key(|(at, _)| *at);
    Report {
        found: tidy(answers.into_iter().map(|(_, answer)| answer).collect()),
        notes,
    }
}

/// What the list says when the scan ran out of time.
fn cut_short(limit: Duration) -> String {
    let seconds = limit.as_secs();
    let unit = if seconds == 1 { "second" } else { "seconds" };
    format!("The scan stopped after {seconds} {unit}, before every address was asked.")
}

/// The answers as printers to offer. A server that answers on two ports
/// (Moonraker on its own and through the web interface's, OctoPrint on its
/// own and through its proxy's) is listed once, at the kind's usual port if
/// it answered there, so the address needs no port.
fn tidy(answers: Vec<(Ipv4Addr, u16, ConnectionKind, Option<String>)>) -> Vec<Found> {
    let mut found: Vec<Found> = Vec::new();
    for (ip, port, kind, serial) in answers {
        let bare = ip.to_string();
        let usual = kind == ConnectionKind::Bambu || default_port(kind) == Some(port);
        let other_port = found.iter_mut().find(|have| {
            have.kind == kind && (have.host == bare || have.host.starts_with(&format!("{bare}:")))
        });
        match other_port {
            Some(have) if usual => have.host = bare,
            Some(_) => {}
            None => found.push(Found {
                kind,
                host: if usual {
                    bare
                } else {
                    format!("{bare}:{port}")
                },
                name: None,
                serial,
                model: None,
            }),
        }
    }
    let mut found = merge(found);
    found.truncate(MAX_FOUND);
    found
}

/// The serial number of the Bambu Lab printer at `ip`, or `None` if what
/// is there doesn't look like one.
///
/// Rollcall doesn't check who signed a printer's certificate
/// ([`tls::printer_config`]), and 8883 is where any MQTT broker listens
/// for TLS, so two things must both hold: the certificate at `port`
/// is for a name shaped like a serial number ([`is_bambu_serial`]), and the
/// same address also accepts connections on `ftps`, where a printer serves
/// its files. Neither proves it is a printer; together they keep a home's
/// MQTT broker out of the list.
async fn bambu_serial(
    config: &Arc<rustls::ClientConfig>,
    ip: Ipv4Addr,
    port: u16,
    ftps: u16,
) -> Option<String> {
    let tcp = timeout(CONNECT, TcpStream::connect((ip, port)))
        .await
        .ok()?
        .ok()?;
    let tls = timeout(ANSWER, tls::wrap(config, &ip.to_string(), tcp))
        .await
        .ok()?
        .ok()?;
    let (_, session) = tls.get_ref();
    let leaf = session.peer_certificates()?.first()?;
    let (_, cert) = x509_parser::parse_x509_certificate(leaf.as_ref()).ok()?;
    let name = cert.subject().iter_common_name().next()?.as_str().ok()?;
    let serial = clean(name).filter(|name| is_bambu_serial(name))?;
    timeout(CONNECT, TcpStream::connect((ip, ftps)))
        .await
        .ok()?
        .ok()?;
    Some(serial)
}

/// Whether a certificate's name has the shape of a Bambu Lab serial number:
/// 12 to 20 capital letters and digits, with at least one of each. A server
/// named `localhost`, `mosquitto` or `homeassistant` hasn't.
fn is_bambu_serial(name: &str) -> bool {
    (12..=20).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
        && name.bytes().any(|b| b.is_ascii_digit())
        && name.bytes().any(|b| b.is_ascii_uppercase())
}

/// Which kind of printer the web server at `ip:port` is, if any.
async fn web_server(client: &reqwest::Client, ip: Ipv4Addr, port: u16) -> Option<ConnectionKind> {
    let get = |path: &str| client.get(format!("http://{ip}:{port}{path}")).send();

    // A server that doesn't answer this isn't asked anything else.
    let info = get("/server/info").await.ok()?;
    if info.status() == reqwest::StatusCode::OK && is_moonraker(&body(info).await) {
        return Some(ConnectionKind::Moonraker);
    }

    // OctoPrint and PrusaLink both have this, and both refuse it to someone
    // who hasn't signed in, each in its own way.
    let version = get("/api/version").await.ok()?;
    match version.status().as_u16() {
        401 => version
            .headers()
            .get_all(reqwest::header::WWW_AUTHENTICATE)
            .iter()
            .filter_map(|value| value.to_str().ok())
            .any(asks_for_prusalink)
            .then_some(ConnectionKind::PrusaLink),
        // Plenty of servers refuse a path they don't know, so OctoPrint
        // must also say its name: on its front page, or on the sign-in page
        // the front page sends people to once OctoPrint has been set up.
        403 => {
            for page in ["/", "/login/"] {
                let page = get(page).await.ok()?;
                if title(&body(page).await).is_some_and(|t| t.contains("octoprint")) {
                    return Some(ConnectionKind::OctoPrint);
                }
            }
            None
        }
        _ => None,
    }
}

/// Whether this is Moonraker's answer to `/server/info`.
fn is_moonraker(body: &[u8]) -> bool {
    serde_json::from_slice::<serde_json::Value>(body)
        .ok()
        .and_then(|json| {
            json.get("result")?
                .get("klippy_state")?
                .as_str()
                .map(|_| ())
        })
        .is_some()
}

/// Whether a `WWW-Authenticate` header is PrusaLink's: it asks for a
/// password (Digest) or an API key (ApiKey), both in the same realm.
fn asks_for_prusalink(header: &str) -> bool {
    let header = header.to_ascii_lowercase();
    let realm = format!("realm=\"{}\"", PRUSALINK_REALM.to_ascii_lowercase());
    (header.starts_with("digest ") || header.starts_with("apikey ")) && header.contains(&realm)
}

/// A page's title, in lower case.
fn title(page: &[u8]) -> Option<String> {
    let page = String::from_utf8_lossy(page).to_ascii_lowercase();
    let rest = &page[page.find("<title")?..];
    let rest = &rest[rest.find('>')? + 1..];
    Some(rest[..rest.find("</title")?].trim().to_string())
}

/// The start of an answer's body: as much as arrived in time, up to
/// [`MAX_BODY`].
async fn body(mut answer: reqwest::Response) -> Vec<u8> {
    let mut body = Vec::new();
    while body.len() < MAX_BODY {
        match answer.chunk().await {
            Ok(Some(chunk)) => body.extend_from_slice(&chunk),
            _ => break,
        }
    }
    body.truncate(MAX_BODY);
    body
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };

    const LOCAL: Ipv4Addr = Ipv4Addr::LOCALHOST;
    const LIMIT: Duration = Duration::from_secs(10);

    #[test]
    fn parse_range_accepts() {
        let all = parse_range("192.168.1.0/24").unwrap();
        // Without the network's own address and its broadcast address.
        assert_eq!(all.len(), 254);
        assert_eq!(all[0], Ipv4Addr::new(192, 168, 1, 1));
        assert_eq!(all[253], Ipv4Addr::new(192, 168, 1, 254));

        assert_eq!(
            parse_range("10.0.0.5"),
            Ok(vec![Ipv4Addr::new(10, 0, 0, 5)])
        );

        let some = parse_range("192.168.1.20-192.168.1.40").unwrap();
        assert_eq!(some.len(), 21);
        assert_eq!(some[0], Ipv4Addr::new(192, 168, 1, 20));
        assert_eq!(some[20], Ipv4Addr::new(192, 168, 1, 40));

        assert_eq!(parse_range("  172.16.4.9\n").unwrap().len(), 1);
        assert_eq!(parse_range(" 10.1.2.20 - 10.1.2.21 ").unwrap().len(), 2);
        // An address inside the network names the network.
        let part = parse_range("192.168.1.77/28").unwrap();
        assert_eq!(part.len(), 14);
        assert_eq!(part[0], Ipv4Addr::new(192, 168, 1, 65));
        assert_eq!(part[13], Ipv4Addr::new(192, 168, 1, 78));
        assert_eq!(parse_range("192.168.1.76/30").unwrap().len(), 2);
        // Too small to have a network or broadcast address: as written.
        assert_eq!(
            parse_range("192.168.1.76/31"),
            Ok(vec![
                Ipv4Addr::new(192, 168, 1, 76),
                Ipv4Addr::new(192, 168, 1, 77)
            ])
        );
        assert_eq!(
            parse_range("192.168.1.77/32"),
            Ok(vec![Ipv4Addr::new(192, 168, 1, 77)])
        );
        // So is a from-to range, ends and all.
        let whole = parse_range("192.168.1.0-192.168.1.255").unwrap();
        assert_eq!(whole.len(), 256);
        assert_eq!(parse_range("192.168.1.255").unwrap().len(), 1);
    }

    #[test]
    fn parse_range_refuses() {
        for public in [
            "8.8.8.0/24",
            "127.0.0.0/24",
            "224.0.0.0/24",
            "8.8.8.8",
            "127.0.0.1",
            "169.254.169.254",
            "100.64.0.1-100.64.0.9",
            "0.0.0.0/0",
            // Starts on a home network and runs off the end of it.
            "10.0.0.0/7",
            "172.31.255.250-172.32.0.5",
        ] {
            assert_eq!(parse_range(public), Err(RangeError::NotPrivate), "{public}");
        }
        for big in [
            "192.168.0.0/16",
            "192.168.1.250-192.168.2.5",
            "192.168.0.0/23",
            "10.0.0.0/8",
        ] {
            assert_eq!(parse_range(big), Err(RangeError::TooBig), "{big}");
        }
        for typo in [
            "banana",
            "192.168.1.0/33",
            "192.168.1.40-192.168.1.20",
            "",
            "192.168.1",
            "192.168.1.0/",
            "192.168.1.0/-1",
            "192.168.1.0/24/24",
            "192.168.1.20-",
            "192.168.1.20-192.168.1.30-192.168.1.40",
            "fd00::50",
            "printer.lan",
            "192.168.1.20:80",
        ] {
            assert_eq!(parse_range(typo), Err(RangeError::NotParsed), "{typo:?}");
        }
    }

    /// A web server on a free port of this machine: `answer` gets the path
    /// asked for and gives the whole response.
    async fn serve(answer: fn(&str) -> String) -> u16 {
        let listener = TcpListener::bind((LOCAL, 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    return;
                };
                tokio::spawn(async move {
                    let mut request = Vec::new();
                    let mut buf = [0u8; 1024];
                    while !request.windows(4).any(|w| w == b"\r\n\r\n") {
                        match socket.read(&mut buf).await {
                            Ok(n) if n > 0 => request.extend_from_slice(&buf[..n]),
                            _ => return,
                        }
                    }
                    let request = String::from_utf8_lossy(&request).to_string();
                    let path = request.split(' ').nth(1).unwrap_or("/");
                    let _ = socket.write_all(answer(path).as_bytes()).await;
                });
            }
        });
        port
    }

    fn response(status: &str, headers: &str, body: &str) -> String {
        format!(
            "HTTP/1.1 {status}\r\n{headers}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    fn not_found() -> String {
        response("404 Not Found", "Content-Type: text/plain\r\n", "not found")
    }

    fn found(kind: ConnectionKind, host: String) -> Found {
        Found {
            kind,
            host,
            name: None,
            serial: None,
            model: None,
        }
    }

    #[tokio::test]
    async fn scan_identifies_moonraker() {
        let port = serve(|path| match path {
            "/server/info" => response(
                "200 OK",
                "Content-Type: application/json; charset=UTF-8\r\n",
                r#"{"result":{"klippy_state":"ready"}}"#,
            ),
            _ => not_found(),
        })
        .await;
        assert_eq!(
            scan(vec![LOCAL], &[port], LIMIT).await.found,
            vec![found(
                ConnectionKind::Moonraker,
                format!("127.0.0.1:{port}")
            )]
        );
    }

    /// What OctoPrint sends someone who hasn't signed in, once it has been
    /// set up: the API refuses, and the front page sends them to sign in.
    #[tokio::test]
    async fn scan_identifies_octoprint() {
        let port = serve(|path| match path {
            "/api/version" => response(
                "403 FORBIDDEN",
                "Content-Type: application/json\r\n",
                r#"{"error":"You don't have the permission to access the requested resource. It is either read-protected or not readable by the server."}"#,
            ),
            "/" => response(
                "302 FOUND",
                "Content-Type: text/html; charset=utf-8\r\nLocation: /login/?redirect=%2F%3F&permissions=STATUS%2CSETTINGS_READ\r\n",
                "<!doctype html>\n<html lang=en>\n<title>Redirecting...</title>\n<h1>Redirecting...</h1>\n",
            ),
            "/login/" => response(
                "200 OK",
                "Content-Type: text/html; charset=utf-8\r\n",
                "<!DOCTYPE html>\n<html>\n    <head>\n        <title>OctoPrint Login</title>\n    </head>\n<body></body></html>",
            ),
            _ => not_found(),
        })
        .await;
        assert_eq!(
            scan(vec![LOCAL], &[port], LIMIT).await.found,
            vec![found(
                ConnectionKind::OctoPrint,
                format!("127.0.0.1:{port}")
            )]
        );
    }

    /// OctoPrint that shows its front page to anyone (before it is set up).
    #[tokio::test]
    async fn scan_identifies_octoprint_by_its_front_page() {
        let port = serve(|path| match path {
            "/api/version" => response("403 FORBIDDEN", "Content-Type: application/json\r\n", "{}"),
            "/" => response(
                "200 OK",
                "Content-Type: text/html; charset=utf-8\r\n",
                "<!DOCTYPE html>\n<html>\n    <head>\n        <TITLE data-bind=\"text: title\">OctoPrint</TITLE>\n",
            ),
            _ => not_found(),
        })
        .await;
        assert_eq!(
            scan(vec![LOCAL], &[port], LIMIT).await.found,
            vec![found(
                ConnectionKind::OctoPrint,
                format!("127.0.0.1:{port}")
            )]
        );
    }

    /// Something else that refuses `/api/version` isn't OctoPrint.
    #[tokio::test]
    async fn scan_wants_octoprints_title() {
        let port = serve(|path| match path {
            "/api/version" => response("403 Forbidden", "", "no"),
            "/" => response(
                "200 OK",
                "Content-Type: text/html\r\n",
                "<html><head><title>Router</title></head><body>OctoPrint</body></html>",
            ),
            _ => not_found(),
        })
        .await;
        assert_eq!(scan(vec![LOCAL], &[port], LIMIT).await.found, vec![]);
    }

    #[tokio::test]
    async fn scan_identifies_prusalink() {
        let port = serve(|path| match path {
            "/api/version" => response(
                "401 Unauthorized",
                "WWW-Authenticate: Digest realm=\"Printer API\", nonce=\"5fd1c2a09b3e4a77\", stale=false\r\nContent-Type: text/plain\r\n",
                "401: Unauthorized\n\n\n",
            ),
            _ => response("404 Not Found", "Content-Type: text/plain\r\n", "404: Not Found\n\n\n"),
        })
        .await;
        assert_eq!(
            scan(vec![LOCAL], &[port], LIMIT).await.found,
            vec![found(
                ConnectionKind::PrusaLink,
                format!("127.0.0.1:{port}")
            )]
        );
    }

    /// Another server that wants a password isn't PrusaLink.
    #[tokio::test]
    async fn scan_wants_prusalinks_realm() {
        let port = serve(|_| {
            response(
                "401 Unauthorized",
                "WWW-Authenticate: Digest realm=\"Camera\", nonce=\"5fd1c2a09b3e4a77\"\r\n",
                "",
            )
        })
        .await;
        assert_eq!(scan(vec![LOCAL], &[port], LIMIT).await.found, vec![]);
    }

    /// A TLS server on a free port of this machine, whose certificate is
    /// for `common_name`.
    async fn serve_tls(common_name: &str) -> u16 {
        use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
        let mut params = rcgen::CertificateParams::new(vec!["bambu-printer".into()]).unwrap();
        params.distinguished_name = rcgen::DistinguishedName::new();
        params
            .distinguished_name
            .push(rcgen::DnType::CommonName, common_name);
        let key = rcgen::KeyPair::generate().unwrap();
        let cert = params.self_signed(&key).unwrap();
        let der = CertificateDer::from(cert.der().to_vec());
        let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key.serialize_der()));
        let config = rustls::ServerConfig::builder_with_provider(Arc::new(
            rustls::crypto::ring::default_provider(),
        ))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![der], key)
        .unwrap();
        let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(config));
        let listener = TcpListener::bind((LOCAL, 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            loop {
                let Ok((socket, _)) = listener.accept().await else {
                    return;
                };
                let acceptor = acceptor.clone();
                tokio::spawn(async move {
                    if let Ok(mut tls) = acceptor.accept(socket).await {
                        let mut buf = [0u8; 64];
                        let _ = tls.read(&mut buf).await;
                    }
                });
            }
        });
        port
    }

    /// A port of this machine that accepts connections and says nothing.
    async fn silent_port() -> u16 {
        let listener = TcpListener::bind((LOCAL, 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            let mut held = Vec::new();
            while let Ok((socket, _)) = listener.accept().await {
                held.push(socket);
            }
        });
        port
    }

    /// A port of this machine that nothing listens on.
    async fn closed_port() -> u16 {
        let listener = TcpListener::bind((LOCAL, 0)).await.unwrap();
        listener.local_addr().unwrap().port()
    }

    // `scan` asks for a certificate on port 8883 and looks for FTPS on 990,
    // which a test can't count on being free, so these name both themselves.
    #[tokio::test]
    async fn scan_reads_a_bambu_serial() {
        let port = serve_tls("01P00A123456789").await;
        let ftps = silent_port().await;
        assert_eq!(
            ask_all(vec![LOCAL], &[(port, Speaks::Tls { ftps })], LIMIT).await,
            Report {
                found: vec![Found {
                    serial: Some("01P00A123456789".into()),
                    ..found(ConnectionKind::Bambu, "127.0.0.1".into())
                }],
                notes: vec![],
            }
        );
    }

    /// Any other TLS server (an MQTT broker, say) names itself, not a
    /// serial number, even one with a file server beside it.
    #[tokio::test]
    async fn scan_wants_a_serial_number_in_the_certificate() {
        let ftps = silent_port().await;
        for name in [
            "localhost",
            "mosquitto",
            "homeassistant",
            "mqtt.home.lan",
            "01p00a123456789",
        ] {
            let port = serve_tls(name).await;
            assert_eq!(
                ask_all(vec![LOCAL], &[(port, Speaks::Tls { ftps })], LIMIT)
                    .await
                    .found,
                vec![],
                "{name}"
            );
        }
    }

    /// A serial number alone isn't a printer: a Bambu Lab printer also
    /// serves its files.
    #[tokio::test]
    async fn scan_wants_a_bambu_printers_file_server() {
        let port = serve_tls("01P00A123456789").await;
        let ftps = closed_port().await;
        assert_eq!(
            ask_all(vec![LOCAL], &[(port, Speaks::Tls { ftps })], LIMIT)
                .await
                .found,
            vec![]
        );
    }

    #[test]
    fn a_bambu_serial_has_a_shape() {
        for serial in ["01P00A123456789", "00M09A3B1234", "0309CA4B0123456789AB"] {
            assert!(is_bambu_serial(serial), "{serial}");
        }
        for other in [
            "",
            "localhost",
            "mosquitto",
            "homeassistant",
            "HOMEASSISTANT",
            "123456789012345",
            "01p00a123456789",
            "01P00A12345",
            "0309CA4B0123456789ABC",
            "01P00A-23456789",
            "01P00A 23456789",
            "01P00A12345678\u{e9}",
        ] {
            assert!(!is_bambu_serial(other), "{other}");
        }
    }

    /// A TLS port that accepts and never answers is given up on, and isn't
    /// what cuts a scan short.
    #[tokio::test]
    async fn scan_gives_up_on_a_silent_tls_port() {
        let port = silent_port().await;
        let ftps = silent_port().await;
        let started = Instant::now();
        let report = ask_all(vec![LOCAL], &[(port, Speaks::Tls { ftps })], LIMIT).await;
        assert!(started.elapsed() < Duration::from_secs(5));
        assert_eq!(report, Report::default());
    }

    #[test]
    fn only_the_bambu_port_is_asked_for_a_certificate() {
        assert_eq!(PORTS, [8883, 7125, 80, 5000]);
        let speaks: Vec<Speaks> = PORTS.iter().map(|&p| Speaks::on(p)).collect();
        assert_eq!(
            speaks,
            [
                Speaks::Tls { ftps: 990 },
                Speaks::Http,
                Speaks::Http,
                Speaks::Http
            ]
        );
    }

    #[tokio::test]
    async fn scan_ignores_other_servers() {
        let port = serve(|_| response("200 OK", "Content-Type: text/plain\r\n", "hello")).await;
        let closed = closed_port().await;
        assert_eq!(
            scan(vec![LOCAL], &[port, closed], LIMIT).await.found,
            vec![]
        );
        // A web server isn't a Bambu Lab printer either.
        let ftps = silent_port().await;
        assert_eq!(
            ask_all(vec![LOCAL], &[(port, Speaks::Tls { ftps })], LIMIT).await,
            Report::default()
        );
    }

    /// Only the start of a page is read: a title past that isn't seen.
    #[tokio::test]
    async fn scan_reads_only_the_start_of_an_answer() {
        let port = serve(|path| match path {
            "/api/version" => response("403 FORBIDDEN", "", "{}"),
            "/" | "/login/" => response(
                "200 OK",
                "Content-Type: text/html\r\n",
                &format!(
                    "<html><!--{}--><title>OctoPrint</title></html>",
                    "x".repeat(1024 * 1024)
                ),
            ),
            _ => not_found(),
        })
        .await;
        assert_eq!(scan(vec![LOCAL], &[port], LIMIT).await, Report::default());
        assert_eq!(MAX_BODY, 64 * 1024);
    }

    /// A front page that sends people somewhere else isn't followed there.
    #[tokio::test]
    async fn scan_follows_no_redirect() {
        use std::sync::atomic::{AtomicBool, Ordering};
        static ASKED: AtomicBool = AtomicBool::new(false);
        // Where the redirect points: OctoPrint's front page.
        let elsewhere = TcpListener::bind((LOCAL, 0)).await.unwrap();
        let elsewhere_port = elsewhere.local_addr().unwrap().port();
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = elsewhere.accept().await {
                ASKED.store(true, Ordering::SeqCst);
                let page = response(
                    "200 OK",
                    "Content-Type: text/html\r\n",
                    "<title>OctoPrint</title>",
                );
                let mut buf = [0u8; 1024];
                let _ = socket.read(&mut buf).await;
                let _ = socket.write_all(page.as_bytes()).await;
            }
        });
        static ELSEWHERE: std::sync::OnceLock<u16> = std::sync::OnceLock::new();
        ELSEWHERE.set(elsewhere_port).unwrap();
        let port = serve(|path| match path {
            "/api/version" => response("403 FORBIDDEN", "", "{}"),
            "/" | "/login/" => response(
                "302 FOUND",
                &format!(
                    "Location: http://127.0.0.1:{}/\r\n",
                    ELSEWHERE.get().unwrap()
                ),
                "<title>Redirecting...</title>",
            ),
            _ => not_found(),
        })
        .await;
        assert_eq!(scan(vec![LOCAL], &[port], LIMIT).await, Report::default());
        assert!(!ASKED.load(Ordering::SeqCst));
    }

    /// `scan` asks a /24 at most, whatever it is given.
    #[tokio::test]
    async fn scan_asks_256_addresses_at_most() {
        let port = serve(|path| match path {
            "/server/info" => response(
                "200 OK",
                "Content-Type: application/json\r\n",
                r#"{"result":{"klippy_state":"ready"}}"#,
            ),
            _ => not_found(),
        })
        .await;
        // Nothing listens on this port at 127.0.0.2.
        let mut hosts = vec![Ipv4Addr::new(127, 0, 0, 2); 256];
        hosts.push(LOCAL);
        assert_eq!(scan(hosts, &[port], LIMIT).await, Report::default());
        assert_eq!(scan(vec![LOCAL], &[port], LIMIT).await.found.len(), 1);
    }

    /// Moonraker on its own port and behind the web interface's is one
    /// printer, offered at the address that needs no port.
    #[tokio::test]
    async fn scan_lists_a_printer_on_two_ports_once() {
        let moonraker = |path: &str| match path {
            "/server/info" => response(
                "200 OK",
                "Content-Type: application/json\r\n",
                r#"{"result":{"klippy_state":"ready"}}"#,
            ),
            _ => not_found(),
        };
        let (first, second) = (serve(moonraker).await, serve(moonraker).await);
        assert_eq!(
            scan(vec![LOCAL], &[first, second], LIMIT).await.found,
            vec![found(
                ConnectionKind::Moonraker,
                format!("127.0.0.1:{first}")
            )]
        );
        let answers = vec![
            (LOCAL, 80, ConnectionKind::Moonraker, None),
            (LOCAL, 7125, ConnectionKind::Moonraker, None),
            (LOCAL, 5000, ConnectionKind::OctoPrint, None),
        ];
        assert_eq!(
            tidy(answers),
            vec![
                found(ConnectionKind::Moonraker, "127.0.0.1".into()),
                found(ConnectionKind::OctoPrint, "127.0.0.1:5000".into()),
            ]
        );
    }

    #[tokio::test]
    async fn scan_keeps_to_its_limit() {
        // Accepts, and never answers.
        let silent = silent_port().await;
        let answering = serve(|path| match path {
            "/server/info" => response(
                "200 OK",
                "Content-Type: application/json\r\n",
                r#"{"result":{"klippy_state":"ready"}}"#,
            ),
            _ => not_found(),
        })
        .await;
        let started = Instant::now();
        let Report { found, notes } =
            scan(vec![LOCAL], &[silent, answering], Duration::from_secs(1)).await;
        let took = started.elapsed();
        assert!(took < Duration::from_secs(2), "took {took:?}");
        assert!(took >= Duration::from_millis(900), "took {took:?}");
        // What had answered by then is still returned.
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].host, format!("127.0.0.1:{answering}"));
        // And the list says it may not be all there is.
        assert_eq!(
            notes,
            vec!["The scan stopped after 1 second, before every address was asked."]
        );
        assert_eq!(
            cut_short(Duration::from_secs(20)),
            "The scan stopped after 20 seconds, before every address was asked."
        );
    }
}
