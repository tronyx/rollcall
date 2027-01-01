//! Printer connections: Rollcall follows a printer over its own local API
//! and logs each print by itself, with no slicer script. Each connection
//! runs as a background task that reconnects when the printer goes away.
//!
//! - Bambu Lab: MQTT for the printer's state, FTPS for the print's 3MF.
//! - Klipper: Moonraker's WebSocket for the state and history changes (its
//!   HTTP API, polled, when the socket can't be opened), HTTP for the history.
//! - Prusa: PrusaLink's HTTP API, polled for the state and the job.
//! - OctoPrint: its HTTP API, polled for the job and its filament analysis.
//!
//! How the code is laid out: `supervisor` keeps a connection going whatever
//! its kind; `follow_*` is what one kind does while it's connected; `log`
//! is what they share when a print ends; the rest (`bambu`, `mqtt`, `ftps`,
//! `threemf`, `moonraker`, `moonraker_ws`, `ws`, `prusalink`, `octoprint`,
//! `http`, `tls`) speaks to the printers, and `dial` opens their connections:
//! from Rollcall itself, or through a connector on the printer's network.

pub mod bambu;
pub mod dial;
mod follow_bambu;
mod follow_moonraker;
mod follow_octoprint;
mod follow_prusalink;
pub mod ftps;
pub mod http;
mod log;
pub mod moonraker;
pub mod moonraker_ws;
pub mod mqtt;
pub mod octoprint;
pub mod prusalink;
mod ran_out;
pub mod supervisor;
pub mod threemf;
pub mod tls;
pub mod ws;

pub use crate::models::{LinkState, Live, Telemetry, Tray};
use crate::{
    connectors::Registry,
    db::Db,
    events::Events,
    models::ConnectionKind,
    net::Reach,
    repo::{connections, connections::Stored},
};
#[doc(hidden)]
pub use follow_bambu::follow as follow_bambu;
#[doc(hidden)]
pub use follow_moonraker::follow as follow_moonraker;
#[doc(hidden)]
pub use follow_octoprint::follow as follow_octoprint;
#[doc(hidden)]
pub use follow_prusalink::follow as follow_prusalink;
pub use log::{part_of, without_skipped};
use std::{
    collections::HashMap,
    sync::{
        Arc, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio::{
    sync::{Mutex, RwLock},
    task::JoinHandle,
    time::Instant,
};
use uuid::Uuid;

struct Running {
    task: JoinHandle<()>,
    live: Arc<RwLock<Live>>,
}

/// How a connector stands to one printer.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Serves {
    /// It isn't connected, or hasn't said yet what it serves.
    Away,
    /// It is connected, in the tunnel with this number, and these are the
    /// ports its list has for the printer's address. None: the printer
    /// isn't on its list.
    There { tunnel: u64, ports: Vec<u16> },
}

/// A printer that goes through a connector.
struct Through {
    connector: Uuid,
    /// The printer's address without a port, as a connector's list has it.
    address: String,
    /// How the connector stood to it when its connection was last started.
    serves: Serves,
}

/// How long after a connector came, went or changed its list its printers
/// are looked at. A connector says hello and sends its list in two steps, a
/// moment apart, and may send lists as fast as it likes: its printers are
/// looked at once for all that came in this time.
const WAKE_AFTER: Duration = Duration::from_millis(100);

/// The least time between two starts of one printer that its connector's
/// changes bring about. A list that keeps changing what it has for a
/// printer's address (a connector can send one as often as it likes) so
/// starts that printer again about once a second, not ten times.
const WAKE_GAP: Duration = Duration::from_secs(1);

/// What a member's printer says while only admins may use a connector, and
/// what one at a local network address says then.
const LOCAL_OFF: &str = "An admin has turned off local network addresses for non-admins.";

/// What a view-only account's printer says when its connection goes
/// through a connector: such an account never uses one.
const VIEW_ONLY: &str = "A view-only account can't connect printers through a Rollcall Connector.";

/// What a printer says when the connector it connected through was removed
/// and nobody has said since how it is reached.
const LOST_CONNECTOR: &str = "The Rollcall Connector this printer connected through was \
                           removed. Choose how Rollcall reaches the printer in its connection.";

/// What a printer says when its owner's access couldn't be read.
const UNCHECKED: &str = "Rollcall couldn't check whether this account may connect to this \
                         address. Save the connection again, or restart Rollcall.";

/// What a printer says while the connector it connects through isn't there.
pub const CONNECTOR_AWAY: &str = "The Rollcall Connector this printer connects through isn't \
                               connected. Check that it's running on your network.";

/// What a printer says when the connector reached for it and got no answer.
pub const CONNECTOR_UNREACHABLE: &str = "The Rollcall Connector couldn't reach this printer. \
                                      Check that the printer is on and that its address on the \
                                      Rollcall Connector's list is right.";

/// The same for a Bambu Lab printer, which also refuses a connection
/// while LAN mode is off: what its card says directly then, it says here.
pub const CONNECTOR_UNREACHABLE_BAMBU: &str = "The Rollcall Connector couldn't reach this \
                                            printer. Check that the printer is on, that LAN \
                                            mode (or Developer Mode) is on, and that its \
                                            address on the Rollcall Connector's list is right.";

/// What a printer says when its connector has as many connections open as a
/// connector may have (see [`dial`]).
pub const CONNECTOR_FULL: &str = "The Rollcall Connector has too many printer connections open. \
                               Connect some of its printers through another Rollcall Connector.";

/// What a printer says when the connector didn't open the connection for a
/// reason of its own.
pub const CONNECTOR_FAILED: &str = "The Rollcall Connector couldn't open a connection to this \
                                 printer. Rollcall keeps trying.";

/// What a printer says when it isn't on its connector's list.
pub const CONNECTOR_REFUSED: &str = "The Rollcall Connector refused to connect to this printer. \
                                  Add the printer to its list, on the Rollcall Connector's page.";

/// The running connections, one per printer.
pub struct Connections {
    pool: Db,
    events: Events,
    /// The connected connectors, for the printers that go through one.
    connectors: Registry,
    running: Mutex<HashMap<Uuid, Running>>,
    /// The printers that go through a connector and may: those that wait for
    /// it, and those being followed.
    through: std::sync::Mutex<HashMap<Uuid, Through>>,
    /// When a connector's change last started each printer again, for those
    /// it did within [`WAKE_GAP`].
    woke: std::sync::Mutex<HashMap<Uuid, Instant>>,
    /// Whether the connectors' comings and goings are being watched.
    watching: AtomicBool,
    /// Held while connections are started and stopped: one change at a
    /// time, so a printer never ends up with the connection of an earlier
    /// start over that of a later one.
    turn: Mutex<()>,
}

impl Connections {
    pub fn new(pool: Db, events: Events, connectors: Registry) -> Arc<Self> {
        Arc::new(Self {
            pool,
            events,
            connectors,
            running: Mutex::new(HashMap::new()),
            through: std::sync::Mutex::default(),
            woke: std::sync::Mutex::default(),
            watching: AtomicBool::new(false),
            turn: Mutex::new(()),
        })
    }

    fn through(&self) -> MutexGuard<'_, HashMap<Uuid, Through>> {
        self.through.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn woke(&self) -> MutexGuard<'_, HashMap<Uuid, Instant>> {
        self.woke.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Starts every connection that's turned on.
    pub async fn start_all(self: &Arc<Self>) {
        let _turn = self.turn.lock().await;
        self.start_enabled().await;
    }

    async fn start_enabled(self: &Arc<Self>) {
        match connections::enabled(&self.pool).await {
            Ok(rows) => {
                for row in rows {
                    self.start(row).await;
                }
            }
            Err(e) => tracing::warn!("printer connections: {e}"),
        }
    }

    /// Stops every connection and starts the ones turned on, as after a restore.
    pub async fn restart_all(self: &Arc<Self>) {
        let _turn = self.turn.lock().await;
        let ids: Vec<Uuid> = self.running.lock().await.keys().copied().collect();
        for id in ids {
            self.end(id).await;
        }
        self.start_enabled().await;
    }

    /// Stops and starts again the connections of `owner`'s printers, as
    /// after its role changed: what an account may reach is checked when
    /// a connection starts.
    pub async fn restart_owned(self: &Arc<Self>, owner: Uuid) {
        let _turn = self.turn.lock().await;
        match connections::list(&self.pool, owner).await {
            Ok(rows) => {
                for row in rows {
                    self.end(row.printer_id).await;
                    if row.enabled {
                        self.start(row).await;
                    }
                }
            }
            Err(e) => tracing::warn!("printer connections of {owner}: {e}"),
        }
    }

    /// Restarts a printer's connection after it changed, or stops it.
    pub async fn reload(self: &Arc<Self>, printer_id: Uuid) {
        let _turn = self.turn.lock().await;
        self.end(printer_id).await;
        match connections::get(&self.pool, printer_id).await {
            Ok(Some(row)) if row.enabled => self.start(row).await,
            Ok(_) => {}
            Err(e) => tracing::warn!("printer connection {printer_id}: {e}"),
        }
    }

    pub async fn stop(&self, printer_id: Uuid) {
        let _turn = self.turn.lock().await;
        self.end(printer_id).await;
    }

    /// Ends a printer's connection, and stops waiting for its connector.
    async fn end(&self, printer_id: Uuid) {
        self.through().remove(&printer_id);
        if let Some(r) = self.running.lock().await.remove(&printer_id) {
            r.task.abort();
        }
    }

    /// Keeps a printer's connection as the one that runs. Whatever ran
    /// for the printer before is stopped.
    async fn run(&self, printer_id: Uuid, running: Running) {
        if let Some(before) = self.running.lock().await.insert(printer_id, running) {
            before.task.abort();
        }
    }

    /// What the printer is doing, as last heard.
    pub async fn live(&self, printer_id: Uuid) -> Live {
        let live = self
            .running
            .lock()
            .await
            .get(&printer_id)
            .map(|r| r.live.clone());
        match live {
            Some(l) => l.read().await.clone(),
            None => Live::default(),
        }
    }

    /// Puts a printer in a state without connecting to it. For tests of
    /// what follows a printer's state (notifications, metrics).
    #[doc(hidden)]
    pub async fn pretend(&self, printer_id: Uuid, live: Live) {
        let _turn = self.turn.lock().await;
        self.end(printer_id).await;
        let running = Running {
            task: tokio::spawn(async {}),
            live: Arc::new(RwLock::new(live)),
        };
        self.run(printer_id, running).await;
    }

    /// Leaves a printer offline with the reason, without connecting.
    async fn park(&self, printer_id: Uuid, live: Arc<RwLock<Live>>, message: &str) {
        {
            let mut l = live.write().await;
            l.state = LinkState::Offline;
            l.busy = false;
            l.paused = false;
            l.telemetry = Telemetry::default();
            l.message = Some(message.into());
        }
        let running = Running {
            task: tokio::spawn(async {}),
            live,
        };
        self.run(printer_id, running).await;
    }

    async fn start(self: &Arc<Self>, row: Stored) {
        let live = Arc::new(RwLock::new(Live {
            state: LinkState::Connecting,
            ..Default::default()
        }));
        // A connection that goes through a connector is never made directly:
        // its address is on the connector's network, and its access code goes
        // only there. Whatever stops it here, it waits; nothing below this
        // is tried in its place.
        if let Some(connector) = row.connector_id {
            return self.start_through(row, connector, live).await;
        }
        // One that lost its connector names none, like a direct connection,
        // and is none: its address was the connector's to reach. Saving turns
        // it off and keeps it off until a way is chosen; should a row be
        // on all the same (a backup written by hand), it waits here.
        if row.connector_removed {
            return self.park(row.printer_id, live, LOST_CONNECTOR).await;
        }
        // A hosted Rollcall isn't on the printer's network: it follows no
        // printer itself, at a public address either. The connection stays
        // saved as it is.
        if crate::net::hosted() {
            return self
                .park(row.printer_id, live, crate::net::HOSTED_PRINTERS)
                .await;
        }
        // Where the owner's account may connect. A non-admin's printer is
        // never on the machine Rollcall runs on, and only on the local
        // network while an admin leaves that on.
        let Some(reach) = owner_reach(&self.pool, row.owner_id).await else {
            return self.park(row.printer_id, live, UNCHECKED).await;
        };
        if reach.refuses_target(&row.host).await {
            tracing::info!(
                "printer {}: not connecting to {}: {}",
                row.printer_id,
                row.host,
                reach.why()
            );
            let message = match reach {
                Reach::Public => LOCAL_OFF,
                _ => {
                    "Only an admin can connect to an address on the machine Rollcall runs on \
                     (like localhost) or a link-local address."
                }
            };
            return self.park(row.printer_id, live, message).await;
        }
        self.follow(row, live, dial::Dial::Direct(reach)).await;
    }

    /// Follows the printer, opening its connections with `dial`.
    async fn follow(&self, row: Stored, live: Arc<RwLock<Live>>, dial: dial::Dial) {
        let (pool, events) = (self.pool.clone(), self.events.clone());
        let (id, to) = (row.printer_id, live.clone());
        let task = match row.kind() {
            // Each stops when the server shuts down.
            Some(ConnectionKind::Bambu) => self
                .events
                .spawn(follow_bambu::run(pool, events, row, to, dial)),
            Some(ConnectionKind::Moonraker) => self
                .events
                .spawn(follow_moonraker::run(pool, events, row, to, dial)),
            Some(ConnectionKind::PrusaLink) => self
                .events
                .spawn(follow_prusalink::run(pool, events, row, to, dial)),
            Some(ConnectionKind::OctoPrint) => self
                .events
                .spawn(follow_octoprint::run(pool, events, row, to, dial)),
            None => return,
        };
        self.run(id, Running { task, live }).await;
    }

    /// Starts a connection that goes through `connector`: it is followed
    /// when the connector is connected and has the printer on its list, and
    /// waits, with the reason on its card, when not. Then it is started
    /// again as soon as the connector comes, or lists it ([`Self::woken`]).
    async fn start_through(
        self: &Arc<Self>,
        row: Stored,
        connector: Uuid,
        live: Arc<RwLock<Live>>,
    ) {
        // A connector reaches local network addresses. On a hosted Rollcall
        // that is what it is for, for every account. Elsewhere the owner
        // must be one who may connect there: an admin, or anyone while an
        // admin leaves local network addresses on for everyone, which is
        // also who may save such a connection. A view-only account never
        // uses a connector, wherever Rollcall runs.
        match owner_views_only(&self.pool, row.owner_id).await {
            None => return self.park(row.printer_id, live, UNCHECKED).await,
            Some(true) => return self.park(row.printer_id, live, VIEW_ONLY).await,
            Some(false) => {}
        }
        if !crate::net::hosted() {
            match owner_reach(&self.pool, row.owner_id).await {
                None => return self.park(row.printer_id, live, UNCHECKED).await,
                Some(Reach::Public) => return self.park(row.printer_id, live, LOCAL_OFF).await,
                Some(_) => {}
            }
        }
        // Watched from before the connector is looked at: what changes after
        // the look is seen.
        self.watch();
        let address = address(&row);
        let serves = {
            let mut through = self.through();
            let serves = self.serves(connector, &address);
            let waiting = Through {
                connector,
                address,
                serves: serves.clone(),
            };
            through.insert(row.printer_id, waiting);
            serves
        };
        match serves {
            Serves::Away => self.park(row.printer_id, live, CONNECTOR_AWAY).await,
            Serves::There { ports, .. } if ports.is_empty() => {
                self.park(row.printer_id, live, CONNECTOR_REFUSED).await
            }
            Serves::There { .. } => {
                let dial = dial::Dial::Connector {
                    id: connector,
                    registry: self.connectors.clone(),
                };
                self.follow(row, live, dial).await
            }
        }
    }

    /// How `connector` stands to the printer at `address` right now.
    fn serves(&self, connector: Uuid, address: &str) -> Serves {
        match self.connectors.tunnel(connector) {
            Some((tunnel, mux)) if mux.has_list() => Serves::There {
                tunnel,
                ports: dial::ports_at(&mux.list().borrow(), address),
            },
            _ => Serves::Away,
        }
    }

    /// Watches the connectors come, go and change their lists, from the first
    /// printer that goes through one on, until Rollcall shuts down.
    fn watch(self: &Arc<Self>) {
        if self.watching.swap(true, Ordering::SeqCst) {
            return;
        }
        let mut changed = self.connectors.changed();
        let connections = Arc::downgrade(self);
        self.events.spawn(async move {
            // How long until a printer that was started too lately to be
            // started again is looked at once more.
            let mut again: Option<Duration> = None;
            loop {
                let change = async {
                    let came = changed.changed().await;
                    tokio::time::sleep(WAKE_AFTER).await;
                    came
                };
                match again {
                    Some(wait) => tokio::select! {
                        came = change => if came.is_err() { return },
                        _ = tokio::time::sleep(wait) => {}
                    },
                    None => {
                        if change.await.is_err() {
                            return;
                        }
                    }
                }
                changed.borrow_and_update();
                let Some(connections) = connections.upgrade() else {
                    return;
                };
                again = connections.woken().await;
            }
        });
    }

    /// Starts again the printers whose connector stands to them otherwise
    /// than when they were last started: it came or went, it connected
    /// anew, or what its list has for the printer's address changed. So a
    /// printer that waited is followed at once, with no wait for a next
    /// try, and one that can't be followed says the reason that holds now.
    ///
    /// This runs for every change of any connector's list, so it does little:
    /// each printer is compared, in memory, with how it stood, and only
    /// one that differs is read and started again. A printer that is being
    /// followed is left alone while its connector's tunnel is the same one: a
    /// list is asked when a connection is opened, not while it is open.
    ///
    /// One that was started again less than [`WAKE_GAP`] ago waits for
    /// the rest of it: this says how long until the first such is due.
    async fn woken(self: &Arc<Self>) -> Option<Duration> {
        let mut due = Vec::new();
        let mut again: Option<Duration> = None;
        {
            let mut woke = self.woke();
            let at = Instant::now();
            woke.retain(|_, last| at.duration_since(*last) < WAKE_GAP);
            for (printer, waiting) in self.through().iter_mut() {
                let now = self.serves(waiting.connector, &waiting.address);
                if now == waiting.serves {
                    continue;
                }
                if let Some(last) = woke.get(printer) {
                    // Left as it stood: it differs still when its time comes.
                    let left = WAKE_GAP.saturating_sub(at.duration_since(*last));
                    again = Some(again.map_or(left, |a| a.min(left)));
                    continue;
                }
                let same_tunnel = match (&waiting.serves, &now) {
                    (Serves::There { tunnel: a, .. }, Serves::There { tunnel: b, .. }) => a == b,
                    _ => false,
                };
                waiting.serves = now;
                due.push((*printer, same_tunnel));
            }
        }
        for (printer, same_tunnel) in due {
            if same_tunnel && self.live(printer).await.state == LinkState::Online {
                continue;
            }
            self.woke().insert(printer, Instant::now());
            self.reload(printer).await;
        }
        again
    }
}

/// The address of the printer a connection is for, without a port: what a
/// connector's list has the printer under.
fn address(row: &Stored) -> String {
    let host = row.host.trim();
    let named = match row.kind() {
        // The others are saved as `host` or `host:port`.
        Some(ConnectionKind::Bambu) | None => None,
        Some(_) => reqwest::Url::parse(&http::base_url(host, None))
            .ok()
            .and_then(|url| url.host_str().map(str::to_string)),
    };
    named.unwrap_or_else(|| host.to_string())
}

/// How far the printer's owner may connect. A database error is tried
/// again a moment later; if it still can't be read, `None`, and the
/// connection isn't started: guessing would let a non-admin's printer
/// address reach somewhere it may not.
async fn owner_reach(pool: &Db, owner: Uuid) -> Option<Reach> {
    for attempt in 1..=3u64 {
        match crate::repo::accounts::reach(pool, owner).await {
            Ok(reach) => return Some(reach),
            Err(e) => {
                tracing::warn!("printer connections: reading the owner's access: {e}");
                if attempt < 3 {
                    tokio::time::sleep(Duration::from_millis(200 * attempt)).await;
                }
            }
        }
    }
    None
}

/// Whether a printer's owner is a view-only account. None: it couldn't
/// be read, and nothing is assumed.
async fn owner_views_only(pool: &Db, owner: Uuid) -> Option<bool> {
    let role = crate::db::q("SELECT role FROM users WHERE id = $1").bind(owner);
    match pool.scalar_opt::<crate::models::Role>(role).await {
        Ok(role) => Some(role == Some(crate::models::Role::Viewer)),
        Err(e) => {
            tracing::warn!("printer connections: reading the owner's role: {e}");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// When the owner's access can't be read, nothing is assumed.
    #[tokio::test]
    async fn an_unreadable_owner_is_not_given_the_local_network() {
        let file = std::env::temp_dir().join(format!("rc-reach-{}.db", crate::db::new_id()));
        // No tables: every query fails, as with a database that went away.
        let pool = crate::db::connect(&format!("sqlite://{}", file.display()))
            .await
            .unwrap();
        assert_eq!(owner_reach(&pool, crate::db::new_id()).await, None);
        pool.close().await;
        std::fs::remove_file(file).ok();
    }

    /// A connector's list has a printer under its address alone: the port a
    /// connection names is left off, and a name is in lower case.
    #[test]
    fn a_connections_address_is_its_host_without_the_port() {
        let at = |kind: &str, host: &str| {
            address(&Stored {
                printer_id: Uuid::nil(),
                owner_id: Uuid::nil(),
                kind: kind.into(),
                host: host.into(),
                serial: None,
                username: None,
                secret: None,
                enabled: true,
                cert_pin: None,
                cert_seen: None,
                connector_id: None,
                connector_removed: false,
                enabled_before_removal: false,
            })
        };
        assert_eq!(at("bambu", " 192.168.1.50 "), "192.168.1.50");
        assert_eq!(at("bambu", "x1c.lan"), "x1c.lan");
        assert_eq!(at("moonraker", "voron.lan"), "voron.lan");
        assert_eq!(at("moonraker", "Voron.LAN:7125"), "voron.lan");
        assert_eq!(at("octoprint", "192.168.1.9:5000"), "192.168.1.9");
        assert_eq!(at("prusalink", "[fe80::1]:80"), "[fe80::1]");
        assert_eq!(at("prusalink", "fe80::1"), "[fe80::1]");
        // Brackets or not, it is the address the list has.
        let list = [crate::tunnel::frame::ListEntry {
            kind: "prusalink".into(),
            host: "fe80::1".into(),
            name: None,
            serial: None,
            model: None,
            ports: vec![80],
        }];
        assert_eq!(dial::ports_at(&list, &at("prusalink", "fe80::1")), [80]);
    }
}
