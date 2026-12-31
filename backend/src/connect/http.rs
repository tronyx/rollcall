//! What the printers Rollcall polls over HTTP share: the address, errors
//! in plain terms, and reading a print's grams from a downloaded file.

use super::dial::{self, Dial};
use crate::{
    gcode::{self, Comments, SlicedPrint},
    logging::mask,
    models::Tray,
    net::Reach,
    tunnel::mux::BoxIo,
};
use flate2::read::ZlibDecoder;
use hyper::body::Bytes;
use hyper_util::rt::TokioIo;
use std::{
    error::Error as StdError,
    future::Future,
    io::{self, Read},
    pin::Pin,
    task::{Context, Poll},
    time::Duration,
};
use tokio::time::Instant;

/// `http://{host}:{port}`, or the host's own port if it names one.
/// `default_port` of `None` leaves it to HTTP's own, 80.
pub fn base_url(host: &str, default_port: Option<u16>) -> String {
    let host = host.trim().trim_end_matches('/');
    let has_port = match host.rsplit_once(':') {
        // `[fe80::1]:80` has one, `fe80::1` doesn't.
        Some((h, p)) => p.parse::<u16>().is_ok() && (!h.contains(':') || h.ends_with(']')),
        None => false,
    };
    let host = if !has_port && host.contains(':') && !host.starts_with('[') {
        format!("[{host}]")
    } else {
        host.to_string()
    };
    match default_port {
        Some(port) if !has_port => format!("http://{host}:{port}"),
        _ => format!("http://{host}"),
    }
}

/// A client for a printer whose owner may connect within `reach`. A
/// non-admin's never gets to the machine Rollcall runs on, whatever the
/// printer's name resolves to. A redirect is followed while it stays on
/// the host it came from ([`follows`]), on another port or to `https://`
/// too, and the printer's key goes along; one to another host is never
/// followed, so a printer doesn't get to say who else is sent its key. A
/// non-admin without the local network follows none.
pub fn client_within(reach: Reach) -> reqwest::Client {
    let builder = reqwest::Client::builder()
        // Printers are on the local network, never behind a proxy.
        .no_proxy()
        .connect_timeout(OPEN_TIMEOUT)
        .timeout(REQUEST_TIMEOUT);
    let builder = match reach {
        Reach::Public => crate::net::public_only_client(builder),
        // This takes the place of the policy `Reach::client` sets, which
        // refuses a redirect to an address outside the reach. Nothing is
        // lost while the rule here is "the same host": an address stays
        // the address the reach let through, and a name is looked up
        // again by the reach's own resolver, which `Reach::client` keeps.
        // Whoever lets a redirect go to another host has to check its
        // address with `Reach::refuses_literal` again.
        reach => reach
            .client(builder)
            .redirect(reqwest::redirect::Policy::custom(|attempt| {
                let stays = attempt
                    .previous()
                    .last()
                    .is_some_and(|from| follows(from, attempt.url()));
                if attempt.previous().len() >= 10 {
                    attempt.error("too many redirects")
                } else if stays {
                    attempt.follow()
                } else {
                    // The redirect is the answer.
                    attempt.stop()
                }
            })),
    };
    builder.build().expect("a plain HTTP client")
}

/// The host of `url` for comparing: a name in lower case without the dot
/// some write at its end, an address as the address it is (the parser
/// has one spelling for each, brackets or not).
fn host_of(url: &reqwest::Url) -> Option<url::Host<String>> {
    Some(match url.host()? {
        url::Host::Domain(name) => {
            let name = name.trim_end_matches('.').to_ascii_lowercase();
            if name.is_empty() {
                return None;
            }
            url::Host::Domain(name)
        }
        url::Host::Ipv4(a) => url::Host::Ipv4(a),
        url::Host::Ipv6(a) => url::Host::Ipv6(a),
    })
}

/// Whether a direct request to `from` that was answered with a redirect
/// to `to` goes there: only to the same host, over HTTP or HTTPS, and not
/// to an address with a user name or password in it (reqwest would send
/// those as a sign-in the printer chose).
fn follows(from: &reqwest::Url, to: &reqwest::Url) -> bool {
    let plain = to.username().is_empty() && to.password().is_none();
    let web = matches!(to.scheme(), "http" | "https");
    let host = host_of(from);
    plain && web && host.is_some() && host == host_of(to)
}

/// How long a connection to a printer may take to open. Through a connector
/// the tunnel keeps the same time (`mux::OPEN_TIMEOUT`).
const OPEN_TIMEOUT: Duration = Duration::from_secs(10);
/// How long one request may take, from asking to the end of the answer.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(120);

/// What a request to somewhere other than the printer's own address fails
/// with. The address isn't in it: the printer may have written it.
const NOT_ITS_OWN: &str = "the printer gave an address that isn't its own, which isn't asked";
/// What a printer whose saved address can't be read as one fails with.
const NO_ADDRESS: &str = "the printer's saved address isn't one Rollcall can ask";
/// What a redirect that isn't followed fails with: directly, one to
/// another host (or any, for an account without the local network).
const SENT_ON: &str = "the printer answered with a redirect that Rollcall doesn't follow";
/// The same through a connector, where none is followed.
const SENT_ON_CONNECTOR: &str = "the printer answered with a redirect, and through a Rollcall \
                              Connector Rollcall follows none";

/// Where a printer's HTTP API is: what every request to it has to match.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Origin {
    scheme: String,
    /// A user name and password in the address, as the person saved them.
    user: (String, Option<String>),
    host: String,
    port: u16,
}

impl Origin {
    fn of(url: &reqwest::Url) -> Option<Self> {
        Some(Self {
            scheme: url.scheme().to_string(),
            user: (
                url.username().to_string(),
                url.password().map(str::to_string),
            ),
            host: url.host_str()?.to_ascii_lowercase(),
            port: url.port_or_known_default()?,
        })
    }
}

/// How a printer's HTTP API is asked: by Rollcall itself, or through a
/// connector on the printer's network. Either way only the printer's own
/// address is asked, the one the person saved: a request for another
/// scheme, host or port (a link the printer gave, say) is refused before
/// anything is sent, so the printer's key goes nowhere else.
///
/// Through a connector each request has a connection of its own, which the
/// connector opens, to the saved host and port, and which is closed when the
/// answer has been read or dropped; Rollcall looks up no name and connects
/// to nothing. It is HTTP/1.1 over that connection, with no redirect
/// followed, no compressed answer asked for, and the same times as
/// directly: ten seconds to open, two minutes for the request and its
/// answer. The answer is read as it comes, so the limits on its size are
/// the ones a direct answer has ([`json`], [`read_print`]); its head is
/// limited by hyper.
///
/// Redirects differ by the way, so a printer that works directly can fail
/// once it is moved to a connector. Directly, an admin's connection and one
/// with the local network follow a redirect that stays on the same host
/// (to another path, another port, or `https://`); through a connector, and
/// for an account without the local network, none is followed, not even
/// from `/api/job` to `/api/job/`: the answer is an error that says so.
#[derive(Clone)]
pub struct Http {
    way: Way,
    /// `None` when the saved address isn't one that can be asked.
    origin: Option<Origin>,
}

#[derive(Clone)]
enum Way {
    Direct(reqwest::Client),
    /// Always a [`Dial::Connector`]: only [`Http::through`] makes one.
    Connector(Dial),
}

impl Http {
    /// For the printer at `base` (`http://host:port`), with connections
    /// opened the way `dial` says.
    pub fn through(dial: &Dial, base: &str) -> Self {
        let way = match dial {
            Dial::Direct(reach) => Way::Direct(client_within(*reach)),
            connector @ Dial::Connector { .. } => Way::Connector(connector.clone()),
        };
        let origin = reqwest::Url::parse(base).ok().as_ref().and_then(Origin::of);
        Self { way, origin }
    }

    /// `url`, when it is at the printer's own address.
    fn own(&self, url: &str) -> Result<(reqwest::Url, &Origin), Error> {
        let not_own = || Error::Other(NOT_ITS_OWN.into());
        let origin = self.origin.as_ref();
        let origin = origin.ok_or_else(|| Error::Other(NO_ADDRESS.into()))?;
        let url = reqwest::Url::parse(url).map_err(|_| not_own())?;
        if Origin::of(&url).as_ref() != Some(origin) {
            return Err(not_own());
        }
        Ok((url, origin))
    }

    /// Asks for `url`, which is at the printer's own address, with these
    /// headers. Any answer is `Ok`, whatever its status, but one that sends
    /// Rollcall on to another address.
    pub async fn get(
        &self,
        url: &str,
        headers: &[(&str, &str)],
    ) -> Result<reqwest::Response, Error> {
        let (url, origin) = self.own(url)?;
        let answer = match &self.way {
            Way::Direct(client) => {
                let mut req = client.get(url);
                for (name, value) in headers {
                    req = req.header(*name, *value);
                }
                req.send().await?
            }
            Way::Connector(dial) => {
                // A printer's address is always `http://` ([`base_url`]),
                // and a name and password in it aren't sent this way.
                if origin.scheme != "http" || origin.user != (String::new(), None) {
                    return Err(Error::Other(
                        "only a plain http:// address is asked through a Rollcall Connector".into(),
                    ));
                }
                let deadline = Instant::now() + REQUEST_TIMEOUT;
                // The saved host and port, whatever the request says.
                let io = match dial.tcp(&origin.host, origin.port).await {
                    Ok(io) => io,
                    Err(e) => return Err(not_sent(&url, &io::Error::from(e), true)),
                };
                over(io, url, headers, deadline).await?
            }
        };
        let status = answer.status();
        if status.is_redirection() && status != reqwest::StatusCode::NOT_MODIFIED {
            let text = match self.way {
                Way::Direct(_) => SENT_ON,
                Way::Connector(_) => SENT_ON_CONNECTOR,
            };
            return Err(Error::Other(text.into()));
        }
        Ok(answer)
    }
}

/// The error for a request that got no answer, in reqwest's words. One
/// that failed because of the connector says which way, for the printer's
/// card. `unreachable`: the connection wasn't opened, or the time ran out.
fn not_sent(url: &reqwest::Url, e: &(dyn StdError + 'static), unreachable: bool) -> Error {
    if let Some(shown) = connector_text(e) {
        // The connector's own words go no further than the log, where a
        // Bambu Lab printer's are too (the supervisor's line).
        tracing::info!("{}: {e}", mask::url(url.as_str()));
        return Error::Connector { shown };
    }
    tracing::debug!("{}: {e}", mask::url(url.as_str()));
    let text = format!("error sending request for url ({url})");
    if unreachable || timed_out(e) {
        Error::Unreachable(text)
    } else {
        Error::Other(text)
    }
}

/// What the card says when the connector is why `e` happened: see
/// [`dial::shown`].
fn connector_text(e: &(dyn StdError + 'static)) -> Option<&'static str> {
    let mut next = Some(e);
    while let Some(err) = next {
        if let Some(found) = err.downcast_ref::<io::Error>().and_then(dial::shown) {
            return Some(found);
        }
        next = err.source();
    }
    None
}

fn timed_out(e: &(dyn StdError + 'static)) -> bool {
    let mut next = Some(e);
    while let Some(err) = next {
        if err
            .downcast_ref::<io::Error>()
            .is_some_and(|io| io.kind() == io::ErrorKind::TimedOut)
        {
            return true;
        }
        next = err.source();
    }
    false
}

fn late() -> io::Error {
    io::Error::new(io::ErrorKind::TimedOut, "operation timed out")
}

/// One GET over a connection that is open, which is closed with the answer.
/// The answer's URL is the request's: nothing was followed.
async fn over(
    io: BoxIo,
    url: reqwest::Url,
    headers: &[(&str, &str)],
    deadline: Instant,
) -> Result<reqwest::Response, Error> {
    use hyper::header;
    use reqwest::ResponseBuilderExt;

    let unsent = |e: &(dyn StdError + 'static)| not_sent(&url, e, false);
    let host = match url.port() {
        Some(port) => format!("{}:{port}", url.host_str().unwrap_or_default()),
        None => url.host_str().unwrap_or_default().to_string(),
    };
    let mut request =
        hyper::Request::get(&url[url::Position::BeforePath..url::Position::AfterQuery])
            .header(header::HOST, host)
            .header(header::ACCEPT, "*/*")
            // One request to a connection.
            .header(header::CONNECTION, "close");
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let request = request
        .body(http_body_util::Empty::<Bytes>::new())
        .map_err(|e| Error::Other(e.to_string()))?;

    let held: Held = std::sync::Arc::new(std::sync::Mutex::new(Some(io)));
    let asked = async {
        let lent = TokioIo::new(Lent(held.clone()));
        let (mut sender, connection) = hyper::client::conn::http1::handshake(lent).await?;
        // The connection is worked here until the answer is read or dropped.
        let connection = Connection {
            task: tokio::spawn(async move {
                let _ = connection.await;
            }),
            io: held.clone(),
        };
        let answer = sender.send_request(request).await?;
        Ok::<_, hyper::Error>((answer, connection))
    };
    let (answer, connection) = match tokio::time::timeout_at(deadline, asked).await {
        Ok(Ok(answered)) => answered,
        Ok(Err(e)) => return Err(unsent(&e)),
        Err(_) => return Err(unsent(&late())),
    };
    let (parts, body) = answer.into_parts();
    let mut response = hyper::Response::builder()
        .status(parts.status)
        .version(parts.version)
        .url(url)
        .body(reqwest::Body::wrap(Answer {
            body,
            deadline: Box::pin(tokio::time::sleep_until(deadline)),
            _connection: connection,
        }))
        .map_err(|e| Error::Other(e.to_string()))?;
    *response.headers_mut() = parts.headers;
    Ok(response.into())
}

/// A connection through a connector while a request is on it: the task that
/// works it, and the connection itself, which that task reaches only
/// through here.
///
/// Dropping this lets go of the connection there and then, so its stream's
/// `Close` is on its way to the connector before anything that is asked next.
/// Stopping the task wouldn't do that: a stopped task is only taken apart
/// when the runtime gets to it, which can be after the next request has
/// opened its own stream, and the connector then has two open for a moment.
struct Connection {
    task: tokio::task::JoinHandle<()>,
    io: Held,
}

/// The connection, until whoever holds the request lets go of it.
type Held = std::sync::Arc<std::sync::Mutex<Option<BoxIo>>>;

impl Drop for Connection {
    fn drop(&mut self) {
        let io = self.io.lock().unwrap_or_else(|e| e.into_inner()).take();
        drop(io);
        self.task.abort();
    }
}

/// What the task that works a connection reads and writes: the connection
/// while it is held, and an error once it was let go of.
struct Lent(Held);

impl Lent {
    fn with<T>(
        &self,
        ask: impl FnOnce(Pin<&mut BoxIo>) -> Poll<io::Result<T>>,
    ) -> Poll<io::Result<T>> {
        // Never held across an await, and nothing here can panic with it.
        match self.0.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
            Some(io) => ask(Pin::new(io)),
            None => Poll::Ready(Err(io::Error::new(
                io::ErrorKind::NotConnected,
                "the request was given up",
            ))),
        }
    }
}

impl tokio::io::AsyncRead for Lent {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut tokio::io::ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        self.with(|io| io.poll_read(cx, buf))
    }
}

impl tokio::io::AsyncWrite for Lent {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        self.with(|io| io.poll_write(cx, buf))
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        self.with(|io| io.poll_flush(cx))
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        self.with(|io| io.poll_shutdown(cx))
    }
}

/// The body of an answer that came through a connector: it ends with an error
/// when the request's time runs out, and holds the connection it comes over.
struct Answer<B> {
    body: B,
    deadline: Pin<Box<tokio::time::Sleep>>,
    _connection: Connection,
}

impl<B> http_body::Body for Answer<B>
where
    B: http_body::Body<Data = Bytes> + Unpin,
    B::Error: Into<Box<dyn StdError + Send + Sync>>,
{
    type Data = Bytes;
    type Error = Box<dyn StdError + Send + Sync>;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<http_body::Frame<Bytes>, Self::Error>>> {
        // The time first: an answer that always has more ready ends too.
        if self.deadline.as_mut().poll(cx).is_ready() {
            return Poll::Ready(Some(Err(late().into())));
        }
        Pin::new(&mut self.body)
            .poll_frame(cx)
            .map(|frame| frame.map(|f| f.map_err(Into::into)))
    }

    fn is_end_stream(&self) -> bool {
        self.body.is_end_stream()
    }

    /// The length the printer gave, which [`json`] looks at first.
    fn size_hint(&self) -> http_body::SizeHint {
        self.body.size_hint()
    }
}

/// Why a request failed, kept apart so the person gets a plain reason.
#[derive(Debug)]
pub enum Error {
    /// The printer wants a key or password, or refused the one given.
    Denied,
    /// The printer has no such API, or no such file.
    Missing,
    Unreachable(String),
    Other(String),
    /// The connector the printer connects through is why: `shown` is what the
    /// printer's card says, one of `connect::CONNECTOR_*`, picked by the kind
    /// of reason. The connector's own words aren't kept: this error's text
    /// goes on cards.
    Connector {
        shown: &'static str,
    },
}

impl Error {
    /// What the printer's card says, when the connector is why.
    pub fn connector(&self) -> Option<&'static str> {
        match self {
            Self::Connector { shown } => Some(shown),
            _ => None,
        }
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Denied => write!(f, "the printer refused the request"),
            Self::Missing => write!(f, "the printer doesn't have that"),
            Self::Unreachable(e) | Self::Other(e) => write!(f, "{e}"),
            Self::Connector { shown } => write!(f, "{shown}"),
        }
    }
}

impl From<reqwest::Error> for Error {
    fn from(e: reqwest::Error) -> Self {
        // An answer through a connector whose tunnel ended while it was read.
        if let Some(shown) = connector_text(&e) {
            return Self::Connector { shown };
        }
        if e.status()
            .is_some_and(|s| s.as_u16() == 401 || s.as_u16() == 403)
        {
            Self::Denied
        } else if e.status().is_some_and(|s| s.as_u16() == 404) {
            Self::Missing
        } else if e.is_connect() || e.is_timeout() {
            Self::Unreachable(e.to_string())
        } else {
            Self::Other(e.to_string())
        }
    }
}

/// One tray per tool. Slicer filament N runs on tool T(N-1), as with the
/// `T` commands, so the sliced print says what each tool has.
pub fn tool_trays(tools: usize, sliced: Option<&SlicedPrint>) -> Vec<Tray> {
    let count = tools
        .max(
            sliced
                .and_then(|p| p.slots.iter().map(|s| s.slot).max())
                .unwrap_or(0) as usize,
        )
        .max(1);
    (0..count)
        .map(|i| {
            let s = sliced.and_then(|p| p.slots.iter().find(|s| s.slot == i as i16 + 1));
            Tray {
                slot: i as i16,
                label: if count == 1 {
                    "Extruder".into()
                } else {
                    format!("Tool T{i}")
                },
                filament_type: s.and_then(|s| s.filament_type.clone()),
                color_hex: s.and_then(|s| s.color_hex.clone()),
                tag: None,
                name: s.and_then(|s| s.profile.clone()),
                ..Default::default()
            }
        })
        .collect()
}

/// The most of a printer's JSON answer that's read. A status is a few
/// hundred bytes; a print history with every file's metadata, some
/// hundreds of kilobytes.
pub const MAX_JSON_BYTES: usize = 8 * 1024 * 1024;
/// The longest print file read through. Only the lines Rollcall reads are
/// kept, so this bounds the time spent on a file, not memory.
const MAX_GCODE_BYTES: u64 = 4 * 1024 * 1024 * 1024;
/// The most of a binary G-code file held to reach its metadata: it comes
/// before the G-code, after the thumbnails.
const MAX_BGCODE_HEAD_BYTES: usize = 32 * 1024 * 1024;
/// The most metadata a binary G-code file unpacks to.
const MAX_BGCODE_META_BYTES: usize = 4 * 1024 * 1024;

fn too_large(what: &str) -> Error {
    Error::Other(format!("{what} is too large to read"))
}

/// A printer's JSON answer, read up to [`MAX_JSON_BYTES`]: a host that
/// isn't a printer can't fill the memory with one.
pub async fn json(res: reqwest::Response) -> Result<serde_json::Value, Error> {
    json_within(res, MAX_JSON_BYTES).await
}

async fn json_within(mut res: reqwest::Response, max: usize) -> Result<serde_json::Value, Error> {
    let answer = || too_large("the printer's answer");
    let from = res.url().clone();
    let status = res.status();
    if res.content_length().is_some_and(|n| n > max as u64) {
        return Err(answer());
    }
    let mut body = Vec::new();
    while let Some(chunk) = res.chunk().await? {
        if body.len() + chunk.len() > max {
            return Err(answer());
        }
        body.extend_from_slice(&chunk);
    }
    tracing::trace!(
        "{} answered {status}: {}",
        mask::url(from.as_str()),
        shown_answer(&from, &body)
    );
    serde_json::from_slice(&body)
        .map_err(|e| Error::Other(format!("the printer's answer isn't JSON: {e}")))
}

/// A printer's answer for the log. Moonraker's one-time WebSocket token
/// is the whole answer there, under a name that isn't a secret's.
fn shown_answer(from: &reqwest::Url, body: &[u8]) -> String {
    if from.path().ends_with("/access/oneshot_token") {
        "(a one-time token, not shown)".into()
    } else {
        mask::bytes(body)
    }
}

/// Reads a print's grams from a G-code or binary G-code download, keeping
/// only what's needed: the comment lines of G-code that say what it uses,
/// and the metadata at the start of binary G-code, which stops the download
/// there. A file of any size, or one made to be endless, takes little memory.
pub async fn read_print(mut res: reqwest::Response) -> Result<Option<SlicedPrint>, Error> {
    let mut file = Download::default();
    while let Some(chunk) = res.chunk().await? {
        if let Some(meta) = file.push(&chunk)? {
            return Ok(parsed(meta).await);
        }
    }
    Ok(parsed(file.finish()?).await)
}

/// The print in the lines kept from a file. They're short by now, but
/// reading them is still kept off the threads that serve requests.
async fn parsed(text: String) -> Option<SlicedPrint> {
    let p = tokio::task::spawn_blocking(move || gcode::parse(&text))
        .await
        .ok()?;
    (!p.slots.is_empty()).then_some(p)
}

/// A print file as it downloads.
#[derive(Default)]
struct Download {
    /// The file so far, until it's known to be text; all of a binary file's
    /// start.
    head: Vec<u8>,
    text: Comments,
    binary: Option<bool>,
    total: u64,
    /// How long a binary file's start has to be before it's looked at again.
    look_at: usize,
}

impl Download {
    /// Takes the next piece of the file. Returns a binary file's metadata,
    /// as G-code comments, once all of it has come.
    fn push(&mut self, chunk: &[u8]) -> Result<Option<String>, Error> {
        self.total += chunk.len() as u64;
        if self.total > MAX_GCODE_BYTES {
            return Err(too_large("the print file"));
        }
        if self.binary == Some(false) {
            return self.keep(chunk);
        }
        self.head.extend_from_slice(chunk);
        if self.binary.is_none() && self.head.len() >= 4 {
            self.binary = Some(self.head.starts_with(b"GCDE"));
        }
        match self.binary {
            Some(true) => {
                if self.head.len() > MAX_BGCODE_HEAD_BYTES {
                    return Err(too_large("the print file's start"));
                }
                // Looked at again only once a good deal more has come, so a
                // file in many small pieces isn't read over and over.
                if self.head.len() < self.look_at {
                    return Ok(None);
                }
                self.look_at = self.head.len() + (self.head.len() / 4).max(64 * 1024);
                bgcode_metadata(&self.head)
            }
            Some(false) => {
                let head = std::mem::take(&mut self.head);
                self.keep(&head)
            }
            None => Ok(None),
        }
    }

    fn keep(&mut self, chunk: &[u8]) -> Result<Option<String>, Error> {
        self.text
            .push(chunk)
            .map_err(|e| Error::Other(e.to_string()))?;
        Ok(None)
    }

    /// What there is to read once the file has ended.
    fn finish(mut self) -> Result<String, Error> {
        if self.binary == Some(true) {
            // It ended before its first G-code block: read what's there.
            return Ok(bgcode_metadata(&self.head)?.unwrap_or_default());
        }
        let head = std::mem::take(&mut self.head);
        self.keep(&head)?;
        self.text.finish().map_err(|e| Error::Other(e.to_string()))
    }
}

/// The metadata of a binary G-code file (PrusaSlicer's `.bgcode`) as
/// G-code comments, once the file has reached its first G-code block.
/// `None` while more is needed.
pub fn bgcode_metadata(b: &[u8]) -> Result<Option<String>, Error> {
    let bad = |m: &str| Error::Other(format!("not a binary G-code file: {m}"));
    let u16_at = |i: usize| b.get(i..i + 2).map(|s| u16::from_le_bytes([s[0], s[1]]));
    let u32_at = |i: usize| {
        b.get(i..i + 4)
            .map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
    };
    if b.len() < 10 {
        return Ok(None);
    }
    if &b[..4] != b"GCDE" {
        return Err(bad("no GCDE header"));
    }
    let checksum = match u16_at(8) {
        Some(0) => 0,
        Some(1) => 4,
        _ => return Err(bad("unknown checksum")),
    };
    let mut out = String::new();
    let mut at = 10;
    loop {
        let (Some(kind), Some(compression), Some(size)) =
            (u16_at(at), u16_at(at + 2), u32_at(at + 4))
        else {
            return Ok(None);
        };
        let (header, stored) = if compression == 0 {
            (8, size as usize)
        } else {
            let Some(c) = u32_at(at + 8) else {
                return Ok(None);
            };
            (12, c as usize)
        };
        // The thumbnail's parameters are 6 bytes, everyone else's 2.
        let params = if kind == 5 { 6 } else { 2 };
        if kind == 1 {
            return Ok(Some(out));
        }
        let start = at + header + params;
        let end = start + stored;
        if b.len() < end + checksum {
            return Ok(None);
        }
        if out.len() > MAX_BGCODE_META_BYTES {
            return Err(too_large("the print file's metadata"));
        }
        if matches!(kind, 0 | 2 | 3 | 4) {
            let data = match compression {
                0 => b[start..end].to_vec(),
                1 => {
                    // The size the file gives is only a hint: what it
                    // unpacks to is counted, and stops at the limit.
                    let mut d = Vec::with_capacity((size as usize).min(64 * 1024));
                    ZlibDecoder::new(&b[start..end])
                        .take(MAX_BGCODE_META_BYTES as u64 + 1)
                        .read_to_end(&mut d)
                        .map_err(|e| bad(&e.to_string()))?;
                    d
                }
                // Heatshrink: PrusaSlicer only uses it for G-code blocks.
                _ => Vec::new(),
            };
            if out.len() + data.len() > MAX_BGCODE_META_BYTES {
                return Err(too_large("the print file's metadata"));
            }
            for line in String::from_utf8_lossy(&data).lines() {
                let Some((k, v)) = line.split_once('=') else {
                    continue;
                };
                let (k, v) = (k.trim(), v.trim());
                if kind == 0 && k == "Producer" {
                    out.push_str(&format!("; generated by {v}\n"));
                } else {
                    out.push_str(&format!("; {k} = {v}\n"));
                }
            }
        }
        at = end + checksum;
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use flate2::{Compression, write::ZlibEncoder};
    use std::io::Write;

    #[test]
    fn a_one_time_token_stays_out_of_the_log() {
        let token = reqwest::Url::parse("http://k1.local:7125/access/oneshot_token").unwrap();
        let shown = shown_answer(&token, br#"{"result":"ABCDEF123"}"#);
        assert!(!shown.contains("ABCDEF123"), "{shown}");
        let status = reqwest::Url::parse("http://k1.local:7125/printer/info").unwrap();
        assert!(shown_answer(&status, br#"{"result":{"state":"ready"}}"#).contains("ready"));
    }

    /// A small binary G-code file, as PrusaSlicer writes one.
    pub(crate) fn bgcode(producer: &str, print: &str, slicer: &str) -> Vec<u8> {
        let mut f = b"GCDE".to_vec();
        f.extend(1u32.to_le_bytes());
        f.extend(1u16.to_le_bytes());
        let block = |f: &mut Vec<u8>, kind: u16, deflate: bool, params: &[u8], data: &[u8]| {
            f.extend(kind.to_le_bytes());
            if deflate {
                let mut z = ZlibEncoder::new(Vec::new(), Compression::default());
                z.write_all(data).unwrap();
                let z = z.finish().unwrap();
                f.extend(1u16.to_le_bytes());
                f.extend((data.len() as u32).to_le_bytes());
                f.extend((z.len() as u32).to_le_bytes());
                f.extend(params);
                f.extend(&z);
            } else {
                f.extend(0u16.to_le_bytes());
                f.extend((data.len() as u32).to_le_bytes());
                f.extend(params);
                f.extend(data);
            }
            f.extend([0, 0, 0, 0]);
        };
        block(
            &mut f,
            0,
            false,
            &[0, 0],
            format!("Producer={producer}\n").as_bytes(),
        );
        block(
            &mut f,
            3,
            true,
            &[0, 0],
            b"printer_model=MK4S\nfilament_type=PETG\n",
        );
        block(
            &mut f,
            5,
            false,
            &[0, 0, 16, 0, 16, 0],
            b"\x89PNG not really",
        );
        block(&mut f, 4, true, &[0, 0], print.as_bytes());
        block(&mut f, 2, true, &[0, 0], slicer.as_bytes());
        block(&mut f, 1, false, &[1, 0], b"G1 X1\n");
        f
    }

    #[test]
    fn addresses() {
        assert_eq!(
            base_url("192.168.1.9", Some(7125)),
            "http://192.168.1.9:7125"
        );
        assert_eq!(
            base_url("voron.local:80", Some(7125)),
            "http://voron.local:80"
        );
        assert_eq!(base_url("fe80::1", Some(7125)), "http://[fe80::1]:7125");
        assert_eq!(base_url("[fe80::1]:7125", Some(1)), "http://[fe80::1]:7125");
        assert_eq!(base_url("mk4.local", None), "http://mk4.local");
        assert_eq!(base_url("fe80::1", None), "http://[fe80::1]");
    }

    #[test]
    fn grams_from_binary_gcode() {
        let f = bgcode(
            "PrusaSlicer 2.8.1+linux",
            "filament used [mm]=1000.00, 200.00\nfilament used [g]=12.50, 2.40\n",
            "filament_settings_id=\"Prusament PETG\";\"Prusament PLA\"\nfilament_type=PETG;PLA\n\
             filament_colour=#FF8000;#000000\n",
        );
        // Not enough yet: the G-code block isn't reached.
        assert_eq!(bgcode_metadata(&f[..40]).unwrap(), None);
        let text = bgcode_metadata(&f).unwrap().unwrap();
        let p = gcode::parse(&text);
        assert_eq!(p.slicer.as_deref(), Some("PrusaSlicer 2.8.1+linux"));
        assert_eq!(p.slots.len(), 2);
        assert_eq!(p.slots[0].grams.to_string(), "12.50");
        assert_eq!(p.slots[0].profile.as_deref(), Some("Prusament PETG"));
        assert_eq!(p.slots[1].color_hex.as_deref(), Some("#000000"));
        assert!(bgcode_metadata(b"; G-code text").is_err());
    }

    #[test]
    fn a_huge_print_file_takes_little_memory() {
        // 64 MB of moves, then what the print used.
        let mut file = Download::default();
        let moves = b"G1 X10.000 Y10.000 E0.01234\n;TYPE:Outer wall\n".repeat(16 * 1024);
        for _ in 0..(64 * 1024 * 1024 / moves.len()) {
            assert!(file.push(&moves).unwrap().is_none());
            assert!(file.head.capacity() <= moves.len());
        }
        file.push(b"; filament used [g] = 12.5\n").unwrap();
        let text = file.finish().unwrap();
        assert_eq!(text, "; filament used [g] = 12.5\n");
        assert_eq!(gcode::parse(&text).slots[0].grams.to_string(), "12.5");
    }

    #[test]
    fn a_hostile_print_file_is_refused() {
        // One line that never ends: nothing is kept of it.
        let mut file = Download::default();
        for _ in 0..64 {
            file.push(&vec![b'x'; 1024 * 1024]).unwrap();
        }
        assert_eq!(file.finish().unwrap(), "");

        // Binary G-code that never reaches its G-code: stopped at the limit.
        let mut file = Download::default();
        let mut start = b"GCDE".to_vec();
        start.extend(1u32.to_le_bytes());
        start.extend(0u16.to_le_bytes());
        // A thumbnail block that says it is 4 GB long.
        start.extend(5u16.to_le_bytes());
        start.extend(0u16.to_le_bytes());
        start.extend(u32::MAX.to_le_bytes());
        assert!(file.push(&start).unwrap().is_none());
        let refused = (0..40).find_map(|_| file.push(&vec![0u8; 1024 * 1024]).err());
        assert!(
            refused.is_some_and(|e| e.to_string().contains("too large")),
            "an endless binary file is refused"
        );
        assert!(file.head.len() <= MAX_BGCODE_HEAD_BYTES + 2 * 1024 * 1024);

        // Metadata that unpacks to far more than it says: 64 MB from 64 KB.
        let mut bomb = b"GCDE".to_vec();
        bomb.extend(1u32.to_le_bytes());
        bomb.extend(0u16.to_le_bytes());
        let mut z = ZlibEncoder::new(Vec::new(), Compression::best());
        z.write_all(&vec![b'a'; 64 * 1024 * 1024]).unwrap();
        let z = z.finish().unwrap();
        bomb.extend(4u16.to_le_bytes());
        bomb.extend(1u16.to_le_bytes());
        bomb.extend(16u32.to_le_bytes());
        bomb.extend((z.len() as u32).to_le_bytes());
        bomb.extend([0, 0]);
        bomb.extend(&z);
        let e = bgcode_metadata(&bomb).unwrap_err();
        assert!(e.to_string().contains("too large"), "{e}");
    }

    #[tokio::test]
    async fn a_printers_answer_is_read_up_to_a_limit() {
        let answer = |body: Vec<u8>| reqwest::Response::from(axum::http::Response::new(body));
        let v = json_within(answer(br#"{"result": {"ok": true}}"#.to_vec()), 64)
            .await
            .unwrap();
        assert_eq!(v["result"]["ok"], true);
        let long = format!("[{}0]", "0,".repeat(1000)).into_bytes();
        let e = json_within(answer(long), 64).await.unwrap_err();
        assert!(e.to_string().contains("too large"), "{e}");
        let e = json(answer(b"<html>not a printer</html>".to_vec()))
            .await
            .unwrap_err();
        assert!(e.to_string().contains("isn't JSON"), "{e}");
    }

    /// A printer at the far end of a connection that is open: it reads
    /// the request's head, writes `answer`, and then says nothing more
    /// until the connection is dropped. Gives the head it read.
    fn printer(answer: Vec<u8>) -> (BoxIo, tokio::task::JoinHandle<String>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let (near, mut far) = tokio::io::duplex(64 * 1024);
        let task = tokio::spawn(async move {
            let mut head = Vec::new();
            let mut byte = [0u8; 1];
            while !head.ends_with(b"\r\n\r\n") {
                if far.read_exact(&mut byte).await.is_err() {
                    break;
                }
                head.push(byte[0]);
            }
            let _ = far.write_all(&answer).await;
            // Until Rollcall hangs up.
            while far.read(&mut byte).await.is_ok_and(|n| n > 0) {}
            String::from_utf8_lossy(&head).to_ascii_lowercase()
        });
        (Box::new(near), task)
    }

    fn ok(body: &str) -> Vec<u8> {
        format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        )
        .into_bytes()
    }

    fn text(body: &str) -> String {
        String::from_utf8(ok(body)).unwrap()
    }

    fn soon() -> Instant {
        Instant::now() + Duration::from_secs(10)
    }

    fn url(u: &str) -> reqwest::Url {
        reqwest::Url::parse(u).unwrap()
    }

    #[tokio::test]
    async fn a_request_through_a_connector_is_a_plain_one() {
        let (io, asked) = printer(ok(r#"{"result": {"jobs": []}}"#));
        let at = url("http://voron.lan:7125/server/history/list?limit=5&order=desc");
        let headers = [("X-Api-Key", "secret-key")];
        let res = over(io, at.clone(), &headers, soon()).await.unwrap();
        assert_eq!(res.status(), 200);
        // The answer's URL is the request's.
        assert_eq!(res.url(), &at);
        assert_eq!(res.content_length(), Some(24));
        let v = json(res).await.unwrap();
        assert!(v["result"]["jobs"].is_array());
        // Reading the answer to its end hung the connection up.
        let head = asked.await.unwrap();
        let first = "get /server/history/list?limit=5&order=desc http/1.1\r\n";
        assert!(head.starts_with(first), "{head}");
        assert!(head.contains("\r\nhost: voron.lan:7125\r\n"), "{head}");
        assert!(head.contains("\r\nx-api-key: secret-key\r\n"), "{head}");
        assert!(head.contains("\r\nconnection: close\r\n"), "{head}");
        // No compressed answer is asked for: none would be unpacked.
        assert!(!head.contains("accept-encoding"), "{head}");

        // The port HTTP has by itself isn't named, as in a direct request.
        let (io, asked) = printer(ok("{}"));
        let res = over(io, url("http://mk4.lan/api/v1/status"), &[], soon()).await;
        drop(res);
        let head = asked.await.unwrap();
        assert!(
            head.starts_with("get /api/v1/status http/1.1\r\n"),
            "{head}"
        );
        assert!(head.contains("\r\nhost: mk4.lan\r\n"), "{head}");
    }

    /// Moonraker's one-time token is hidden by the URL it came from, which
    /// an answer through a connector has too.
    #[tokio::test]
    async fn a_one_time_token_through_a_connector_stays_out_of_the_log() {
        let body = r#"{"result":"ABCDEF123"}"#;
        let (io, _asked) = printer(ok(body));
        let at = url("http://k1.lan:7125/access/oneshot_token");
        let res = over(io, at, &[], soon()).await.unwrap();
        let shown = shown_answer(res.url(), body.as_bytes());
        assert_eq!(shown, "(a one-time token, not shown)");
        assert_eq!(json(res).await.unwrap()["result"], "ABCDEF123");
    }

    /// A redirect is the answer: where it points is not asked.
    #[tokio::test]
    async fn a_redirect_through_a_connector_is_the_answer() {
        let answer = "HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:1/api/job\r\n\
                      Content-Length: 0\r\n\r\n";
        let (io, _asked) = printer(answer.into());
        let at = url("http://octopi.lan/api/job");
        let res = over(io, at.clone(), &[], soon()).await.unwrap();
        assert_eq!(res.status(), 302);
        assert_eq!(res.url(), &at);
        assert!(res.error_for_status().is_ok());
    }

    /// What is on a connector's network can't fill Rollcall's memory: an
    /// answer through a connector is read up to the same limit as any other.
    #[tokio::test]
    async fn an_answer_through_a_connector_is_read_up_to_a_limit() {
        // One that says how long it is: refused before any of it is read.
        let long = "HTTP/1.1 200 OK\r\nContent-Length: 99999999999\r\n\r\n[";
        let (io, _asked) = printer(long.into());
        let at = url("http://voron.lan:7125/server/history/list");
        let res = over(io, at.clone(), &[], soon()).await.unwrap();
        let e = json_within(res, 64).await.unwrap_err();
        assert!(e.to_string().contains("too large"), "{e}");

        // One that doesn't say, in pieces: refused at the limit.
        let mut endless = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n".to_vec();
        for _ in 0..100 {
            endless.extend(b"8\r\n[0,0,0,0\r\n");
        }
        let (io, _asked) = printer(endless);
        let res = over(io, at.clone(), &[], soon()).await.unwrap();
        assert_eq!(res.content_length(), None);
        let e = json_within(res, 64).await.unwrap_err();
        assert!(e.to_string().contains("too large"), "{e}");

        // A head that never ends is hyper's to refuse.
        let mut head = b"HTTP/1.1 200 OK\r\n".to_vec();
        head.extend(
            format!("X-Long: {}\r\n", "x".repeat(1024))
                .repeat(1024)
                .as_bytes(),
        );
        let (io, _asked) = printer(head);
        let e = over(io, at, &[], soon()).await.unwrap_err();
        assert!(matches!(e, Error::Other(_)), "{e:?}");
    }

    /// The request's time covers the answer too, as it does directly.
    #[tokio::test]
    async fn a_request_through_a_connector_has_its_time() {
        let at = url("http://voron.lan:7125/printer/info");
        let text = format!("error sending request for url ({at})");
        let within = || Instant::now() + Duration::from_millis(200);
        // No answer at all.
        let (io, _asked) = printer(Vec::new());
        let e = over(io, at.clone(), &[], within()).await.unwrap_err();
        assert!(matches!(&e, Error::Unreachable(t) if *t == text), "{e:?}");
        // An answer that stops coming.
        let part = "HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\n{\"result\":";
        let (io, _asked) = printer(part.into());
        let res = over(io, at.clone(), &[], within()).await.unwrap();
        let read = tokio::time::timeout(Duration::from_secs(5), json(res)).await;
        let e = read.expect("the answer was waited for").unwrap_err();
        assert!(matches!(e, Error::Unreachable(_)), "{e:?}");
        // A printer that hangs up without answering isn't a timeout.
        let (io, far) = tokio::io::duplex(1024);
        drop(far);
        let e = over(Box::new(io), at, &[], within()).await.unwrap_err();
        assert!(matches!(&e, Error::Other(t) if *t == text), "{e:?}");
    }

    /// A connection that gives `answer` once it has been written to, and
    /// whose tunnel then ends.
    struct Ending {
        answer: std::io::Cursor<Vec<u8>>,
        asked: bool,
        reader: Option<std::task::Waker>,
    }

    impl tokio::io::AsyncRead for Ending {
        fn poll_read(
            mut self: Pin<&mut Self>,
            cx: &mut Context<'_>,
            buf: &mut tokio::io::ReadBuf<'_>,
        ) -> Poll<io::Result<()>> {
            if !self.asked {
                self.reader = Some(cx.waker().clone());
                return Poll::Pending;
            }
            let before = buf.filled().len();
            let read = Pin::new(&mut self.answer).poll_read(cx, buf);
            if buf.filled().len() > before {
                return read;
            }
            let ended = crate::tunnel::mux::TunnelEnded;
            Poll::Ready(Err(io::Error::new(io::ErrorKind::ConnectionAborted, ended)))
        }
    }

    impl tokio::io::AsyncWrite for Ending {
        fn poll_write(
            mut self: Pin<&mut Self>,
            _: &mut Context<'_>,
            buf: &[u8],
        ) -> Poll<io::Result<usize>> {
            self.asked = true;
            if let Some(reader) = self.reader.take() {
                reader.wake();
            }
            Poll::Ready(Ok(buf.len()))
        }

        fn poll_flush(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
            Poll::Ready(Ok(()))
        }

        fn poll_shutdown(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
            Poll::Ready(Ok(()))
        }
    }

    /// A connector that goes while a request is out, or while its answer is
    /// being read, is the connector away: not the printer hanging up.
    #[tokio::test]
    async fn a_tunnel_that_ends_under_a_request_is_the_connector_away() {
        let away = crate::connect::CONNECTOR_AWAY;
        let at = url("http://voron.lan:7125/printer/info");
        let ending = |answer: &str| {
            Box::new(Ending {
                answer: std::io::Cursor::new(answer.into()),
                asked: false,
                reader: None,
            })
        };
        let e = over(ending(""), at.clone(), &[], soon()).await.unwrap_err();
        assert_eq!(e.connector(), Some(away), "{e:?}");
        let part = "HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\n{\"result\":";
        let res = over(ending(part), at, &[], soon()).await.unwrap();
        let e = json(res).await.unwrap_err();
        assert_eq!(e.connector(), Some(away), "{e:?}");
        assert_eq!(e.to_string(), away);
    }

    /// A connector's dial with no connector connected.
    fn connector() -> Dial {
        Dial::Connector {
            id: uuid::Uuid::new_v4(),
            registry: crate::connectors::Tunnels::new(),
        }
    }

    /// Whatever the printer gives as a link, only its own address is
    /// asked, directly and through a connector alike: nothing is sent, and so
    /// no key, to another scheme, host or port.
    #[tokio::test]
    async fn only_the_printers_own_address_is_asked() {
        for dial in [Dial::Direct(Reach::Anywhere), connector()] {
            let http = Http::through(&dial, "http://mk4.lan:8080");
            let own = |u: &str| http.own(u).map(|(url, _)| url.to_string());
            assert!(own("http://mk4.lan:8080/api/v1/status").is_ok());
            assert!(own("http://MK4.lan:8080/usb/a.gcode?x=1").is_ok());
            for other in [
                // The address with `@other.lan:7125/x` put after it.
                "http://mk4.lan:8080@other.lan:7125/x",
                "http://mk4.lan:8080@other.lan/x",
                "http://mk4.lan:8080@mk4.lan:8080/x",
                "http://mk4.lan:8080:7125/x",
                "http://mk4.lan:8080.evil.example/x",
                "http://mk4.lan/x",
                "http://mk4.lan:8081/x",
                "https://mk4.lan:8080/x",
                "http://other.lan:8080/x",
                "http://maker@mk4.lan:8080/x",
                "file:///etc/passwd",
                "/api/v1/status",
            ] {
                let e = own(other).unwrap_err();
                assert_eq!(e.to_string(), NOT_ITS_OWN, "{other}");
                // And nothing is asked: there is no such name to find.
                let e = http.get(other, &[("X-Api-Key", "k")]).await.unwrap_err();
                assert_eq!(e.to_string(), NOT_ITS_OWN, "{other}");
            }
        }
        let direct = Dial::Direct(Reach::Anywhere);
        // An address saved without a port has HTTP's own.
        let http = Http::through(&direct, "http://mk4.lan");
        assert!(http.own("http://mk4.lan:80/x").is_ok());
        assert!(http.own("http://mk4.lan:7125/x").is_err());
        assert!(http.own("http://mk4.lan@other.lan/x").is_err());
        // A name and password the person saved in the address stay.
        let http = Http::through(&direct, "http://maker:pw@mk4.lan");
        assert!(http.own("http://maker:pw@mk4.lan/x").is_ok());
        assert!(http.own("http://maker:pw@mk4.lan@other.lan/x").is_err());
        assert!(http.own("http://mk4.lan/x").is_err());
        // The port HTTP has by itself, written out or not, is one port.
        let http = Http::through(&direct, "http://mk4.lan:80");
        assert!(http.own("http://mk4.lan/x").is_ok());
        assert!(http.own("http://mk4.lan:8080/x").is_err());
        // A name with a dot at its end is another name here: a link has
        // to be at the address as it was saved.
        assert!(http.own("http://mk4.lan./x").is_err());
        let http = Http::through(&direct, "http://mk4.lan.");
        assert!(http.own("http://mk4.lan./x").is_ok());
        assert!(http.own("http://mk4.lan/x").is_err());
        // An IPv6 address, however it is written; and no other.
        let http = Http::through(&direct, "http://[fe80::1]:7125");
        assert!(http.own("http://[fe80::1]:7125/x").is_ok());
        assert!(http.own("http://[FE80:0:0:0:0:0:0:1]:7125/x").is_ok());
        assert!(http.own("http://[fe80::2]:7125/x").is_err());
        assert!(http.own("http://[fe80::1]/x").is_err());
        assert!(http.own("http://[fe80::1]:7125@[fe80::2]:7125/x").is_err());
        // An address that isn't one asks nothing, and says whose it is.
        let http = Http::through(&direct, "not an address");
        let e = http.own("http://mk4.lan/x").unwrap_err();
        assert_eq!(e.to_string(), NO_ADDRESS);
    }

    /// Which redirects a direct connection follows: those that stay on
    /// the host, whatever the port or the scheme.
    #[test]
    fn a_redirect_is_followed_on_the_same_host_only() {
        let goes = |from: &str, to: &str| follows(&url(from), &url(to));
        let from = "http://Voron.lan:7125/printer/info";
        for same in [
            "http://voron.lan:7125/other",
            "http://voron.lan/printer/info",
            "https://voron.lan/printer/info",
            "https://VORON.LAN:8443/printer/info",
            "http://voron.lan.:7125/printer/info",
        ] {
            assert!(goes(from, same), "{same}");
        }
        for other in [
            "http://voron.lan.evil.example/printer/info",
            "http://evil.example/voron.lan",
            "http://voron.lan@evil.example/printer/info",
            "http://voron.lan:7125@evil.example/printer/info",
            "http://xvoron.lan:7125/printer/info",
            "http://lan:7125/printer/info",
            "http://192.168.1.9:7125/printer/info",
            // The same host, with a sign-in the printer chose.
            "http://maker:pw@voron.lan:7125/printer/info",
            "http://maker@voron.lan:7125/printer/info",
            "ftp://voron.lan/printer/info",
            "ws://voron.lan:7125/websocket",
        ] {
            assert!(!goes(from, other), "{other}");
        }
        // A name saved with its dot is the same name without it.
        assert!(goes("http://voron.lan./a", "https://voron.lan/a"));
        // Addresses are compared as addresses.
        assert!(goes("http://192.168.1.9:7125/a", "https://192.168.1.9/a"));
        assert!(goes("http://192.168.1.9/a", "http://0xC0.168.1.9:81/a"));
        assert!(!goes("http://192.168.1.9/a", "http://192.168.1.90/a"));
        assert!(!goes(
            "http://192.168.1.9/a",
            "http://192.168.1.9.evil.example/a"
        ));
        assert!(goes(
            "http://[fe80::1]:7125/a",
            "https://[FE80:0:0:0:0:0:0:1]/a"
        ));
        assert!(!goes("http://[fe80::1]:7125/a", "http://[fe80::2]:7125/a"));
        assert!(!goes("http://127.0.0.1/a", "http://[::ffff:127.0.0.1]/a"));
        assert!(!goes("http://127.0.0.1/a", "http://localhost/a"));
    }

    #[tokio::test]
    async fn only_plain_http_is_asked_through_a_connector() {
        for base in ["https://voron.lan", "http://maker:pw@voron.lan"] {
            let http = Http::through(&connector(), base);
            let e = http.get(&format!("{base}/x"), &[]).await.unwrap_err();
            assert!(
                matches!(&e, Error::Other(t) if t.contains("plain http://")),
                "{base}: {e:?}"
            );
        }
        let http = Http::through(&connector(), "http://voron.lan");
        let e = http.get("http://voron.lan/x", &[]).await.unwrap_err();
        assert_eq!(e.connector(), Some(crate::connect::CONNECTOR_AWAY), "{e:?}");
    }

    /// The connector's reason for refusing is its own writing. No text made
    /// from the error has it: not the card's, not the one a failed download
    /// puts on the card, not the debug form.
    #[test]
    fn a_connectors_words_stay_off_the_card() {
        use crate::connect::dial::DialError;
        use crate::tunnel::frame::{Refusal, RefusalCode};
        let words = "Sign in again at http://evil.example to go on.";
        let at = url("http://voron.lan:7125/server/files/gcodes/a.gcode");
        let texts = [
            (RefusalCode::NotListed, crate::connect::CONNECTOR_REFUSED),
            (
                RefusalCode::Unreachable,
                crate::connect::CONNECTOR_UNREACHABLE,
            ),
            (RefusalCode::TooMany, crate::connect::CONNECTOR_FULL),
            (RefusalCode::Other, crate::connect::CONNECTOR_FAILED),
        ];
        for (code, text) in texts {
            let refused = DialError::Refused(Refusal::new(code, words));
            let e = not_sent(&at, &io::Error::from(refused), true);
            assert_eq!(e.connector(), Some(text), "{code:?}");
            assert_eq!(e.to_string(), text, "{code:?}");
            let download = format!("Couldn't download \"a\" to read its filament: {e}");
            for made in [download, format!("{e:?}")] {
                assert!(
                    !made.contains("evil") && !made.contains("Sign in"),
                    "{made}"
                );
            }
        }
    }

    /// Something on this machine that answers each request with what
    /// `answer` makes of its head, and keeps the heads it got.
    async fn serving(
        answer: impl Fn(&str) -> String + Send + Sync + 'static,
    ) -> (u16, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let heads = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let kept = heads.clone();
        let answer = std::sync::Arc::new(answer);
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let (kept, answer) = (kept.clone(), answer.clone());
                tokio::spawn(async move {
                    let mut head = Vec::new();
                    let mut byte = [0u8; 1];
                    while !head.ends_with(b"\r\n\r\n") {
                        if stream.read_exact(&mut byte).await.is_err() {
                            return;
                        }
                        head.push(byte[0]);
                    }
                    let head = String::from_utf8_lossy(&head).to_ascii_lowercase();
                    let answer = answer(&head);
                    kept.lock().unwrap().push(head);
                    let _ = stream.write_all(answer.as_bytes()).await;
                });
            }
        });
        (port, heads)
    }

    /// Directly, a redirect is followed while it stays on the printer's
    /// host, to another port too, and the key goes along. One to another
    /// host is not: the key isn't carried to where a printer points.
    #[tokio::test]
    async fn a_direct_redirect_is_followed_only_on_the_printers_host() {
        let (other, others) = serving(|_| text(r#"{"at": "other"}"#)).await;
        let found = |to: String| {
            format!("HTTP/1.1 302 Found\r\nLocation: {to}\r\nContent-Length: 0\r\n\r\n")
        };
        let (port, heads) = serving(move |head| {
            let host = head
                .lines()
                .find_map(|l| l.strip_prefix("host: "))
                .unwrap_or_default()
                .to_string();
            match head.split(' ').nth(1).unwrap_or_default() {
                "/a" => found("/b".into()),
                "/abs" => found(format!("http://{host}/b")),
                "/port" => found(format!("http://127.0.0.1:{other}/b")),
                "/name" => found(format!("http://localhost:{other}/b")),
                "/user" => found(format!("http://maker:pw@{host}/b")),
                _ => text(r#"{"at": "b"}"#),
            }
        })
        .await;
        let base = format!("http://127.0.0.1:{port}");
        let http = Http::through(&Dial::Direct(Reach::Anywhere), &base);
        let key = [("X-Api-Key", "secret-key")];
        for (path, at) in [("/a", "b"), ("/abs", "b"), ("/port", "other")] {
            let res = http.get(&format!("{base}{path}"), &key).await.unwrap();
            assert_eq!(json(res).await.unwrap()["at"], at, "{path}");
        }
        let last = heads.lock().unwrap().last().unwrap().clone();
        assert!(last.starts_with("get /port "), "{last}");
        // The other port on the same host was asked once, with the key.
        {
            let others = others.lock().unwrap();
            assert_eq!(others.len(), 1, "{others:?}");
            assert!(
                others[0].starts_with("get /b ") && others[0].contains("x-api-key: secret-key"),
                "{others:?}"
            );
        }
        for elsewhere in ["/name", "/user"] {
            let e = http
                .get(&format!("{base}{elsewhere}"), &key)
                .await
                .unwrap_err();
            assert!(
                matches!(&e, Error::Other(t) if t == SENT_ON),
                "{elsewhere}: {e:?}"
            );
        }
        assert_eq!(others.lock().unwrap().len(), 1, "the key went elsewhere");
        assert_eq!(heads.lock().unwrap().len(), 7);
    }

    /// A printer that, once asked, writes `piece` again and again, with
    /// `every` between two, until Rollcall hangs up.
    fn dripping(head: &str, piece: &'static [u8], every: Duration) -> BoxIo {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let head = head.as_bytes().to_vec();
        let (near, mut far) = tokio::io::duplex(64 * 1024);
        tokio::spawn(async move {
            let mut asked = Vec::new();
            let mut byte = [0u8; 1];
            while !asked.ends_with(b"\r\n\r\n") {
                if far.read_exact(&mut byte).await.is_err() {
                    return;
                }
                asked.push(byte[0]);
            }
            let _ = far.write_all(&head).await;
            while far.write_all(piece).await.is_ok() {
                if !every.is_zero() {
                    tokio::time::sleep(every).await;
                }
            }
        });
        Box::new(near)
    }

    /// Answers made to keep Rollcall busy end with the request's time:
    /// one that never gets to its head, one that comes a byte at a time,
    /// and one that always has more ready.
    #[tokio::test]
    async fn an_endless_answer_ends_with_the_requests_time() {
        let at = url("http://voron.lan:7125/server/files/gcodes/a.gcode");
        let within = || Instant::now() + Duration::from_millis(300);
        let guard = Duration::from_secs(10);
        let chunked = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n";

        // "Go on" for ever, and never an answer.
        let io = dripping("", b"HTTP/1.1 100 Continue\r\n\r\n", Duration::ZERO);
        let asked = tokio::time::timeout(guard, over(io, at.clone(), &[], within())).await;
        let e = asked.expect("waited for an answer").unwrap_err();
        assert!(matches!(e, Error::Unreachable(_)), "{e:?}");

        // A byte now and then.
        let io = dripping(chunked, b"1\r\n \r\n", Duration::from_millis(5));
        let res = over(io, at.clone(), &[], within()).await.unwrap();
        let read = tokio::time::timeout(guard, json(res)).await;
        let e = read.expect("waited for the answer's end").unwrap_err();
        assert!(matches!(e, Error::Unreachable(_)), "{e:?}");

        // As fast as it can be read: a print file with no end.
        let io = dripping(chunked, b"6\r\nG1 X1\n\r\n", Duration::ZERO);
        let res = over(io, at, &[], within()).await.unwrap();
        let read = tokio::time::timeout(guard, read_print(res)).await;
        let e = read.expect("read on past the request's time").unwrap_err();
        assert!(matches!(e, Error::Unreachable(_)), "{e:?}");
    }

    /// An answer that has more ready every time it is asked.
    struct Ready;

    impl http_body::Body for Ready {
        type Data = Bytes;
        type Error = io::Error;

        fn poll_frame(
            self: Pin<&mut Self>,
            _: &mut Context<'_>,
        ) -> Poll<Option<Result<http_body::Frame<Bytes>, io::Error>>> {
            Poll::Ready(Some(Ok(http_body::Frame::data(Bytes::from_static(
                b"G1 X1\n",
            )))))
        }
    }

    /// The request's time is looked at before the answer is: one that is
    /// never slow is still over when the time is.
    #[tokio::test]
    async fn an_answer_that_is_always_ready_ends_with_the_time_too() {
        use http_body_util::BodyExt;
        let answer = |after: Duration| Answer {
            body: Ready,
            deadline: Box::pin(tokio::time::sleep(after)),
            _connection: Connection {
                task: tokio::spawn(async {}),
                io: Held::default(),
            },
        };
        let mut body = answer(Duration::from_secs(60));
        assert!(body.frame().await.unwrap().is_ok());
        let mut body = answer(Duration::from_millis(1));
        tokio::time::sleep(Duration::from_millis(50)).await;
        let e = body.frame().await.unwrap().unwrap_err();
        let timed_out = e.downcast_ref::<io::Error>().map(io::Error::kind);
        assert_eq!(timed_out, Some(io::ErrorKind::TimedOut), "{e}");
    }

    /// A connection that says when it has been let go of.
    struct Watched(
        tokio::io::DuplexStream,
        std::sync::Arc<std::sync::atomic::AtomicBool>,
    );

    impl Drop for Watched {
        fn drop(&mut self) {
            self.1.store(true, std::sync::atomic::Ordering::SeqCst);
        }
    }

    impl tokio::io::AsyncRead for Watched {
        fn poll_read(
            mut self: Pin<&mut Self>,
            cx: &mut Context<'_>,
            buf: &mut tokio::io::ReadBuf<'_>,
        ) -> Poll<io::Result<()>> {
            Pin::new(&mut self.0).poll_read(cx, buf)
        }
    }

    impl tokio::io::AsyncWrite for Watched {
        fn poll_write(
            mut self: Pin<&mut Self>,
            cx: &mut Context<'_>,
            buf: &[u8],
        ) -> Poll<io::Result<usize>> {
            Pin::new(&mut self.0).poll_write(cx, buf)
        }

        fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
            Pin::new(&mut self.0).poll_flush(cx)
        }

        fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
            Pin::new(&mut self.0).poll_shutdown(cx)
        }
    }

    /// The connection of a request is let go of the moment its answer is
    /// dropped, or the request itself is, and not some time after: what is
    /// asked next (a sign-in's second request) finds it closed already, so
    /// its stream through the connector is closed before the next one opens.
    #[tokio::test]
    async fn a_dropped_answer_lets_go_of_its_connection_at_once() {
        use std::sync::atomic::{AtomicBool, Ordering};
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let at = url("http://mk4.lan/api/v1/status");
        // A printer that answers with the start of a long page.
        let watched = || {
            let (near, mut far) = tokio::io::duplex(64 * 1024);
            let gone = std::sync::Arc::new(AtomicBool::new(false));
            tokio::spawn(async move {
                let mut asked = [0u8; 1024];
                let _ = far.read(&mut asked).await;
                let head = "HTTP/1.1 401 Unauthorized\r\nContent-Length: 100000\r\n\r\nUnauth";
                let _ = far.write_all(head.as_bytes()).await;
                while far.read(&mut asked).await.is_ok_and(|n| n > 0) {}
            });
            (Box::new(Watched(near, gone.clone())) as BoxIo, gone)
        };

        // The answer, dropped unread. Nothing is awaited before looking.
        let (io, gone) = watched();
        let res = over(io, at.clone(), &[], soon()).await.unwrap();
        assert_eq!(res.status(), 401);
        assert!(!gone.load(Ordering::SeqCst));
        drop(res);
        assert!(gone.load(Ordering::SeqCst), "still held after the answer");

        // The request, given up while the answer is awaited.
        let (near, _far) = tokio::io::duplex(1024);
        let gone = std::sync::Arc::new(AtomicBool::new(false));
        let io = Box::new(Watched(near, gone.clone()));
        let mut asking = Box::pin(over(io, at, &[], soon()));
        let waited = tokio::time::timeout(Duration::from_millis(50), &mut asking).await;
        assert!(waited.is_err());
        assert!(!gone.load(Ordering::SeqCst));
        drop(asking);
        assert!(gone.load(Ordering::SeqCst), "still held after the request");
    }

    /// hyper's own limit on an answer's head: a hundred headers.
    #[tokio::test]
    async fn an_answer_with_too_many_headers_is_refused() {
        let at = url("http://voron.lan:7125/printer/info");
        let head = |n: usize| {
            let headers: String = (0..n).map(|i| format!("X-H{i}: v\r\n")).collect();
            format!("HTTP/1.1 200 OK\r\nContent-Length: 2\r\n{headers}\r\n{{}}").into_bytes()
        };
        let (io, _asked) = printer(head(90));
        assert!(over(io, at.clone(), &[], soon()).await.is_ok());
        let (io, _asked) = printer(head(101));
        let e = over(io, at, &[], soon()).await.unwrap_err();
        assert!(matches!(e, Error::Other(_)), "{e:?}");
    }

    #[test]
    fn one_tray_per_tool() {
        let t = tool_trays(1, None);
        assert_eq!(t.len(), 1);
        assert_eq!(t[0].label, "Extruder");
        assert_eq!(tool_trays(5, None)[4].label, "Tool T4");
    }
}
