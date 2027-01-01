//! The tunnel to Rollcall, held open.
//!
//! [`run`] connects to `{address}/api/connector/tunnel` with the connector's
//! key, says hello, sends the list, and then serves what Rollcall asks for
//! through [`crate::relay`]. When the connection is lost it waits and connects
//! again by itself: 6 seconds at first, twice as long each time up to 5 minutes,
//! and never sooner than Rollcall says (`Retry-After`). It stops trying when
//! Rollcall says this connector was removed or is too old, until it is paired
//! again.
//!
//! How the connection is made is a [`Transport`]'s: TLS, always, outside
//! tests.

use crate::list::{self, Gate};
use crate::pair;
use crate::relay::{self, Controls};
use crate::slices::Slices;
use crate::state::{Store, is_key};
use futures_util::stream::{SplitSink, SplitStream};
use futures_util::{Sink, SinkExt, Stream, StreamExt};
use rollcall_link::tunnel::frame::{Hello, ListEntry, MAX_FRAME, PROTOCOL};
use rollcall_link::tunnel::mux::{BoxIo, Ended, Handshake, Mux, greet};
use std::fmt;
use std::future::Future;
use std::io;
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Context, Poll};
use std::time::{Duration, SystemTime};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpStream;
use tokio::sync::watch;
use tokio::time::Instant;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::header::{AUTHORIZATION, RETRY_AFTER};
use tokio_tungstenite::tungstenite::http::{HeaderMap, HeaderValue};
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
use tokio_tungstenite::tungstenite::protocol::{CloseFrame, WebSocketConfig};
use tokio_tungstenite::tungstenite::{self, Message};
use tokio_util::sync::CancellationToken;
use url::Url;

/// The first wait before connecting again. Rollcall takes 10 connections a
/// minute from one connector, so no two are ever closer than this.
pub const FIRST_WAIT: Duration = Duration::from_secs(6);
/// The longest wait, before the part that chance adds.
pub const LONGEST_WAIT: Duration = Duration::from_secs(300);
/// The longest `Retry-After` that is kept to as it is.
const LONGEST_RETRY_AFTER: Duration = Duration::from_secs(3600);
/// A tunnel that held this long was a working one: the waits start over.
const STEADY: Duration = Duration::from_secs(60);
/// With nothing heard from Rollcall for this long, the connection is taken
/// as lost. Rollcall pings every 20 seconds.
pub const SILENCE: Duration = Duration::from_secs(60);
/// How long reaching Rollcall may take, TLS included.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);
/// How long Rollcall may take to answer the WebSocket request.
const UPGRADE_TIMEOUT: Duration = Duration::from_secs(15);
/// How long a close waits for Rollcall to take it.
const CLOSE_TIMEOUT: Duration = Duration::from_secs(2);
/// How long the tunnel waits for the slices kept here to go first.
const SLICES_TIMEOUT: Duration = Duration::from_secs(15);

/// What the connector's page says while the connector waits to connect again.
pub mod reason {
    pub const UNREACHABLE: &str = "The Rollcall Connector couldn't reach Rollcall.";
    pub const CERTIFICATE: &str =
        "Rollcall's certificate isn't one this Rollcall Connector trusts.";
    pub const TRUST: &str = "The saved copy of Rollcall's certificate can't be read.";
    pub const NOT_HTTPS: &str = "Rollcall's address must start with https://. The Rollcall Connector never connects without HTTPS.";
    pub const NOT_ROLLCALL: &str = "What answered at Rollcall's address isn't Rollcall, or is a version without Rollcall Connectors.";
    pub const NOT_ANSWERING: &str = "Rollcall isn't answering.";
    pub const REFUSED: &str = "Something at Rollcall's address refused the Rollcall Connector before it reached Rollcall (401). If a sign-in page or a proxy is in front of Rollcall, let /api/connector through it.";
    pub const BUSY: &str = "Rollcall asked the Rollcall Connector to wait.";
    pub const LOST: &str = "The connection to Rollcall was lost.";
    pub const QUIET: &str = "Rollcall stopped answering.";
    pub const RESTART: &str = "Rollcall is restarting.";
    pub const RESTORED: &str = "Rollcall restored a backup.";
    pub const REPLACED: &str = "Rollcall closed the connection: another Rollcall Connector connected with the same key, or this one was removed.";
}

/// How the tunnel is, for the connector's page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkStatus {
    /// No key, or no address: nothing to connect to.
    Unpaired,
    Connecting,
    Connected {
        since: SystemTime,
    },
    /// Not connected; the next try is at `until`.
    Waiting {
        until: SystemTime,
        reason: String,
    },
    /// Rollcall no longer knows this connector's key. Nothing is tried until
    /// the connector is paired again.
    Removed,
    /// Rollcall speaks a newer protocol than this connector. Nothing is tried
    /// until the connector is paired again or started anew.
    NeedsUpdate,
}

/// Makes the connection the tunnel's WebSocket runs over.
pub trait Transport: Send + Sync {
    /// Connects to where `url` (Rollcall's address) says.
    fn connect<'a>(
        &'a self,
        url: &'a Url,
    ) -> Pin<Box<dyn Future<Output = io::Result<BoxIo>> + Send + 'a>>;
}

/// The connection the connector makes: TLS 1.3, trusting what
/// [`crate::trust`] trusts, to an `https://` address and no other.
pub struct TlsTransport {
    store: Arc<Store>,
}

impl TlsTransport {
    /// The certificate the customer gave is read from `store` at each
    /// connection, so a change to it counts from the next one.
    pub fn new(store: Arc<Store>) -> TlsTransport {
        TlsTransport { store }
    }
}

impl Transport for TlsTransport {
    fn connect<'a>(
        &'a self,
        url: &'a Url,
    ) -> Pin<Box<dyn Future<Output = io::Result<BoxIo>> + Send + 'a>> {
        Box::pin(async move {
            if url.scheme() != "https" {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    pair::AddressError::NotHttps,
                ));
            }
            let config = crate::trust::client_config(self.store.get().trust_pem.as_deref())
                .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
            let (tcp, name) = reach(url, 443).await?;
            let tls = tokio_rustls::TlsConnector::from(config)
                .connect(name, tcp)
                .await?;
            Ok(Box::new(tls) as BoxIo)
        })
    }
}

/// Tests only: a connection without TLS, to an `http://` address on this
/// machine.
#[cfg(any(test, feature = "test-plain"))]
pub struct PlainTransport;

#[cfg(any(test, feature = "test-plain"))]
impl Transport for PlainTransport {
    fn connect<'a>(
        &'a self,
        url: &'a Url,
    ) -> Pin<Box<dyn Future<Output = io::Result<BoxIo>> + Send + 'a>> {
        Box::pin(async move {
            if url.scheme() != "http" {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "the plain transport is for http:// addresses in tests",
                ));
            }
            let (tcp, _) = reach(url, 80).await?;
            Ok(Box::new(tcp) as BoxIo)
        })
    }
}

/// A TCP connection to the host and port of `url`, and the name to check
/// its certificate against.
async fn reach(
    url: &Url,
    default_port: u16,
) -> io::Result<(TcpStream, rustls::pki_types::ServerName<'static>)> {
    use rustls::pki_types::ServerName;
    use std::net::{IpAddr, SocketAddr};

    let no_host = || io::Error::new(io::ErrorKind::InvalidInput, "the address has no host");
    let port = url.port().unwrap_or(default_port);
    let (tcp, name) = match url.host().ok_or_else(no_host)? {
        url::Host::Domain(domain) => {
            let name = ServerName::try_from(domain.to_owned())
                .map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error))?;
            (TcpStream::connect((domain, port)).await?, name)
        }
        url::Host::Ipv4(ip) => {
            let ip = IpAddr::V4(ip);
            let tcp = TcpStream::connect(SocketAddr::new(ip, port)).await?;
            (tcp, ServerName::IpAddress(ip.into()))
        }
        url::Host::Ipv6(ip) => {
            let ip = IpAddr::V6(ip);
            let tcp = TcpStream::connect(SocketAddr::new(ip, port)).await?;
            (tcp, ServerName::IpAddress(ip.into()))
        }
    };
    let _ = tcp.set_nodelay(true);
    Ok((tcp, name))
}

/// What the tunnel connects to and with. When the address or the key
/// changes, the connector was paired again; when anything here changes, a
/// try that failed may now work.
#[derive(Clone, PartialEq, Eq)]
struct Target {
    address: Url,
    key: String,
    /// The certificate the customer gave, as the connection will read it.
    trust: Option<String>,
    /// The connector's name, as the hello says it: a new one is said in a
    /// new tunnel.
    name: String,
}

impl Target {
    /// What the store has now, or none when the connector isn't paired.
    fn read(store: &Store) -> Option<Target> {
        let key = store.key().filter(|key| is_key(key))?;
        let state = store.get();
        // Held to what the page holds a typed address to: the file can
        // have been changed by hand.
        let address = match pair::saved(&state.address?) {
            Ok(address) => address,
            Err(_) => {
                tracing::warn!(
                    "the address in the Rollcall Connector's state isn't one it can use: it counts as not paired"
                );
                return None;
            }
        };
        Some(Target {
            address,
            key,
            trust: state.trust_pem,
            name: state.name,
        })
    }

    /// Whether `other` is the same Rollcall with the same key.
    fn same_pairing(&self, other: &Target) -> bool {
        self.address == other.address && self.key == other.key
    }

    /// The tunnel's WebSocket address: `wss://` for `https://`.
    fn tunnel(&self) -> String {
        let at = pair::endpoint(&self.address, "api/connector/tunnel");
        // `https` becomes `wss`, and in tests `http` becomes `ws`.
        format!("ws{}", &at.as_str()["http".len()..])
    }
}

/// How one try at the tunnel ended.
enum End {
    /// The connector is stopping.
    Shutdown,
    /// Rollcall doesn't know the key.
    Removed,
    /// Rollcall speaks another protocol.
    NeedsUpdate,
    /// The connector was paired again while the tunnel was up.
    Changed,
    /// Anything else: try again later.
    Lost {
        reason: &'static str,
        /// How long Rollcall said to wait, if it did.
        wait: Option<Duration>,
        /// How long the tunnel was up, if it got that far.
        held: Duration,
        /// Rollcall closed the tunnel saying this connector was removed.
        removed: bool,
    },
}

impl End {
    fn lost(reason: &'static str) -> End {
        End::Lost {
            reason,
            wait: None,
            held: Duration::ZERO,
            removed: false,
        }
    }
}

/// The waits between tries: [`FIRST_WAIT`], then twice as long each time
/// up to [`LONGEST_WAIT`], each a fifth longer or shorter by chance so
/// that many connectors don't come back at the same moment. Never under
/// [`FIRST_WAIT`].
struct Backoff {
    next: Duration,
}

impl Backoff {
    fn new() -> Backoff {
        Backoff { next: FIRST_WAIT }
    }

    fn reset(&mut self) {
        self.next = FIRST_WAIT;
    }

    fn next(&mut self) -> Duration {
        let base = self.next;
        self.next = (base * 2).min(LONGEST_WAIT);
        // A new id's last bytes are random.
        let chance = f64::from(uuid::Uuid::new_v4().as_u128() as u32) / f64::from(u32::MAX);
        if base <= FIRST_WAIT {
            // The first wait can't be shorter, so chance only adds to it:
            // cut off at 6 seconds, half of all connectors would come back
            // at the same moment.
            return FIRST_WAIT.mul_f64(1.0 + 0.2 * chance);
        }
        // From 0.8 to 1.2 of the wait.
        base.mul_f64(0.8 + 0.4 * chance).max(FIRST_WAIT)
    }
}

/// Which addresses the connector's list may hold: the customer's own
/// network, and nothing else outside tests.
#[derive(Clone, Copy, Default)]
struct Reach {
    /// Tests only: this machine's own addresses too.
    #[cfg(any(test, feature = "test-plain"))]
    loopback: bool,
}

impl Reach {
    /// What may be connected to, with the list as it is now.
    fn gate(self, store: &Store) -> Gate {
        let gate = Gate::new(store.get().list);
        #[cfg(any(test, feature = "test-plain"))]
        if self.loopback {
            return gate.allow_loopback_for_tests();
        }
        gate
    }

    /// The list as Rollcall is sent it.
    fn wire(self, store: &Store) -> Vec<ListEntry> {
        #[cfg(any(test, feature = "test-plain"))]
        if self.loopback {
            return list::to_wire_with_loopback_for_tests(&store.get().list);
        }
        list::to_wire(&store.get().list)
    }
}

/// Holds the tunnel to Rollcall open until `shutdown`: connects, serves,
/// and connects again when the connection is lost. `status` is told how
/// it is going. Not paired, it waits for the store to say otherwise.
pub async fn run(
    store: Arc<Store>,
    transport: Arc<dyn Transport>,
    status: watch::Sender<LinkStatus>,
    shutdown: CancellationToken,
) {
    hold(store, transport, status, shutdown, Reach::default(), None).await;
}

/// [`run`] for a connector that takes slices: those waiting go to Rollcall
/// before each tunnel opens, so that they are there before the prints the
/// printers report through it.
pub async fn run_with_slices(
    store: Arc<Store>,
    transport: Arc<dyn Transport>,
    status: watch::Sender<LinkStatus>,
    shutdown: CancellationToken,
    slices: Arc<Slices>,
) {
    let reach = Reach::default();
    hold(store, transport, status, shutdown, reach, Some(slices)).await;
}

/// Tests only: [`run`] for a connector whose printers are pretend ones on
/// this machine, which no real list may hold.
#[cfg(any(test, feature = "test-plain"))]
pub async fn run_with_loopback_for_tests(
    store: Arc<Store>,
    transport: Arc<dyn Transport>,
    status: watch::Sender<LinkStatus>,
    shutdown: CancellationToken,
) {
    let reach = Reach { loopback: true };
    hold(store, transport, status, shutdown, reach, None).await;
}

async fn hold(
    store: Arc<Store>,
    transport: Arc<dyn Transport>,
    status: watch::Sender<LinkStatus>,
    shutdown: CancellationToken,
    reach: Reach,
    slices: Option<Arc<Slices>>,
) {
    let mut changes = store.changes();
    let mut backoff = Backoff::new();
    // When the last try was made. Whatever cuts a wait short, no two
    // tries are closer than the first wait: each counts toward the 10 a
    // minute Rollcall takes from one connector.
    let mut tried: Option<Instant> = None;
    // Whether Rollcall closed the last tunnel saying this connector was
    // removed. The next try that reaches Rollcall tells: a 401 there is
    // what was to come, whatever it holds. Tries that never got as far
    // as Rollcall tell nothing, and it stays; any other answer from
    // Rollcall, or a new pairing, and it is over.
    let mut told_removed = false;
    loop {
        if let Some(tried) = tried {
            tokio::select! {
                () = shutdown.cancelled() => return,
                () = tokio::time::sleep_until(tried + FIRST_WAIT) => {}
            }
        }
        if shutdown.is_cancelled() {
            return;
        }
        // Before the store is read: a change after this is seen later.
        changes.mark_unchanged();
        let Some(target) = Target::read(&store) else {
            status.send_replace(LinkStatus::Unpaired);
            tokio::select! {
                () = shutdown.cancelled() => return,
                _ = changes.changed() => continue,
            }
        };
        status.send_replace(LinkStatus::Connecting);
        if let Some(slices) = &slices {
            tokio::select! {
                () = shutdown.cancelled() => return,
                _ = tokio::time::timeout(SLICES_TIMEOUT, slices.flush()) => {}
            }
        }
        tried = Some(Instant::now());
        let end = session(
            &store,
            transport.as_ref(),
            &target,
            &status,
            &shutdown,
            &mut changes,
            reach,
        )
        .await;
        let end = match end {
            // A 401 that doesn't read as Rollcall's own, and still the
            // one that was to come.
            End::Lost { reason, .. } if told_removed && reason == reason::REFUSED => End::Removed,
            end => end,
        };
        told_removed = match &end {
            End::Lost { removed: true, .. } => true,
            End::Lost { reason, .. } => told_removed && never_reached(reason),
            _ => false,
        };
        // When Rollcall said to come back (`Retry-After`), if it did.
        let mut told_until: Option<Instant> = None;
        let wait = match end {
            End::Shutdown => return,
            End::Changed => {
                backoff.reset();
                continue;
            }
            End::Removed => {
                tracing::warn!(
                    "Rollcall doesn't know this Rollcall Connector's key: it was removed. Pair it again."
                );
                status.send_replace(LinkStatus::Removed);
                None
            }
            End::NeedsUpdate => {
                tracing::warn!(
                    "Rollcall speaks a newer protocol: this Rollcall Connector needs an update."
                );
                status.send_replace(LinkStatus::NeedsUpdate);
                None
            }
            End::Lost {
                reason, wait, held, ..
            } => {
                if held >= STEADY {
                    backoff.reset();
                }
                told_until = wait.map(|wait| Instant::now() + wait);
                let wait = backoff.next().max(wait.unwrap_or_default());
                tracing::info!(
                    reason,
                    seconds = wait.as_secs(),
                    "not connected to Rollcall; trying again"
                );
                status.send_replace(LinkStatus::Waiting {
                    until: SystemTime::now() + wait,
                    reason: reason.to_owned(),
                });
                Some(wait)
            }
        };
        // Until it is time, or for good. A new pairing ends either. A wait that
        // has an end is also cut short by a new copy of Rollcall's certificate,
        // or a new name: the try that failed may work with it. Never before the
        // time Rollcall said, though: only a new pairing comes sooner than
        // that. The connector's stop is always obeyed.
        let mut timer = wait.map(|wait| Box::pin(tokio::time::sleep(wait)));
        loop {
            let ring = async {
                match timer.as_mut() {
                    Some(timer) => timer.as_mut().await,
                    None => std::future::pending().await,
                }
            };
            tokio::select! {
                () = shutdown.cancelled() => return,
                () = ring => break,
                _ = changes.changed() => {
                    let now = Target::read(&store);
                    let now_same_pairing =
                        now.as_ref().is_some_and(|now| now.same_pairing(&target));
                    let same = match wait {
                        Some(_) => now.as_ref() == Some(&target),
                        None => now_same_pairing,
                    };
                    if !same {
                        if now_same_pairing
                            && let Some(until) = told_until
                            && Instant::now() < until
                        {
                            if let Some(timer) = timer.as_mut() {
                                timer.as_mut().reset(until);
                            }
                            continue;
                        }
                        backoff.reset();
                        if !now_same_pairing {
                            told_removed = false;
                        }
                        break;
                    }
                }
            }
        }
    }
}

/// Whether a try that ended for `reason` never got an answer from
/// Rollcall itself: no connection, no TLS, or a proxy in front of it
/// answering for it while it is down.
fn never_reached(reason: &str) -> bool {
    [
        reason::UNREACHABLE,
        reason::CERTIFICATE,
        reason::TRUST,
        reason::NOT_HTTPS,
        reason::NOT_ANSWERING,
    ]
    .contains(&reason)
}

/// One tunnel, from connecting to its end.
async fn session(
    store: &Arc<Store>,
    transport: &dyn Transport,
    target: &Target,
    status: &watch::Sender<LinkStatus>,
    shutdown: &CancellationToken,
    changes: &mut watch::Receiver<u64>,
    reach: Reach,
) -> End {
    let socket = tokio::select! {
        () = shutdown.cancelled() => return End::Shutdown,
        socket = dial(transport, target) => match socket {
            Ok(socket) => socket,
            Err(end) => return end,
        },
    };
    let heard = Arc::new(Heard::new());
    let (sink, stream) = socket.split();
    let mut out = Out(sink);
    let mut inn = In {
        stream,
        heard: heard.clone(),
    };

    let hello = Hello {
        protocol: PROTOCOL,
        name: target.name.clone(),
        platform: crate::platform(),
        version: crate::VERSION.to_owned(),
    };
    // A new pairing or an unpairing during the hello (10 seconds at the
    // most) is seen right after it, in the loop below.
    let greeted = tokio::select! {
        () = shutdown.cancelled() => {
            close(out, inn).await;
            return End::Shutdown;
        }
        greeted = greet(&mut out, &mut inn, hello) => greeted,
    };
    match greeted {
        Ok(()) => {}
        Err(Handshake::Protocol(_)) => return End::NeedsUpdate,
        Err(_) => return heard.end(Duration::ZERO),
    }

    // What may be connected to is asked of the list as it is at that
    // moment, so a printer taken off it is refused from then on.
    let controls = Controls::default();
    let listed = store.clone();
    let mut driver = Mux::connector(out, inn, move |host, port| {
        let store = listed.clone();
        let controls = controls.clone();
        async move {
            let gate = reach.gate(&store);
            relay::open(&gate, &controls, &host, port).await
        }
    });
    let lists = driver.lists();
    let mut sent = reach.wire(store);
    lists.set(sent.clone());

    let since = Instant::now();
    status.send_replace(LinkStatus::Connected {
        since: SystemTime::now(),
    });
    tracing::info!("connected to Rollcall");
    let end = loop {
        tokio::select! {
            ended = &mut driver => {
                if let Ended::Protocol(how) = &ended {
                    tracing::warn!(how, "Rollcall sent something the tunnel's protocol doesn't have");
                }
                // Rollcall's close, if that is what ended it, is answered
                // by the WebSocket itself: this lets the answer out. When
                // it was this end that gave up (Rollcall broke the
                // protocol), the connection is dropped without a close
                // frame: there is nothing more to say to such a server.
                let (mut out, _) = driver.into_inner();
                let _ = tokio::time::timeout(CLOSE_TIMEOUT, out.0.flush()).await;
                return heard.end(since.elapsed());
            }
            () = shutdown.cancelled() => break End::Shutdown,
            _ = changes.changed() => {
                // A new certificate alone changes nothing for a tunnel
                // that is up. A new name is said in a new hello.
                let same = Target::read(store)
                    .is_some_and(|now| now.same_pairing(target) && now.name == target.name);
                if !same {
                    break End::Changed;
                }
                let now = reach.wire(store);
                // A printer taken off the list, or moved: streams already
                // open to it would stay open (a Bambu Lab printer's MQTT
                // for good). The tunnel starts over, which closes every
                // stream; Rollcall connects again to what is still listed.
                if !lost(&sent, &now).is_empty() {
                    break End::Changed;
                }
                if now != sent {
                    lists.set(now.clone());
                    sent = now;
                }
            }
            () = tokio::time::sleep_until(heard.last() + SILENCE) => {
                if heard.last().elapsed() >= SILENCE {
                    break End::Lost {
                        reason: reason::QUIET,
                        wait: None,
                        held: since.elapsed(),
                        removed: false,
                    };
                }
            }
        }
    };
    // The connector's own end of it: Rollcall is told, so that it doesn't
    // wait for a connector that is gone.
    let (out, inn) = driver.into_inner();
    close(out, inn).await;
    end
}

/// What `before` let Rollcall reach that `after` doesn't: each kind,
/// address and port no longer listed. Only adding to the list leaves it
/// empty.
fn lost(before: &[ListEntry], after: &[ListEntry]) -> Vec<(String, String, u16)> {
    let reach = |list: &[ListEntry]| {
        list.iter()
            .flat_map(|entry| {
                entry
                    .ports
                    .iter()
                    .map(|port| (entry.kind.clone(), entry.host.clone(), *port))
            })
            .collect::<Vec<_>>()
    };
    let after = reach(after);
    reach(before)
        .into_iter()
        .filter(|was| !after.contains(was))
        .collect()
}

/// Connects and asks for the tunnel's WebSocket.
async fn dial(transport: &dyn Transport, target: &Target) -> Result<WebSocketStream<BoxIo>, End> {
    let io = match tokio::time::timeout(CONNECT_TIMEOUT, transport.connect(&target.address)).await {
        Ok(Ok(io)) => io,
        Ok(Err(error)) => {
            let reason = if crate::trust::is_distrust(&error) {
                reason::CERTIFICATE
            } else if error.kind() == io::ErrorKind::InvalidInput {
                reason::NOT_HTTPS
            } else if error.kind() == io::ErrorKind::InvalidData
                && error
                    .get_ref()
                    .is_some_and(|inner| inner.is::<crate::trust::TrustError>())
            {
                reason::TRUST
            } else {
                reason::UNREACHABLE
            };
            return Err(End::lost(reason));
        }
        Err(_) => return Err(End::lost(reason::UNREACHABLE)),
    };

    let mut request = target
        .tunnel()
        .into_client_request()
        .map_err(|_| End::lost(reason::NOT_HTTPS))?;
    // The key goes in this header and nowhere else: not the address, not
    // a log.
    let mut key = HeaderValue::from_str(&format!("Bearer {}", target.key))
        .map_err(|_| End::lost(reason::UNREACHABLE))?;
    key.set_sensitive(true);
    request.headers_mut().insert(AUTHORIZATION, key);
    // What Rollcall's end takes: no message is larger than a frame.
    let config = WebSocketConfig::default()
        .max_message_size(Some(MAX_FRAME))
        .max_frame_size(Some(MAX_FRAME));
    let asked = tokio_tungstenite::client_async_with_config(request, io, Some(config));
    match tokio::time::timeout(UPGRADE_TIMEOUT, asked).await {
        Ok(Ok((socket, _))) => Ok(socket),
        Ok(Err(tungstenite::Error::Http(answer))) => Err(match answer.status().as_u16() {
            // Whether or not the last tunnel was closed with "removed":
            // the key isn't one Rollcall has. Only when it is Rollcall
            // that says so: a sign-in page or a proxy in front of it can
            // answer 401 too, and that must not stop the connector for good.
            401 if is_rollcalls_401(answer.body().as_deref()) => End::Removed,
            401 => End::lost(reason::REFUSED),
            429 => End::Lost {
                reason: reason::BUSY,
                wait: retry_after(answer.headers()),
                held: Duration::ZERO,
                removed: false,
            },
            // What a proxy in front of Rollcall says while Rollcall
            // restarts or is down.
            502..=504 => End::Lost {
                reason: reason::NOT_ANSWERING,
                wait: retry_after(answer.headers()),
                held: Duration::ZERO,
                removed: false,
            },
            _ => End::lost(reason::NOT_ROLLCALL),
        }),
        Ok(Err(tungstenite::Error::Io(_))) | Err(_) => Err(End::lost(reason::UNREACHABLE)),
        Ok(Err(_)) => Err(End::lost(reason::NOT_ROLLCALL)),
    }
}

/// Whether the body of a 401 is the error Rollcall answers a key it
/// doesn't know with: `{"error": {"code": "unauthorized", ...}}`. The
/// body is what came with the answer's head; Rollcall sends the two
/// together. A body that didn't come is taken as not Rollcall's, and the
/// connector tries again later.
fn is_rollcalls_401(body: Option<&[u8]>) -> bool {
    body.and_then(|body| serde_json::from_slice::<serde_json::Value>(body).ok())
        .is_some_and(|body| body["error"]["code"] == "unauthorized")
}

/// How long `Retry-After` says to wait: seconds, or a date.
fn retry_after(headers: &HeaderMap) -> Option<Duration> {
    let value = headers.get(RETRY_AFTER)?.to_str().ok()?;
    Some(pair::retry_after(value, SystemTime::now())?.min(LONGEST_RETRY_AFTER))
}

/// Closes the WebSocket as one that is done (1000), and waits a moment for
/// Rollcall to take it.
async fn close<S>(mut out: Out<S>, mut inn: In<S>)
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let _ = tokio::time::timeout(CLOSE_TIMEOUT, async {
        let frame = CloseFrame {
            code: CloseCode::Normal,
            reason: "".into(),
        };
        if out.0.send(Message::Close(Some(frame))).await.is_ok() {
            // Until Rollcall's own close, or the end of the connection.
            while let Some(Ok(message)) = inn.stream.next().await {
                if message.is_close() {
                    break;
                }
            }
        }
    })
    .await;
}

/// What was heard from Rollcall on one WebSocket: when last, and how it
/// closed.
struct Heard {
    last: Mutex<Instant>,
    closed: Mutex<Option<(u16, String)>>,
}

impl Heard {
    fn new() -> Heard {
        Heard {
            last: Mutex::new(Instant::now()),
            closed: Mutex::new(None),
        }
    }

    fn last(&self) -> Instant {
        *self.last.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn closed(&self) -> Option<(u16, String)> {
        self.closed
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// How a tunnel that Rollcall ended, or that broke, ended. `held` is
    /// how long it was up.
    fn end(&self, held: Duration) -> End {
        let closed = self.closed();
        let code = closed.as_ref().map(|(code, _)| *code);
        tracing::info!(code, "the connection to Rollcall ended");
        let mut removed = false;
        let reason = match closed {
            Some((1002, said)) if said == rollcall_link::tunnel::NEEDS_UPDATE => {
                return End::NeedsUpdate;
            }
            Some((1001, _)) => reason::RESTART,
            Some((1012, _)) => reason::RESTORED,
            // Removed, or connected again from elsewhere: the next try
            // tells which (401 is removed).
            Some((1008, said)) => {
                removed = said == rollcall_link::tunnel::REMOVED;
                reason::REPLACED
            }
            _ => reason::LOST,
        };
        End::Lost {
            reason,
            wait: None,
            held,
            removed,
        }
    }
}

/// The tunnel's frames going out, as the WebSocket's binary messages.
struct Out<S>(SplitSink<WebSocketStream<S>, Message>);

impl<S> Sink<Vec<u8>> for Out<S>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    type Error = tungstenite::Error;

    fn poll_ready(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        self.0.poll_ready_unpin(cx)
    }

    fn start_send(mut self: Pin<&mut Self>, frame: Vec<u8>) -> Result<(), Self::Error> {
        self.0.start_send_unpin(Message::Binary(frame.into()))
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        self.0.poll_flush_unpin(cx)
    }

    fn poll_close(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        self.0.poll_close_unpin(cx)
    }
}

/// The WebSocket's binary messages coming in, as the tunnel's frames. It
/// notes when anything at all was heard (a ping counts), and how the
/// socket was closed. Pings are answered by the WebSocket itself.
struct In<S> {
    stream: SplitStream<WebSocketStream<S>>,
    heard: Arc<Heard>,
}

impl<S> Stream for In<S>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    type Item = Result<Vec<u8>, tungstenite::Error>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        loop {
            let message = std::task::ready!(self.stream.poll_next_unpin(cx));
            if matches!(message, Some(Ok(_))) {
                *self
                    .heard
                    .last
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner) = Instant::now();
            }
            match message {
                Some(Ok(Message::Binary(bytes))) => return Poll::Ready(Some(Ok(bytes.to_vec()))),
                Some(Ok(Message::Close(frame))) => {
                    *self
                        .heard
                        .closed
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner) =
                        frame.map(|frame| (u16::from(frame.code), frame.reason.to_string()));
                    // The tunnel is over, whether or not the other side
                    // goes on to end the connection.
                    return Poll::Ready(None);
                }
                Some(Ok(_)) => {}
                Some(Err(error)) => return Poll::Ready(Some(Err(error))),
                None => return Poll::Ready(None),
            }
        }
    }
}

impl fmt::Debug for Target {
    /// Without the key.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Target")
            .field("address", &self.address.as_str())
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
pub(crate) mod tests;
