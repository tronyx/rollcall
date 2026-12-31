//! The connectors that are connected right now: each paired connector keeps one
//! tunnel open to Rollcall, and this is where the rest of Rollcall asks
//! about them.
//!
//! The tunnel's route ([`crate::routes`]) puts a connector here once it has
//! shaken hands, and runs the tunnel until it ends. Anything else that
//! must end one (the connector was removed, a backup was restored, Rollcall
//! is stopping) asks here, and the tunnel's own task closes its WebSocket
//! with the code for that reason.

use crate::tunnel::frame::ListEntry;
use crate::tunnel::mux::Mux;
use rollcall_link::addr::usable;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use tokio::sync::{oneshot, watch};
use uuid::Uuid;

/// How often a connector is sent a WebSocket ping.
pub const PING_EVERY: Duration = Duration::from_secs(20);
/// How long a connector may say nothing at all, not even answer a ping,
/// before it counts as gone.
pub const SILENCE: Duration = Duration::from_secs(60);
/// How many connections one connector may have open that haven't said hello
/// yet. A connector has one tunnel, so one is all it needs; the second is for
/// the one that comes back while its last try still hangs.
pub const MAX_HANDSHAKES: usize = 2;
/// How long stopping waits for the tunnels to say goodbye.
const GOODBYE: Duration = Duration::from_secs(2);

/// Why Rollcall ends a tunnel itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// The connector was removed: its key is gone.
    Removed,
    /// The same connector connected again. The newer tunnel is the one kept.
    Replaced,
    /// A backup was restored: the connectors are whoever it says now.
    Restored,
    /// Rollcall is stopping.
    Stopping,
}

/// One connected connector.
struct Tunnel {
    /// Which of the connector's tunnels this is: no two have the same
    /// number, and one that entered later has a higher one.
    serial: u64,
    /// The connector's name in Rollcall.
    name: String,
    mux: Mux,
    /// The printers on the connector's list, as last checked.
    list: Vec<ListEntry>,
    /// Whether the connector has sent a list yet, an empty one too.
    listed: bool,
    /// Tells the tunnel's task to end it, and why.
    end: oneshot::Sender<Why>,
}

/// The connected connectors, as whoever opens connections through them holds
/// them.
pub type Registry = Arc<Tunnels>;

/// The open tunnels, one for each connected connector.
pub struct Tunnels {
    open: Mutex<HashMap<Uuid, Tunnel>>,
    serial: AtomicU64,
    /// The connections of each connector that haven't said hello yet.
    greeting: Mutex<HashMap<Uuid, usize>>,
    /// Counts up whenever a connector comes or goes, or its list changes.
    changed: watch::Sender<u64>,
    /// The tunnels whose tasks still run, the ones saying goodbye too.
    running: watch::Sender<usize>,
    stopping: AtomicBool,
    patience: Mutex<(Duration, Duration)>,
}

impl Default for Tunnels {
    fn default() -> Self {
        Self {
            open: Mutex::default(),
            serial: AtomicU64::new(0),
            greeting: Mutex::default(),
            changed: watch::channel(0).0,
            running: watch::channel(0).0,
            stopping: AtomicBool::new(false),
            patience: Mutex::new((PING_EVERY, SILENCE)),
        }
    }
}

/// A tunnel's place among the open ones, held by the tunnel's task. The
/// place is given up when this is dropped.
pub struct Place {
    tunnels: Arc<Tunnels>,
    connector: Uuid,
    serial: u64,
    /// Resolves when something else ends the tunnel, with the reason.
    pub ended: oneshot::Receiver<Why>,
    /// False when the connector was connected already and says the same
    /// about itself: this tunnel only took the older one's place, and
    /// nothing anyone is shown changed.
    pub news: bool,
}

/// One connection of a connector that hasn't said hello yet. It stops
/// counting when this is dropped.
pub struct Greeting {
    tunnels: Arc<Tunnels>,
    connector: Uuid,
}

impl Drop for Greeting {
    fn drop(&mut self) {
        let mut greeting = self.tunnels.greeting();
        if let Some(n) = greeting.get_mut(&self.connector) {
            *n -= 1;
            if *n == 0 {
                greeting.remove(&self.connector);
            }
        }
    }
}

impl Tunnels {
    pub fn new() -> Arc<Self> {
        Arc::default()
    }

    fn open(&self) -> MutexGuard<'_, HashMap<Uuid, Tunnel>> {
        self.open.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn greeting(&self) -> MutexGuard<'_, HashMap<Uuid, usize>> {
        self.greeting.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Counts a connection of `connector` that is about to shake hands. None
    /// when it has [`MAX_HANDSHAKES`] of those open already: a key can't
    /// be used to hold any number of silent connections.
    pub fn greet(self: &Arc<Self>, connector: Uuid) -> Option<Greeting> {
        let mut greeting = self.greeting();
        let n = greeting.entry(connector).or_default();
        if *n >= MAX_HANDSHAKES {
            return None;
        }
        *n += 1;
        Some(Greeting {
            tunnels: self.clone(),
            connector,
        })
    }

    fn wake(&self) {
        self.changed.send_modify(|n| *n += 1);
    }

    /// Whether `connector` is connected right now.
    pub fn connected(&self, connector: Uuid) -> bool {
        self.open()
            .get(&connector)
            .is_some_and(|t| !t.mux.is_gone())
    }

    /// `connector`'s tunnel, to open connections through, while it is
    /// connected.
    pub fn get(&self, connector: Uuid) -> Option<Mux> {
        self.open()
            .get(&connector)
            .filter(|t| !t.mux.is_gone())
            .map(|t| t.mux.clone())
    }

    /// `connector`'s tunnel with its number, while it is connected. No two
    /// tunnels have the same number: another number is another tunnel,
    /// and whatever was open in the one before is over.
    pub fn tunnel(&self, connector: Uuid) -> Option<(u64, Mux)> {
        self.open()
            .get(&connector)
            .filter(|t| !t.mux.is_gone())
            .map(|t| (t.serial, t.mux.clone()))
    }

    /// The printers each connected connector has on its list: the connector, its
    /// name, and the entries that are usable (see [`usable`]).
    pub fn lists(&self) -> Vec<(Uuid, String, Vec<ListEntry>)> {
        let mut lists: Vec<_> = self
            .open()
            .iter()
            .filter(|(_, t)| !t.mux.is_gone())
            .map(|(id, t)| (*id, t.name.clone(), t.list.clone()))
            .collect();
        lists.sort_by(|a, b| (&a.1, a.0).cmp(&(&b.1, b.0)));
        lists
    }

    /// Changes whenever a connector connects or goes, when a connected connector
    /// sends its first list, and whenever its list changes after that: what a
    /// printer's connection that waits for its connector watches. A connector
    /// may send lists as fast as it likes, so whoever watches this must do
    /// little for each change, or not look at every one.
    pub fn changed(&self) -> watch::Receiver<u64> {
        self.changed.subscribe()
    }

    /// Puts a connector that just shook hands among the connected ones. A
    /// tunnel the same connector already had is ended: the new one replaces
    /// it. None while Rollcall is stopping, when no tunnel is taken on.
    pub fn enter(self: &Arc<Self>, connector: Uuid, name: &str, mux: Mux) -> Option<Place> {
        let (end, ended) = oneshot::channel();
        let hello = mux.hello();
        let (serial, before) = {
            let mut open = self.open();
            // Looked at under the lock, so none slips in behind
            // `shut_down`.
            if self.stopping.load(Ordering::SeqCst) {
                return None;
            }
            // Under the lock too, so the numbers go up in the order the
            // tunnels enter.
            let serial = self.serial.fetch_add(1, Ordering::Relaxed);
            let tunnel = Tunnel {
                serial,
                name: name.to_string(),
                mux,
                list: Vec::new(),
                listed: false,
                end,
            };
            (serial, open.insert(connector, tunnel))
        };
        let mut news = true;
        if let Some(before) = before {
            news = before.mux.is_gone() || before.mux.hello() != hello;
            before.close(Why::Replaced);
        }
        self.running.send_modify(|n| *n += 1);
        self.wake();
        Some(Place {
            tunnels: self.clone(),
            connector,
            serial,
            ended,
            news,
        })
    }

    /// Closes `connector`'s tunnel at once, when it has one: its key was just
    /// taken away.
    pub fn close(&self, connector: Uuid) {
        let tunnel = self.open().remove(&connector);
        if let Some(tunnel) = tunnel {
            tunnel.close(Why::Removed);
            self.wake();
        }
    }

    /// Closes every tunnel at once: a backup was just restored, so the
    /// connectors and their keys are whoever the backup says. A connector whose
    /// key is still good connects again by itself.
    pub fn close_all(&self) {
        self.end_all(Why::Restored);
    }

    fn end_all(&self, why: Why) {
        let all: Vec<Tunnel> = self.open().drain().map(|(_, t)| t).collect();
        if all.is_empty() {
            return;
        }
        for tunnel in all {
            tunnel.close(why);
        }
        self.wake();
    }

    /// Closes every tunnel because Rollcall is stopping, takes on no new
    /// one, and waits a moment for them to tell their connectors.
    pub async fn shut_down(&self) {
        // Set under the lock `enter` reads it under.
        {
            let _open = self.open();
            self.stopping.store(true, Ordering::SeqCst);
        }
        self.end_all(Why::Stopping);
        let mut running = self.running.subscribe();
        let _ = tokio::time::timeout(GOODBYE, running.wait_for(|n| *n == 0)).await;
    }

    /// The connector's name changed in Rollcall.
    pub fn renamed(&self, connector: Uuid, name: &str) {
        if let Some(tunnel) = self.open().get_mut(&connector) {
            tunnel.name = name.to_string();
        }
    }

    /// How often a connector is pinged, and how long it may be silent
    /// ([`PING_EVERY`] and [`SILENCE`] unless a test set others).
    pub fn patience(&self) -> (Duration, Duration) {
        *self.patience.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// For tests: pings every `ping`, and a connector is gone after `silence`
    /// with nothing heard. For the tunnels opened from now on.
    pub fn set_patience(&self, ping: Duration, silence: Duration) {
        *self.patience.lock().unwrap_or_else(PoisonError::into_inner) = (ping, silence);
    }
}

impl Tunnel {
    /// Ends the tunnel: what goes through it fails now, and its task is
    /// told why, to close the WebSocket with that.
    fn close(self, why: Why) {
        // The reason first: the task finds it there when the mux stops.
        let _ = self.end.send(why);
        self.mux.close();
    }
}

impl Place {
    /// Keeps the connector's list, as it just sent it: the entries that are
    /// usable. False when that is the list it had already, or when this
    /// tunnel isn't the connector's any more, and nothing changed. Its first
    /// list is a change even when it is empty: until then nobody knew
    /// what the connector serves, and now it is known to serve nothing.
    pub fn listed(&self, entries: &[ListEntry]) -> bool {
        let list = usable(entries);
        {
            let mut open = self.tunnels.open();
            let Some(tunnel) = open.get_mut(&self.connector) else {
                return false;
            };
            if tunnel.serial != self.serial || (tunnel.listed && tunnel.list == list) {
                return false;
            }
            tunnel.list = list;
            tunnel.listed = true;
        }
        self.tunnels.wake();
        true
    }

    /// Takes the tunnel off the list of the connected ones, when it is
    /// still on it: it is over. Its task may go on a moment longer, to
    /// close the WebSocket.
    pub fn leave(&self) {
        let gone = {
            let mut open = self.tunnels.open();
            // A newer tunnel of the same connector stays.
            match open.get(&self.connector) {
                Some(t) if t.serial == self.serial => open.remove(&self.connector),
                _ => None,
            }
        };
        if let Some(tunnel) = gone {
            tunnel.mux.close();
            self.tunnels.wake();
        }
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        self.leave();
        self.tunnels.running.send_modify(|n| *n -= 1);
    }
}
