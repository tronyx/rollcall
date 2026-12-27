//! The helpers that are connected right now: each paired helper keeps one
//! tunnel open to Rollcall, and this is where the rest of Rollcall asks
//! about them.
//!
//! The tunnel's route ([`crate::routes`]) puts a helper here once it has
//! shaken hands, and runs the tunnel until it ends. Anything else that
//! must end one (the helper was removed, a backup was restored, Rollcall
//! is stopping) asks here, and the tunnel's own task closes its WebSocket
//! with the code for that reason.

use crate::models::ConnectionKind;
use crate::tunnel::frame::ListEntry;
use crate::tunnel::mux::Mux;
use std::collections::{HashMap, HashSet};
use std::net::IpAddr;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use tokio::sync::{oneshot, watch};
use uuid::Uuid;

/// How often a helper is sent a WebSocket ping.
pub const PING_EVERY: Duration = Duration::from_secs(20);
/// How long a helper may say nothing at all, not even answer a ping,
/// before it counts as gone.
pub const SILENCE: Duration = Duration::from_secs(60);
/// How many connections one helper may have open that haven't said hello
/// yet. A helper has one tunnel, so one is all it needs; the second is for
/// the one that comes back while its last try still hangs.
pub const MAX_HANDSHAKES: usize = 2;
/// How long stopping waits for the tunnels to say goodbye.
const GOODBYE: Duration = Duration::from_secs(2);

/// Why Rollcall ends a tunnel itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// The helper was removed: its key is gone.
    Removed,
    /// The same helper connected again. The newer tunnel is the one kept.
    Replaced,
    /// A backup was restored: the helpers are whoever it says now.
    Restored,
    /// Rollcall is stopping.
    Stopping,
}

/// One connected helper.
struct Tunnel {
    /// Which of the helper's tunnels this is: no two have the same
    /// number, and one that entered later has a higher one.
    serial: u64,
    /// The helper's name in Rollcall.
    name: String,
    mux: Mux,
    /// The printers on the helper's list, as last checked.
    list: Vec<ListEntry>,
    /// Whether the helper has sent a list yet, an empty one too.
    listed: bool,
    /// Tells the tunnel's task to end it, and why.
    end: oneshot::Sender<Why>,
}

/// The connected helpers, as whoever opens connections through them holds
/// them.
pub type Registry = Arc<Tunnels>;

/// The open tunnels, one for each connected helper.
pub struct Tunnels {
    open: Mutex<HashMap<Uuid, Tunnel>>,
    serial: AtomicU64,
    /// The connections of each helper that haven't said hello yet.
    greeting: Mutex<HashMap<Uuid, usize>>,
    /// Counts up whenever a helper comes or goes, or its list changes.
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
    helper: Uuid,
    serial: u64,
    /// Resolves when something else ends the tunnel, with the reason.
    pub ended: oneshot::Receiver<Why>,
    /// False when the helper was connected already and says the same
    /// about itself: this tunnel only took the older one's place, and
    /// nothing anyone is shown changed.
    pub news: bool,
}

/// One connection of a helper that hasn't said hello yet. It stops
/// counting when this is dropped.
pub struct Greeting {
    tunnels: Arc<Tunnels>,
    helper: Uuid,
}

impl Drop for Greeting {
    fn drop(&mut self) {
        let mut greeting = self.tunnels.greeting();
        if let Some(n) = greeting.get_mut(&self.helper) {
            *n -= 1;
            if *n == 0 {
                greeting.remove(&self.helper);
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

    /// Counts a connection of `helper` that is about to shake hands. None
    /// when it has [`MAX_HANDSHAKES`] of those open already: a key can't
    /// be used to hold any number of silent connections.
    pub fn greet(self: &Arc<Self>, helper: Uuid) -> Option<Greeting> {
        let mut greeting = self.greeting();
        let n = greeting.entry(helper).or_default();
        if *n >= MAX_HANDSHAKES {
            return None;
        }
        *n += 1;
        Some(Greeting {
            tunnels: self.clone(),
            helper,
        })
    }

    fn wake(&self) {
        self.changed.send_modify(|n| *n += 1);
    }

    /// Whether `helper` is connected right now.
    pub fn connected(&self, helper: Uuid) -> bool {
        self.open().get(&helper).is_some_and(|t| !t.mux.is_gone())
    }

    /// `helper`'s tunnel, to open connections through, while it is
    /// connected.
    pub fn get(&self, helper: Uuid) -> Option<Mux> {
        self.open()
            .get(&helper)
            .filter(|t| !t.mux.is_gone())
            .map(|t| t.mux.clone())
    }

    /// `helper`'s tunnel with its number, while it is connected. No two
    /// tunnels have the same number: another number is another tunnel,
    /// and whatever was open in the one before is over.
    pub fn tunnel(&self, helper: Uuid) -> Option<(u64, Mux)> {
        self.open()
            .get(&helper)
            .filter(|t| !t.mux.is_gone())
            .map(|t| (t.serial, t.mux.clone()))
    }

    /// The printers each connected helper has on its list: the helper, its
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

    /// Changes whenever a helper connects or goes, when a connected helper
    /// sends its first list, and whenever its list changes after that:
    /// what a printer's connection that waits for its helper watches. A
    /// helper may send lists as fast as it likes, so whoever watches this
    /// must do little for each change, or not look at every one.
    pub fn changed(&self) -> watch::Receiver<u64> {
        self.changed.subscribe()
    }

    /// Puts a helper that just shook hands among the connected ones. A
    /// tunnel the same helper already had is ended: the new one replaces
    /// it. None while Rollcall is stopping, when no tunnel is taken on.
    pub fn enter(self: &Arc<Self>, helper: Uuid, name: &str, mux: Mux) -> Option<Place> {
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
            (serial, open.insert(helper, tunnel))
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
            helper,
            serial,
            ended,
            news,
        })
    }

    /// Closes `helper`'s tunnel at once, when it has one: its key was just
    /// taken away.
    pub fn close(&self, helper: Uuid) {
        let tunnel = self.open().remove(&helper);
        if let Some(tunnel) = tunnel {
            tunnel.close(Why::Removed);
            self.wake();
        }
    }

    /// Closes every tunnel at once: a backup was just restored, so the
    /// helpers and their keys are whoever the backup says. A helper whose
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
    /// one, and waits a moment for them to tell their helpers.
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

    /// The helper's name changed in Rollcall.
    pub fn renamed(&self, helper: Uuid, name: &str) {
        if let Some(tunnel) = self.open().get_mut(&helper) {
            tunnel.name = name.to_string();
        }
    }

    /// How often a helper is pinged, and how long it may be silent
    /// ([`PING_EVERY`] and [`SILENCE`] unless a test set others).
    pub fn patience(&self) -> (Duration, Duration) {
        *self.patience.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// For tests: pings every `ping`, and a helper is gone after `silence`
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
    /// Keeps the helper's list, as it just sent it: the entries that are
    /// usable. False when that is the list it had already, or when this
    /// tunnel isn't the helper's any more, and nothing changed. Its first
    /// list is a change even when it is empty: until then nobody knew
    /// what the helper serves, and now it is known to serve nothing.
    pub fn listed(&self, entries: &[ListEntry]) -> bool {
        let list = usable(entries);
        {
            let mut open = self.tunnels.open();
            let Some(tunnel) = open.get_mut(&self.helper) else {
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
            // A newer tunnel of the same helper stays.
            match open.get(&self.helper) {
                Some(t) if t.serial == self.serial => open.remove(&self.helper),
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

/// The entries of a helper's list that Rollcall can use, in the helper's
/// order: a kind of printer it knows, an address that is one, and at least
/// one port. The rest are left out, and so is an entry that is there
/// twice. Host names are kept in lower case, and a port once. The tunnel
/// already cleaned every text and cut it to its limit; what a kind or an
/// address is, it left to this.
pub fn usable(entries: &[ListEntry]) -> Vec<ListEntry> {
    let mut list: Vec<ListEntry> = Vec::new();
    for entry in entries {
        let mut entry = entry.clone();
        let mut seen = HashSet::new();
        entry.ports.retain(|port| *port != 0 && seen.insert(*port));
        // A host name is the same in any case.
        entry.host.make_ascii_lowercase();
        let ok = ConnectionKind::parse(&entry.kind).is_some()
            && is_address(&entry.host)
            && !entry.ports.is_empty();
        if ok && !list.contains(&entry) {
            list.push(entry);
        }
    }
    list
}

/// Whether `host` is written like an address a printer can have: an IPv4
/// or IPv6 address, or a host name of letters, digits and hyphens in
/// parts between dots. Nothing else: no port, no path, no user, no
/// spaces, and no letters outside ASCII, which can look like others.
pub fn is_address(host: &str) -> bool {
    if host.parse::<IpAddr>().is_ok() {
        return true;
    }
    let label = |part: &str| {
        (1..=63).contains(&part.len())
            && part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            && !part.starts_with('-')
            && !part.ends_with('-')
    };
    host.len() <= crate::tunnel::frame::MAX_HOST && host.split('.').all(label)
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn an_address_is_an_ip_or_a_host_name() {
        for ok in [
            "192.168.1.50",
            "fd00::1",
            "::1",
            "voron.local",
            "printer",
            "x1c-01.lan",
            "3dprinter.example.com",
            &format!("{}.local", "a".repeat(63)),
        ] {
            assert!(is_address(ok), "{ok}");
        }
        for bad in [
            "",
            ".",
            "voron.local.",
            ".local",
            "a..b",
            "two words",
            "voron.local:7125",
            "[fd00::1]",
            "fd00::1%eth0",
            "user@voron.local",
            "voron.local/path",
            "http://voron.local",
            "-voron.local",
            "voron-.local",
            "under_score.local",
            "bücher.local",
            "vоron.local",
            "voron.local?x=1",
            "voron.local#x",
            "a\\b",
            &format!("{}.local", "a".repeat(64)),
            &["a"; 128].join("."),
        ] {
            assert!(!is_address(bad), "{bad}");
        }
    }

    #[test]
    fn only_usable_entries_are_kept() {
        let good = entry("bambu", "192.168.1.50", &[8883, 990]);
        let list = [
            good.clone(),
            entry("teapot", "192.168.1.51", &[80]),
            entry("", "192.168.1.51", &[80]),
            entry("BAMBU", "192.168.1.51", &[8883]),
            entry("moonraker", "not an address", &[7125]),
            entry("moonraker", "192.168.1.52", &[]),
            entry("moonraker", "192.168.1.52", &[0]),
            entry("octoprint", "OctoPi.Local", &[0, 80, 5000, 80]),
            entry("octoprint", "octopi.local", &[80, 5000]),
            entry("prusalink", "FD00::1", &[80]),
            good.clone(),
        ];
        assert_eq!(
            usable(&list),
            vec![
                good,
                entry("octoprint", "octopi.local", &[80, 5000]),
                entry("prusalink", "fd00::1", &[80]),
            ]
        );
        assert!(usable(&[]).is_empty());
    }
}
