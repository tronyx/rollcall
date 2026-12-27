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
//! from Rollcall itself, or through a helper on the printer's network.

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
pub mod supervisor;
pub mod threemf;
pub mod tls;
pub mod ws;

pub use crate::models::{LinkState, Live, Tray};
use crate::{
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
pub use follow_moonraker::follow_through as follow_moonraker_through;
#[doc(hidden)]
pub use follow_octoprint::follow as follow_octoprint;
#[doc(hidden)]
pub use follow_prusalink::follow as follow_prusalink;
pub use log::{part_of, without_skipped};
use std::{collections::HashMap, sync::Arc, time::Duration};
use tokio::{
    sync::{Mutex, RwLock},
    task::JoinHandle,
};
use uuid::Uuid;

struct Running {
    task: JoinHandle<()>,
    live: Arc<RwLock<Live>>,
}

/// What a printer says while the helper it connects through isn't there.
pub const HELPER_AWAY: &str = "The helper this printer connects through isn't connected. \
                               Check that it's running on your network.";

/// What a printer says when the helper reached for it and got no answer.
pub const HELPER_UNREACHABLE: &str = "The helper couldn't reach this printer. Check that the \
                                      printer is on and that its address on the helper's list \
                                      is right.";

/// What a printer says when the helper didn't open the connection for a
/// reason of its own.
pub const HELPER_FAILED: &str = "The helper couldn't open a connection to this printer. \
                                 Rollcall keeps trying.";

/// What a printer says when it isn't on its helper's list.
pub const HELPER_REFUSED: &str = "The helper refused to connect to this printer. Add the \
                                  printer to the helper's list on the helper's page.";

/// The running connections, one per printer.
pub struct Connections {
    pool: Db,
    events: Events,
    running: Mutex<HashMap<Uuid, Running>>,
}

impl Connections {
    pub fn new(pool: Db, events: Events) -> Arc<Self> {
        Arc::new(Self {
            pool,
            events,
            running: Mutex::new(HashMap::new()),
        })
    }

    /// Starts every connection that's turned on.
    pub async fn start_all(self: &Arc<Self>) {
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
        let ids: Vec<Uuid> = self.running.lock().await.keys().copied().collect();
        for id in ids {
            self.stop(id).await;
        }
        self.start_all().await;
    }

    /// Restarts a printer's connection after it changed, or stops it.
    pub async fn reload(self: &Arc<Self>, printer_id: Uuid) {
        self.stop(printer_id).await;
        match connections::get(&self.pool, printer_id).await {
            Ok(Some(row)) if row.enabled => self.start(row).await,
            Ok(_) => {}
            Err(e) => tracing::warn!("printer connection {printer_id}: {e}"),
        }
    }

    pub async fn stop(&self, printer_id: Uuid) {
        if let Some(r) = self.running.lock().await.remove(&printer_id) {
            r.task.abort();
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
        self.stop(printer_id).await;
        self.running.lock().await.insert(
            printer_id,
            Running {
                task: tokio::spawn(async {}),
                live: Arc::new(RwLock::new(live)),
            },
        );
    }

    /// Leaves a printer offline with the reason, without connecting.
    async fn park(&self, printer_id: Uuid, live: Arc<RwLock<Live>>, message: &str) {
        {
            let mut l = live.write().await;
            l.state = LinkState::Offline;
            l.message = Some(message.into());
        }
        self.running.lock().await.insert(
            printer_id,
            Running {
                task: tokio::spawn(async {}),
                live,
            },
        );
    }

    async fn start(self: &Arc<Self>, row: Stored) {
        let live = Arc::new(RwLock::new(Live {
            state: LinkState::Connecting,
            ..Default::default()
        }));
        // A connection that goes through a helper is never made directly:
        // its address is on the helper's network, and its access code goes
        // only there. No helper is connected yet, so it waits.
        if row.helper_id.is_some() {
            return self.park(row.printer_id, live, HELPER_AWAY).await;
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
            let message = "Rollcall couldn't check whether this account may connect to this \
                           address. Save the connection again, or restart Rollcall.";
            return self.park(row.printer_id, live, message).await;
        };
        if reach.refuses_target(&row.host).await {
            tracing::info!(
                "printer {}: not connecting to {}: {}",
                row.printer_id,
                row.host,
                reach.why()
            );
            let message = match reach {
                Reach::Public => "An admin has turned off local network addresses for non-admins.",
                _ => {
                    "Only an admin can connect to an address on the machine Rollcall runs on \
                     (like localhost) or a link-local address."
                }
            };
            return self.park(row.printer_id, live, message).await;
        }
        let task = match row.kind() {
            // Each stops when the server shuts down.
            Some(ConnectionKind::Bambu) => self.events.spawn(follow_bambu::run(
                self.pool.clone(),
                self.events.clone(),
                row.clone(),
                live.clone(),
                dial::Dial::Direct(reach),
            )),
            Some(ConnectionKind::Moonraker) => self.events.spawn(follow_moonraker::run(
                self.pool.clone(),
                self.events.clone(),
                row.clone(),
                live.clone(),
                reach,
            )),
            Some(ConnectionKind::PrusaLink) => self.events.spawn(follow_prusalink::run(
                self.pool.clone(),
                self.events.clone(),
                row.clone(),
                live.clone(),
                reach,
            )),
            Some(ConnectionKind::OctoPrint) => self.events.spawn(follow_octoprint::run(
                self.pool.clone(),
                self.events.clone(),
                row.clone(),
                live.clone(),
                reach,
            )),
            None => return,
        };
        self.running
            .lock()
            .await
            .insert(row.printer_id, Running { task, live });
    }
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
}
