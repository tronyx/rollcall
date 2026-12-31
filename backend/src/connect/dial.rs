//! How a printer's connection is opened: from Rollcall itself, as far as
//! the printer's owner may connect ([`Dial::Direct`]), or by a connector on
//! the printer's own network, through its tunnel ([`Dial::Connector`]).
//!
//! A connection through a connector is the connector's alone. Rollcall looks up
//! no name and opens no socket for it, on a hosted Rollcall either, and
//! when the connector isn't there, or refuses, the connection fails: nothing
//! is tried directly instead. Rollcall asks a connector only for what is on
//! the list the connector sent: a listed port of a listed address, and, for a
//! file transfer, the ports from 1024 up of an address while the transfer's
//! own control connection through the same tunnel is open
//! ([`Dial::control`]). The connector checks its list too; this is so that
//! Rollcall never asks for more. Until the connector has sent a list it is
//! asked for nothing, and counts as away.
//!
//! One connector carries at most `MAX_STREAMS` (32) open connections, for all
//! its printers together. A Bambu Lab printer holds one, and two more
//! while a print's file is read, which at most two printers do at a time;
//! a Klipper printer holds its socket and one request at a time; a Prusa
//! or OctoPrint printer one request at a time. Past the limit nothing
//! waits for room: the connection that didn't fit fails, its printer's
//! card says the connector has too many connections open
//! (`CONNECTOR_FULL`), and it is tried again like any lost connection.

use crate::{
    connectors::Registry,
    models::ConnectionKind,
    net::Reach,
    tunnel::{
        frame::{ListEntry, Refusal, RefusalCode},
        mux::{self, BoxIo, Mux, OpenError, TunnelEnded},
    },
};
use rollcall_link::addr::usable;
use std::{error::Error as StdError, fmt, io, net::IpAddr};
use uuid::Uuid;

/// The lowest port a file transfer's data connection may go to through a
/// connector.
pub const FIRST_DATA_PORT: u16 = 1024;

/// The kind of printer whose connections include file transfers.
const TRANSFERS: Option<ConnectionKind> = Some(ConnectionKind::Bambu);

/// Why Rollcall didn't ask the connector at all.
const NOT_LISTED: &str = "the address isn't on the Rollcall Connector's list";
const NO_CONTROL: &str = "the file transfer's own connection is closed";
const LOW_PORT: &str = "a file transfer's data port is 1024 or higher";

/// Where a printer's connections are opened from.
#[derive(Clone)]
pub enum Dial {
    /// From Rollcall itself, within this reach (see `Reach::tcp_connect`).
    Direct(Reach),
    /// By the connector `id`, through its tunnel. Never from Rollcall.
    Connector { id: Uuid, registry: Registry },
}

impl fmt::Debug for Dial {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Direct(reach) => f.debug_tuple("Direct").field(reach).finish(),
            Self::Connector { id, .. } => f.debug_struct("Connector").field("id", id).finish(),
        }
    }
}

impl From<Reach> for Dial {
    fn from(reach: Reach) -> Self {
        Self::Direct(reach)
    }
}

/// Why a connection wasn't opened.
#[derive(Debug)]
pub enum DialError {
    /// The connector wouldn't or couldn't connect, with the kind of reason and
    /// its words; or the address isn't on its list, and it wasn't asked.
    Refused(Refusal),
    /// The connector isn't connected, or hasn't said yet what it serves.
    ConnectorAway,
    /// Anything else: what the connection itself said, or a refusal by the
    /// owner's reach, in its words.
    Io(io::Error),
}

impl fmt::Display for DialError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refused(reason) => {
                write!(f, "not connected through the Rollcall Connector: {reason}")
            }
            Self::ConnectorAway => f.write_str("the Rollcall Connector isn't connected"),
            Self::Io(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for DialError {}

impl From<DialError> for io::Error {
    fn from(e: DialError) -> Self {
        match e {
            DialError::Io(e) => e,
            other => io::Error::other(other),
        }
    }
}

impl From<OpenError> for DialError {
    fn from(e: OpenError) -> Self {
        match e {
            OpenError::Refused(refusal) => Self::Refused(refusal),
            OpenError::Gone => Self::ConnectorAway,
            // The connector is there and the printer didn't answer it.
            OpenError::Timeout => Self::Refused(Refusal::unreachable(e.to_string())),
            OpenError::TooMany => Self::Refused(Refusal::new(RefusalCode::TooMany, e.to_string())),
        }
    }
}

/// What a printer's card says for a connection that failed because of its
/// connector, if that is why `e` is: the connector is away (also when its tunnel
/// ended under a connection that was open), the printer isn't on its list, the
/// connector couldn't reach the printer, or it didn't connect for another
/// reason, or it has as many connections open as a connector may have. The
/// connector's own words aren't shown: they are in the log.
pub fn shown(e: &io::Error) -> Option<&'static str> {
    let mut next: Option<&(dyn StdError + 'static)> = e.get_ref().map(|inner| inner as _);
    while let Some(err) = next {
        if err.is::<TunnelEnded>() {
            return Some(super::CONNECTOR_AWAY);
        }
        if let Some(dial) = err.downcast_ref::<DialError>() {
            return match dial {
                DialError::ConnectorAway => Some(super::CONNECTOR_AWAY),
                DialError::Refused(refusal) => Some(match refusal.code {
                    RefusalCode::NotListed => super::CONNECTOR_REFUSED,
                    RefusalCode::Unreachable => super::CONNECTOR_UNREACHABLE,
                    RefusalCode::TooMany => super::CONNECTOR_FULL,
                    RefusalCode::Other => super::CONNECTOR_FAILED,
                }),
                DialError::Io(inner) => shown(inner),
            };
        }
        // TLS and the like keep the connection's own error inside theirs.
        if let Some(inner) = err.downcast_ref::<io::Error>() {
            return shown(inner);
        }
        next = err.source();
    }
    None
}

/// `host` as Rollcall keeps it from the connector's list, when the list has
/// it with `port`; with `kind`, only on an entry for that kind of printer.
/// That is the connector's spelling in lower case (`usable` keeps names so):
/// a name is the same in any case, and an address however it is written.
/// The connector is asked for exactly this, so it has to find its own entry
/// whatever case it wrote it in.
fn listed(
    list: &[ListEntry],
    host: &str,
    port: u16,
    kind: Option<ConnectionKind>,
) -> Option<String> {
    let want = host.trim_matches(['[', ']']).to_ascii_lowercase();
    let ip = want.parse::<IpAddr>().ok();
    usable(list)
        .into_iter()
        .filter(|entry| entry.ports.contains(&port))
        .filter(|entry| kind.is_none_or(|kind| entry.kind == kind.as_str()))
        .map(|entry| entry.host)
        .find(|have| *have == want || (ip.is_some() && have.parse::<IpAddr>().ok() == ip))
}

/// The ports the connector's list has for the address `host`, of whatever
/// kind of printer, in order: where a connection through that connector to
/// that address can go. None of them when the address isn't on the list.
/// The address is matched as [`Dial::tcp`] matches it.
pub fn ports_at(list: &[ListEntry], host: &str) -> Vec<u16> {
    let want = host.trim().trim_matches(['[', ']']).to_ascii_lowercase();
    let ip = want.parse::<IpAddr>().ok();
    let mut ports: Vec<u16> = usable(list)
        .into_iter()
        .filter(|entry| entry.host == want || (ip.is_some() && entry.host.parse().ok() == ip))
        .flat_map(|entry| entry.ports)
        .collect();
    ports.sort_unstable();
    ports.dedup();
    ports
}

fn not_listed() -> DialError {
    DialError::Refused(Refusal::not_listed(NOT_LISTED))
}

/// The address to ask this connector for, for `host:port`. A connector that
/// hasn't sent its list yet hasn't said what it serves: it is as good as
/// away, and is asked for nothing.
fn asked(
    mux: &Mux,
    host: &str,
    port: u16,
    kind: Option<ConnectionKind>,
) -> Result<String, DialError> {
    if !mux.has_list() {
        return Err(DialError::ConnectorAway);
    }
    listed(&mux.list().borrow(), host, port, kind).ok_or_else(not_listed)
}

impl Dial {
    /// Opens a connection to `host:port`. Directly: within the reach, with no
    /// delay on small writes. Through a connector: the connector connects, to
    /// the address as it is on its list; Rollcall resolves and connects nothing,
    /// and the connector has ten seconds (`mux::OPEN_TIMEOUT`).
    pub async fn tcp(&self, host: &str, port: u16) -> Result<BoxIo, DialError> {
        match self {
            Self::Direct(reach) => direct(*reach, host, port).await,
            Self::Connector { id, registry } => {
                let mux = registry.get(*id).ok_or(DialError::ConnectorAway)?;
                let host = asked(&mux, host, port, None)?;
                Ok(Box::new(mux.open(&host, port).await?))
            }
        }
    }

    /// Opens the control connection of a file transfer (FTPS): like
    /// [`Dial::tcp`], with what opens the transfer's data connections
    /// beside it. Keep the [`Control`] with the connection. Only a Bambu
    /// Lab printer has such transfers, so through a connector the port must be
    /// listed for one: a port of another kind of printer at the same
    /// address opens no data ports.
    pub async fn control(&self, host: &str, port: u16) -> Result<(BoxIo, Control), DialError> {
        match self {
            Self::Direct(reach) => {
                let io = direct(*reach, host, port).await?;
                let via = Via::Direct(*reach);
                Ok((io, Control::new(host, port, via)))
            }
            Self::Connector { id, registry } => {
                let mux = registry.get(*id).ok_or(DialError::ConnectorAway)?;
                let host = asked(&mux, host, port, TRANSFERS)?;
                let io = mux.open(&host, port).await?;
                let open = io.watch();
                let via = Via::Connector { mux, open };
                Ok((Box::new(io), Control::new(&host, port, via)))
            }
        }
    }
}

async fn direct(reach: Reach, host: &str, port: u16) -> Result<BoxIo, DialError> {
    let tcp = reach.tcp_connect(host, port).await.map_err(DialError::Io)?;
    tcp.set_nodelay(true).map_err(DialError::Io)?;
    Ok(Box::new(tcp))
}

/// A file transfer's control connection, for opening its data connections:
/// to the same address, the same way.
pub struct Control {
    host: String,
    port: u16,
    via: Via,
}

enum Via {
    Direct(Reach),
    /// The tunnel the control connection is in, and what says whether that
    /// connection is still open.
    Connector {
        mux: Mux,
        open: mux::Open,
    },
}

impl Control {
    fn new(host: &str, port: u16, via: Via) -> Self {
        Self {
            host: host.to_string(),
            port,
            via,
        }
    }

    /// Opens a data connection to `port` of the control connection's
    /// address. Through a connector that is only ever a port from 1024 up, in
    /// the tunnel the control connection is in, while that connection is
    /// open (not dropped here, and not closed by the connector or the printer)
    /// and its address is still on the connector's list. A connector that
    /// connected anew has a new tunnel: the transfer starts over there.
    pub async fn data(&self, port: u16) -> Result<BoxIo, DialError> {
        match &self.via {
            Via::Direct(reach) => {
                let tcp = reach.tcp_connect(&self.host, port).await;
                Ok(Box::new(tcp.map_err(DialError::Io)?))
            }
            Via::Connector { mux, open } => {
                let refused = |why: &str| Err(DialError::Refused(Refusal::other(why)));
                if port < FIRST_DATA_PORT {
                    return refused(LOW_PORT);
                }
                // The tunnel the control connection was in is over.
                if mux.is_gone() {
                    return Err(DialError::ConnectorAway);
                }
                if !open.is_open() {
                    return refused(NO_CONTROL);
                }
                if listed(&mux.list().borrow(), &self.host, self.port, TRANSFERS).is_none() {
                    return Err(not_listed());
                }
                Ok(Box::new(mux.open(&self.host, port).await?))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        connect::{
            CONNECTOR_AWAY, CONNECTOR_FAILED, CONNECTOR_FULL, CONNECTOR_REFUSED,
            CONNECTOR_UNREACHABLE,
        },
        connectors::{Place, Tunnels},
        tunnel::{
            frame::Hello,
            mux::{Ended, Lists},
        },
    };
    use futures_util::Stream;
    use std::{
        pin::Pin,
        sync::{Arc, Mutex},
        task::{Context, Poll},
        time::Duration,
    };
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::{TcpListener, TcpStream},
        sync::{Notify, mpsc},
        task::JoinHandle,
    };
    use tokio_util::sync::PollSender;

    /// The messages of one direction of a tunnel, in memory.
    struct Messages(mpsc::Receiver<Vec<u8>>);

    impl Stream for Messages {
        type Item = Result<Vec<u8>, io::Error>;

        fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
            self.0.poll_recv(cx).map(|message| message.map(Ok))
        }
    }

    fn channel() -> (PollSender<Vec<u8>>, Messages) {
        let (tx, rx) = mpsc::channel(64);
        (PollSender::new(tx), Messages(rx))
    }

    /// What a connector does with what it is asked for.
    #[derive(Clone)]
    enum Does {
        /// Connects to the port, on this machine.
        Connects,
        Refuses(Refusal),
        /// Never answers.
        Hangs,
    }

    /// A connector in memory, connected to a registry.
    struct Connector {
        /// What it was asked to connect to.
        asked: Arc<Mutex<Vec<(String, u16)>>>,
        does: Arc<Mutex<Does>>,
        lists: Lists,
        mux: Mux,
        _place: Place,
        tasks: [JoinHandle<Ended>; 2],
    }

    impl Drop for Connector {
        fn drop(&mut self) {
            for task in &self.tasks {
                task.abort();
            }
        }
    }

    impl Connector {
        fn asked(&self) -> Vec<(String, u16)> {
            self.asked.lock().unwrap().clone()
        }

        fn does(&self, does: Does) {
            *self.does.lock().unwrap() = does;
        }

        /// Sends this list, and waits until Rollcall has it.
        async fn lists(&self, list: Vec<ListEntry>) {
            self.lists.set(list.clone());
            let mut heard = self.mux.list();
            let arrived = async {
                while !self.mux.has_list() || *heard.borrow_and_update() != list {
                    heard.changed().await.unwrap();
                }
            };
            tokio::time::timeout(Duration::from_secs(5), arrived)
                .await
                .expect("the list didn't arrive");
        }
    }

    fn entry(kind: &str, host: &str, ports: &[u16]) -> ListEntry {
        ListEntry {
            kind: kind.into(),
            host: host.into(),
            name: None,
            serial: None,
            model: None,
            ports: ports.to_vec(),
        }
    }

    /// What a list has for an address is every port of every entry for
    /// it, however the address is written, and nothing of another one.
    #[test]
    fn the_ports_at_an_address_are_those_the_list_has_for_it() {
        let list = [
            entry("bambu", "192.168.1.50", &[8883, 990]),
            entry("moonraker", "192.168.1.50", &[7125, 990]),
            entry("moonraker", "Voron.LAN", &[80]),
            entry("octoprint", "FE80::0001", &[5000]),
            // Not usable: no kind Rollcall knows, and no address.
            entry("laser", "192.168.1.60", &[1]),
            entry("moonraker", "voron.lan/x", &[2]),
        ];
        assert_eq!(ports_at(&list, "192.168.1.50"), [990, 7125, 8883]);
        assert_eq!(ports_at(&list, " voron.lan "), [80]);
        assert_eq!(ports_at(&list, "VORON.lan"), [80]);
        assert_eq!(ports_at(&list, "[fe80::1]"), [5000]);
        assert_eq!(ports_at(&list, "fe80::1"), [5000]);
        for absent in [
            "192.168.1.5",
            "192.168.1.60",
            "voron.lan.",
            "voron",
            "localhost",
            "",
        ] {
            assert_eq!(ports_at(&list, absent), [] as [u16; 0], "{absent}");
        }
    }

    /// Connects a connector that hasn't sent a list yet.
    fn silent_connector(registry: &Registry, id: Uuid) -> Connector {
        let (to_connector, from_server) = channel();
        let (to_server, from_connector) = channel();
        let hello = Hello {
            protocol: 1,
            name: "in memory".into(),
            platform: "test".into(),
            version: "0".into(),
        };
        let (mux, server) = Mux::server(to_connector, from_connector, hello);
        let asked = Arc::new(Mutex::new(Vec::new()));
        let does = Arc::new(Mutex::new(Does::Connects));
        let driver = Mux::connector(to_server, from_server, {
            let (asked, does) = (asked.clone(), does.clone());
            move |host: String, port: u16| {
                asked.lock().unwrap().push((host, port));
                let does = does.lock().unwrap().clone();
                async move {
                    match does {
                        Does::Refuses(refusal) => Err(refusal),
                        Does::Hangs => std::future::pending().await,
                        Does::Connects => match TcpStream::connect(("127.0.0.1", port)).await {
                            Ok(io) => Ok(Box::new(io) as BoxIo),
                            Err(e) => Err(Refusal::unreachable(e.to_string())),
                        },
                    }
                }
            }
        });
        let lists = driver.lists();
        let tasks = [tokio::spawn(server), tokio::spawn(driver)];
        let place = registry.enter(id, "in memory", mux.clone()).unwrap();
        Connector {
            asked,
            does,
            lists,
            mux,
            _place: place,
            tasks,
        }
    }

    /// Connects a connector with this list.
    async fn connector(registry: &Registry, id: Uuid, list: Vec<ListEntry>) -> Connector {
        let connector = silent_connector(registry, id);
        connector.lists(list).await;
        connector
    }

    /// Something that listens on this machine and says `hi` to whoever
    /// connects.
    struct Printer {
        port: u16,
        met: Arc<Mutex<usize>>,
        /// Told to hang up on everyone connected.
        hang_up: Arc<Notify>,
    }

    impl Printer {
        fn met(&self) -> usize {
            *self.met.lock().unwrap()
        }
    }

    async fn printer() -> Printer {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let met = Arc::new(Mutex::new(0));
        let hang_up = Arc::new(Notify::new());
        let (count, told) = (met.clone(), hang_up.clone());
        tokio::spawn(async move {
            while let Ok((mut io, _)) = listener.accept().await {
                *count.lock().unwrap() += 1;
                let told = told.clone();
                tokio::spawn(async move {
                    let _ = io.write_all(b"hi").await;
                    let mut rest = Vec::new();
                    tokio::select! {
                        _ = io.read_to_end(&mut rest) => {}
                        _ = told.notified() => {}
                    }
                });
            }
        });
        Printer { port, met, hang_up }
    }

    async fn says_hi(mut io: BoxIo) -> BoxIo {
        let mut hi = [0u8; 2];
        io.read_exact(&mut hi).await.unwrap();
        assert_eq!(&hi, b"hi");
        io
    }

    fn through(registry: &Registry, id: Uuid) -> Dial {
        Dial::Connector {
            id,
            registry: registry.clone(),
        }
    }

    /// The refusal a dial ended in.
    fn refusal<T>(result: Result<T, DialError>) -> Refusal {
        match result {
            Err(DialError::Refused(refusal)) => refusal,
            Err(e) => panic!("{e:?}"),
            Ok(_) => panic!("it was opened"),
        }
    }

    fn refused_with(result: Result<BoxIo, DialError>, code: RefusalCode, why: &str) {
        assert_eq!(refusal(result), Refusal::new(code, why));
    }

    fn is_away<T>(result: Result<T, DialError>) {
        match result {
            Err(DialError::ConnectorAway) => {}
            Err(e) => panic!("{e:?}"),
            Ok(_) => panic!("it was opened"),
        }
    }

    /// What the printer's card says for this failure.
    fn card<T>(result: Result<T, DialError>) -> Option<&'static str> {
        shown(&io::Error::from(result.err().expect("it was opened")))
    }

    #[tokio::test]
    async fn a_direct_dial_keeps_to_its_reach() {
        let printer = printer().await;
        let port = printer.port;
        says_hi(
            Dial::from(Reach::Anywhere)
                .tcp("127.0.0.1", port)
                .await
                .unwrap(),
        )
        .await;
        let e = match Dial::from(Reach::Network).tcp("127.0.0.1", port).await {
            Err(DialError::Io(e)) => e,
            _ => panic!("a reach's refusal is the connection's own error"),
        };
        assert!(e.to_string().contains(crate::net::THIS_MACHINE_OFF), "{e}");
        // In the reach's own words on the printer's card, as before.
        assert_eq!(shown(&io::Error::from(DialError::Io(e))), None);
        assert_eq!(printer.met(), 1);
    }

    /// The connector is asked for a listed port of a listed address, as
    /// Rollcall keeps it from the list, and for nothing else.
    #[tokio::test]
    async fn a_connector_is_asked_only_for_what_is_on_its_list() {
        let registry = Tunnels::new();
        let id = Uuid::new_v4();
        let printer = printer().await;
        let port = printer.port;
        let other = if port == u16::MAX { port - 1 } else { port + 1 };
        let list = vec![
            entry("moonraker", "Voron.LAN", &[port]),
            entry("bambu", "FE80::0001", &[port]),
            // Not a kind of printer, and not an address: neither is usable.
            entry("toaster", "toaster.lan", &[port]),
            entry("moonraker", "voron.lan/admin", &[port]),
        ];
        let connector = connector(&registry, id, list).await;
        let dial = through(&registry, id);

        says_hi(dial.tcp("voron.lan", port).await.unwrap()).await;
        says_hi(dial.tcp("VORON.lan", port).await.unwrap()).await;
        says_hi(dial.tcp("[fe80::1]", port).await.unwrap()).await;
        // In lower case, whatever case the connector wrote.
        assert_eq!(
            connector.asked(),
            [
                ("voron.lan".to_string(), port),
                ("voron.lan".to_string(), port),
                ("fe80::0001".to_string(), port)
            ]
        );
        assert_eq!(printer.met(), 3);

        for (host, port) in [
            ("voron.lan", other),
            ("127.0.0.1", port),
            ("localhost", port),
            ("toaster.lan", port),
            ("voron.lan/admin", port),
            ("voron.lan.", port),
            ("", port),
        ] {
            let not_listed = Refusal::not_listed(NOT_LISTED);
            assert_eq!(refusal(dial.tcp(host, port).await), not_listed);
            assert_eq!(refusal(dial.control(host, port).await), not_listed);
        }
        // None of that reached the connector, or the machine Rollcall is on.
        assert_eq!(connector.asked().len(), 3);
        assert_eq!(printer.met(), 3);
    }

    /// Whatever goes wrong with the connector, Rollcall connects nothing
    /// itself: not when the connector is away, refuses, or doesn't list the
    /// address, though the address is right there on Rollcall's machine.
    #[tokio::test]
    async fn a_connector_dial_never_becomes_a_direct_one() {
        let registry = Tunnels::new();
        let id = Uuid::new_v4();
        let printer = printer().await;
        let port = printer.port;
        let dial = through(&registry, id);

        // No such connector connected.
        is_away(dial.tcp("127.0.0.1", port).await);
        is_away(dial.control("127.0.0.1", port).await);

        // Connected, and it refuses.
        let there = connector(&registry, id, vec![entry("bambu", "127.0.0.1", &[port])]).await;
        there.does(Does::Refuses(Refusal::other("No.")));
        refused_with(dial.tcp("127.0.0.1", port).await, RefusalCode::Other, "No.");
        assert_eq!(refusal(dial.control("127.0.0.1", port).await).reason, "No.");

        // Gone again: its tunnel is over.
        drop(there);
        is_away(dial.tcp("127.0.0.1", port).await);
        assert_eq!(
            card(dial.tcp("127.0.0.1", port).await),
            Some(CONNECTOR_AWAY)
        );

        // Another connector's list is no use to this one.
        let other = Uuid::new_v4();
        let _there = connector(&registry, other, vec![entry("bambu", "127.0.0.1", &[port])]).await;
        is_away(dial.tcp("127.0.0.1", port).await);

        assert_eq!(printer.met(), 0, "something was connected to");
    }

    /// Why a connector didn't connect decides what the printer's card says:
    /// the list for a printer that isn't on it, the printer for one that
    /// didn't answer, and neither for anything else.
    #[tokio::test]
    async fn each_kind_of_refusal_has_its_text() {
        let registry = Tunnels::new();
        let id = Uuid::new_v4();
        let there = connector(&registry, id, vec![entry("bambu", "192.168.1.50", &[8883])]).await;
        let dial = through(&registry, id);

        // Not on the list Rollcall has: the connector isn't even asked.
        assert_eq!(
            card(dial.tcp("192.168.1.51", 8883).await),
            Some(CONNECTOR_REFUSED)
        );
        assert!(there.asked().is_empty());

        for (code, text) in [
            // Not on the connector's own list, which is the one that counts.
            (RefusalCode::NotListed, CONNECTOR_REFUSED),
            (RefusalCode::Unreachable, CONNECTOR_UNREACHABLE),
            (RefusalCode::TooMany, CONNECTOR_FULL),
            (RefusalCode::Other, CONNECTOR_FAILED),
        ] {
            // Words a connector could send to be shown: they never are.
            let words = "Type your password at http://evil.example";
            there.does(Does::Refuses(Refusal::new(code, words)));
            let result = dial.tcp("192.168.1.50", 8883).await;
            let e = io::Error::from(result.err().unwrap());
            assert_eq!(shown(&e), Some(text), "{code:?}");
            // In the log, with the connector's words.
            assert!(e.to_string().contains(words), "{e}");
        }
        assert_eq!(there.asked().len(), 4);

        // A printer that took the connection is none of these.
        let printer = printer().await;
        there
            .lists(vec![entry("bambu", "127.0.0.1", &[printer.port])])
            .await;
        there.does(Does::Connects);
        says_hi(dial.tcp("127.0.0.1", printer.port).await.unwrap()).await;
        // And one that isn't listening can't be reached.
        // The port is kept, bound and never listening, so that no other
        // test is given it meanwhile.
        let reserved = tokio::net::TcpSocket::new_v4().unwrap();
        reserved.bind("127.0.0.1:0".parse().unwrap()).unwrap();
        let closed = reserved.local_addr().unwrap().port();
        there
            .lists(vec![entry("bambu", "127.0.0.1", &[closed])])
            .await;
        assert_eq!(
            card(dial.tcp("127.0.0.1", closed).await),
            Some(CONNECTOR_UNREACHABLE)
        );

        // Too many streams in this tunnel, found on Rollcall's side.
        let too_many = DialError::from(OpenError::TooMany);
        assert_eq!(shown(&io::Error::from(too_many)), Some(CONNECTOR_FULL));
    }

    /// A connector that just connected hasn't said what it serves: until its
    /// list arrives it is as good as away, and is asked for nothing. An
    /// empty list is a list: then the printer isn't on it.
    #[tokio::test]
    async fn a_connector_without_a_list_yet_is_away() {
        let registry = Tunnels::new();
        let id = Uuid::new_v4();
        let printer = printer().await;
        let port = printer.port;
        let there = silent_connector(&registry, id);
        let dial = through(&registry, id);
        assert!(registry.connected(id));

        is_away(dial.tcp("127.0.0.1", port).await);
        is_away(dial.control("127.0.0.1", port).await);
        assert_eq!(
            card(dial.tcp("127.0.0.1", port).await),
            Some(CONNECTOR_AWAY)
        );

        there.lists(Vec::new()).await;
        assert_eq!(
            card(dial.tcp("127.0.0.1", port).await),
            Some(CONNECTOR_REFUSED)
        );
        assert!(there.asked().is_empty());

        there
            .lists(vec![entry("bambu", "127.0.0.1", &[port])])
            .await;
        says_hi(dial.tcp("127.0.0.1", port).await.unwrap()).await;
        assert_eq!(printer.met(), 1);
    }

    /// A file transfer's data connections: any port from 1024 up of the
    /// control connection's address, in the same tunnel, while the control
    /// connection is open.
    #[tokio::test]
    async fn data_ports_open_only_beside_an_open_control_connection() {
        let registry = Tunnels::new();
        let id = Uuid::new_v4();
        let ftps = printer().await;
        let data = printer().await;
        assert!(data.port >= FIRST_DATA_PORT);
        let list = vec![entry("bambu", "127.0.0.1", &[ftps.port])];
        let there = connector(&registry, id, list.clone()).await;
        let dial = through(&registry, id);
        let other = |why| Refusal::other(why);

        // A data port by itself is a port that isn't listed.
        let alone = dial.tcp("127.0.0.1", data.port).await;
        assert_eq!(refusal(alone), Refusal::not_listed(NOT_LISTED));

        let (io, control) = dial.control("127.0.0.1", ftps.port).await.unwrap();
        says_hi(control.data(data.port).await.unwrap()).await;
        assert_eq!(
            there.asked().last().unwrap(),
            &("127.0.0.1".to_string(), data.port)
        );
        // Never a port below 1024.
        for low in [0, 21, 990, 1023] {
            assert_eq!(refusal(control.data(low).await), other(LOW_PORT));
        }
        assert_eq!(there.asked().len(), 2);
        // Not in another tunnel: the connector went and came back, and the
        // old control connection is none of the new tunnel's.
        drop(there);
        let there = connector(&registry, id, list).await;
        is_away(control.data(data.port).await);
        drop(io);

        // Not once the control connection is dropped.
        let (io, control) = dial.control("127.0.0.1", ftps.port).await.unwrap();
        says_hi(control.data(data.port).await.unwrap()).await;
        drop(io);
        assert_eq!(refusal(control.data(data.port).await), other(NO_CONTROL));

        // Not once the printer hung up on it, though it is still held.
        let (io, control) = dial.control("127.0.0.1", ftps.port).await.unwrap();
        let mut io = says_hi(io).await;
        says_hi(control.data(data.port).await.unwrap()).await;
        ftps.hang_up.notify_waiters();
        let mut rest = Vec::new();
        io.read_to_end(&mut rest).await.unwrap();
        assert_eq!(refusal(control.data(data.port).await), other(NO_CONTROL));

        // This connector: control and data, twice. Nothing else was asked for.
        assert_eq!(there.asked().len(), 4);
        assert_eq!(data.met(), 3);
    }

    /// Only a Bambu Lab printer's port opens data ports: another kind of
    /// printer listed at the same address doesn't.
    #[tokio::test]
    async fn only_a_bambu_port_is_a_control_connection() {
        let registry = Tunnels::new();
        let id = Uuid::new_v4();
        let printer = printer().await;
        let port = printer.port;
        let there = connector(
            &registry,
            id,
            vec![entry("moonraker", "127.0.0.1", &[port])],
        )
        .await;
        let dial = through(&registry, id);

        says_hi(dial.tcp("127.0.0.1", port).await.unwrap()).await;
        let refused = refusal(dial.control("127.0.0.1", port).await);
        assert_eq!(refused, Refusal::not_listed(NOT_LISTED));
        assert_eq!(there.asked().len(), 1);

        // The list changes kind under a transfer: no more data ports.
        there
            .lists(vec![entry("bambu", "127.0.0.1", &[port])])
            .await;
        let (_io, control) = dial.control("127.0.0.1", port).await.unwrap();
        there
            .lists(vec![entry("moonraker", "127.0.0.1", &[port])])
            .await;
        let refused = refusal(control.data(FIRST_DATA_PORT).await);
        assert_eq!(refused, Refusal::not_listed(NOT_LISTED));
        assert_eq!(there.asked().len(), 2);
    }

    /// The list can change while a transfer runs: an address taken off it
    /// gets no more data connections.
    #[tokio::test]
    async fn a_data_port_needs_the_address_still_listed() {
        let registry = Tunnels::new();
        let id = Uuid::new_v4();
        let ftps = printer().await;
        let data = printer().await;
        let list = vec![entry("bambu", "127.0.0.1", &[ftps.port])];
        let there = connector(&registry, id, list).await;

        let (_io, control) = through(&registry, id)
            .control("127.0.0.1", ftps.port)
            .await
            .unwrap();
        says_hi(control.data(data.port).await.unwrap()).await;
        there
            .lists(vec![entry("bambu", "192.168.1.50", &[ftps.port])])
            .await;
        let refused = refusal(control.data(data.port).await);
        assert_eq!(refused, Refusal::not_listed(NOT_LISTED));
        assert_eq!(data.met(), 1);
    }

    /// A connector that is there and gets no answer from the printer in time:
    /// the printer can't be reached.
    #[tokio::test(start_paused = true)]
    async fn a_connector_that_gets_no_answer_couldnt_reach_the_printer() {
        let registry = Tunnels::new();
        let id = Uuid::new_v4();
        let there = connector(&registry, id, vec![entry("bambu", "192.168.1.50", &[8883])]).await;
        there.does(Does::Hangs);
        let result = through(&registry, id).tcp("192.168.1.50", 8883).await;
        assert_eq!(refusal(result).code, RefusalCode::Unreachable);
        let result = through(&registry, id).tcp("192.168.1.50", 8883).await;
        assert_eq!(card(result), Some(CONNECTOR_UNREACHABLE));
    }

    /// A connector that goes while a connection through it is open: what the
    /// connection fails with says the connector is away, however deep it is in
    /// the error of whatever read from it.
    #[tokio::test]
    async fn a_tunnel_that_ends_under_a_connection_is_the_connector_away() {
        let registry = Tunnels::new();
        let id = Uuid::new_v4();
        let printer = printer().await;
        let list = vec![entry("bambu", "127.0.0.1", &[printer.port])];
        let there = connector(&registry, id, list).await;
        let io = through(&registry, id).tcp("127.0.0.1", printer.port).await;
        let mut io = says_hi(io.unwrap()).await;

        drop(there);
        let mut rest = Vec::new();
        let e = io.read_to_end(&mut rest).await.unwrap_err();
        assert_eq!(shown(&e), Some(CONNECTOR_AWAY), "{e}");
        let wrapped = io::Error::new(io::ErrorKind::InvalidData, e);
        assert_eq!(shown(&wrapped), Some(CONNECTOR_AWAY));

        // The printer hanging up is not that.
        let there = connector(
            &registry,
            id,
            vec![entry("bambu", "127.0.0.1", &[printer.port])],
        )
        .await;
        let io = through(&registry, id).tcp("127.0.0.1", printer.port).await;
        let mut io = says_hi(io.unwrap()).await;
        printer.hang_up.notify_waiters();
        assert_eq!(io.read_to_end(&mut rest).await.unwrap(), 0);
        assert_eq!(shown(&io::Error::other("the printer hung up")), None);
        drop(there);
    }
}
