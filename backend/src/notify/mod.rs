//! Notifications: tells you, through ntfy, a webhook, email or Home
//! Assistant, when a spool runs low, a print needs a spool picked, or an open
//! spool is due for drying, and about the shop's orders. Each is told once; when it clears it can be
//! told again. It counts as told once a channel has taken it, so an outage
//! holds it back instead of losing it. Also runs the Home Assistant MQTT
//! sensors (`homeassistant`).
//!
//! Everything told is read from what is true now, so nothing is queued.
//! Something that happens at a moment (a print finished, a spool was used
//! up, a backup failed) is "true" for a day (`RECENT`) after it happened:
//! told once like the rest, and still told after an outage shorter than
//! that.

mod current;
mod event;
pub mod homeassistant;
pub mod ingest;
mod send;

use current::error_state;
use event::item;
pub use event::{Event, Item, Message, message};
pub use send::{signature, webhook_payload};

use crate::{
    connect::Connections,
    db::Db,
    error::AppResult,
    events::Events,
    models::LinkState,
    repo::{
        connections,
        notifications::{self, Channel},
        orders,
    },
};
use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    hash::{Hash, Hasher},
    sync::{Arc, Mutex, OnceLock},
    time::Duration,
};
use tokio::{sync::broadcast::error::RecvError, time::Instant};
use uuid::Uuid;

/// How often everything is checked, for drying that comes due with time.
const SWEEP: Duration = Duration::from_secs(15 * 60);
/// How long after a change to check, so a burst of changes is one check.
const SETTLE: Duration = Duration::from_secs(5);
/// How long a channel that failed is left alone; doubles with each failure
/// in a row, up to `SWEEP`. Also how often the ones left alone are looked at.
const REST: Duration = Duration::from_secs(60);

/// How long something that happened at a moment is still told: a print
/// that finished, a spool used up, a backup. An outage shorter than this
/// loses nothing.
const RECENT: chrono::Duration = chrono::Duration::hours(24);
/// How long a printer is out of reach before it's told as offline, so a
/// restart or a short Wi-Fi drop isn't.
pub const OFFLINE_GRACE: Duration = Duration::from_secs(10 * 60);
/// A humidity that was told stays told until it's this far under the limit,
/// so a reading wavering around the limit is one message.
const HUMIDITY_SLACK: Decimal = Decimal::from_parts(3, 0, 0, false, 0);

/// A channel that failed, and when to try it again.
struct Rest {
    owner: Uuid,
    failures: u32,
    until: Instant,
    /// What it was set to when it failed: changed, it's tried straight away.
    settings: u64,
}

fn rest_after(failures: u32) -> Duration {
    REST.saturating_mul(1 << failures.saturating_sub(1).min(10))
        .min(SWEEP)
}

fn settings(c: &Channel) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (&c.kind, &c.url, &c.token, &c.target).hash(&mut h);
    h.finish()
}
/// Changes under these API paths can start or clear an event.
const TOPICS: &[&str] = &[
    "spools",
    "prints",
    "settings",
    "materials",
    "filaments",
    "locations",
    "notifications",
    // A wear limit, an item going on or off a printer, the days to be
    // warned ahead of a filament running out.
    "equipment",
    // A maintenance task added, changed or done, and the printers it's on.
    "maintenance",
    "printers",
    "reorder",
    // Backups, made by hand (`/api/admin/backups`) or by the schedule.
    "admin",
    "backups",
    // Orders and their payments, and what Etsy brings in.
    "orders",
];

/// What's true now for an account.
#[derive(Default)]
struct Now {
    /// By event key.
    events: BTreeMap<String, (Event, Item)>,
    /// Printers told as offline that are back, by that key.
    back: Vec<(String, Item)>,
    /// When something will become true by time alone (a spool is dry, a
    /// printer has been away long enough), to look again then.
    due: Option<DateTime<Utc>>,
}

impl Now {
    fn put(&mut self, key: String, event: Event, item: Item) {
        self.events.insert(key, (event, item));
    }

    fn look_at(&mut self, at: DateTime<Utc>) {
        self.due = Some(self.due.map_or(at, |d| d.min(at)));
    }
}

pub use crate::net::LOCAL_OFF;

/// What the checking task is to do next, noted by the task that hears
/// about changes. Noting the same account twice checks it once.
#[derive(Default)]
struct Work {
    /// Every account with a channel: the sweep, or changes that were missed.
    everyone: bool,
    /// Accounts with something held back or come due.
    due: bool,
    /// Accounts something changed for.
    users: HashSet<Uuid>,
    /// Accounts that changed an order: everyone in their shop is told.
    shops: HashSet<Uuid>,
}

pub struct Notifier {
    pool: Db,
    http: reqwest::Client,
    /// For channels of non-admins: never reaches the machine Rollcall runs
    /// on or a link-local address, by name or by redirect.
    network_http: reqwest::Client,
    /// For channels of non-admins while local network addresses are off for
    /// them: refuses names with a local address, and redirects to one.
    public_http: reqwest::Client,
    /// The address Rollcall is reached at, for links (`PUBLIC_URL`).
    public_url: Option<String>,
    mqtt_status: Mutex<String>,
    mqtt_reload: tokio::sync::Notify,
    /// Channels that failed, by id, until they deliver again.
    resting: Mutex<HashMap<Uuid, Rest>>,
    /// One check at a time, so two can't tell the same thing.
    scanning: tokio::sync::Mutex<()>,
    /// The printer connections, for telling when one is offline.
    printers: OnceLock<Arc<Connections>>,
    /// Since when each printer has been out of reach.
    away: Mutex<HashMap<Uuid, Instant>>,
    /// How long a printer is out of reach before that's told.
    offline_grace: Mutex<Duration>,
    /// When to look at an account again by time alone (`Now::due`).
    due: Mutex<HashMap<Uuid, DateTime<Utc>>>,
    /// What the printers of each account looked like at the last look, to
    /// check the account when it changes.
    printer_looks: Mutex<HashMap<Uuid, u64>>,
}

impl Notifier {
    pub fn new(pool: Db, public_url: Option<String>) -> Arc<Self> {
        Arc::new(Self {
            pool,
            http: reqwest::Client::builder()
                .connect_timeout(Duration::from_secs(10))
                .timeout(Duration::from_secs(30))
                .build()
                .expect("an HTTP client"),
            network_http: crate::net::Reach::Network
                .client(
                    reqwest::Client::builder()
                        .connect_timeout(Duration::from_secs(10))
                        .timeout(Duration::from_secs(30)),
                )
                .build()
                .expect("an HTTP client"),
            public_http: reqwest::Client::builder()
                .connect_timeout(Duration::from_secs(10))
                .timeout(Duration::from_secs(30))
                // A proxy from the environment would look names up itself.
                .no_proxy()
                .dns_resolver(Arc::new(crate::net::PublicOnly))
                .redirect(reqwest::redirect::Policy::custom(|attempt| {
                    if attempt.previous().len() >= 10 {
                        attempt.error("too many redirects")
                    } else if crate::net::is_private_literal(attempt.url()) {
                        attempt.error(if crate::net::hosted() {
                            crate::net::HOSTED_ONLY
                        } else {
                            "redirect to a local network address"
                        })
                    } else {
                        attempt.follow()
                    }
                }))
                .build()
                .expect("an HTTP client"),
            public_url: public_url.map(|u| u.trim_end_matches('/').to_string()),
            mqtt_status: Mutex::new("off".into()),
            mqtt_reload: tokio::sync::Notify::new(),
            resting: Mutex::new(HashMap::new()),
            scanning: tokio::sync::Mutex::new(()),
            printers: OnceLock::new(),
            away: Mutex::new(HashMap::new()),
            offline_grace: Mutex::new(OFFLINE_GRACE),
            due: Mutex::new(HashMap::new()),
            printer_looks: Mutex::new(HashMap::new()),
        })
    }

    /// Gives it the printer connections, so a printer that goes offline or
    /// reports an error can be told. Without them those events never fire.
    pub fn watch_printers(&self, printers: Arc<Connections>) {
        let _ = self.printers.set(printers);
    }

    /// Starts checking for events, and the Home Assistant sensors.
    ///
    /// Two tasks: one hears about changes and keeps the time, and only
    /// notes what to check; the other does the checks, one round at a time.
    /// A check that waits on a slow channel holds up the next check, never
    /// the changes coming in, so they don't pile up and get lost.
    pub fn start(self: &Arc<Self>, events: &Events) {
        let work = Arc::new(Mutex::new(Work::default()));
        let ready = Arc::new(tokio::sync::Notify::new());
        tokio::spawn(
            self.clone()
                .check(work.clone(), ready.clone(), events.clone()),
        );

        let mut rx = events.subscribe();
        let events_ = events.clone();
        tokio::spawn(async move {
            let closed = events_.closed();
            tokio::pin!(closed);
            let note = |f: &dyn Fn(&mut Work)| {
                if let Ok(mut w) = work.lock() {
                    f(&mut w);
                }
                ready.notify_one();
            };
            let mut dirty: HashSet<Uuid> = HashSet::new();
            let mut shops: HashSet<Uuid> = HashSet::new();
            let mut flush: Option<Instant> = None;
            let mut sweep = tokio::time::interval(SWEEP);
            let mut retry = tokio::time::interval(REST);
            retry.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            loop {
                tokio::select! {
                    _ = &mut closed => break,
                    _ = sweep.tick() => note(&|w| w.everyone = true),
                    _ = retry.tick() => note(&|w| w.due = true),
                    change = rx.recv() => match change {
                        Ok(c) if TOPICS.contains(&c.topic.as_str()) => {
                            dirty.extend(c.users.iter().copied());
                            if c.topic == "orders" {
                                shops.extend(c.users.iter().copied());
                            }
                            flush.get_or_insert(Instant::now() + SETTLE);
                        }
                        Ok(_) => {}
                        Err(RecvError::Lagged(_)) => note(&|w| w.everyone = true),
                        Err(RecvError::Closed) => break,
                    },
                    _ = tokio::time::sleep_until(flush.unwrap_or_else(Instant::now)), if flush.is_some() => {
                        flush = None;
                        let users = std::mem::take(&mut dirty);
                        let sellers = std::mem::take(&mut shops);
                        note(&|w| {
                            w.users.extend(users.iter().copied());
                            w.shops.extend(sellers.iter().copied());
                        });
                    }
                }
            }
        });
        homeassistant::spawn(self.clone(), events);
    }

    /// Does the checks [`Notifier::start`] notes, until the server shuts
    /// down: a check that's running finishes, no other starts.
    async fn check(
        self: Arc<Self>,
        work: Arc<Mutex<Work>>,
        ready: Arc<tokio::sync::Notify>,
        events: Events,
    ) {
        let closed = events.closed();
        tokio::pin!(closed);
        loop {
            tokio::select! {
                biased;
                _ = &mut closed => break,
                _ = ready.notified() => {}
            }
            let Work {
                everyone,
                due,
                mut users,
                shops,
            } = work
                .lock()
                .map(|mut w| std::mem::take(&mut *w))
                .unwrap_or_default();
            if everyone {
                self.scan_all().await;
            }
            // Something is held back for a channel that failed, has come
            // due by time, or a printer's state changed.
            if due {
                users.extend(self.rested());
                users.extend(self.come_due());
                users.extend(self.printers_changed().await);
            }
            for user in shops {
                match orders::shop_people(&self.pool, user).await {
                    Ok(people) => users.extend(people),
                    Err(e) => tracing::warn!("notifications: {e}"),
                }
            }
            for user in users {
                if let Err(e) = self.scan(user).await {
                    tracing::warn!("notifications: {e}");
                }
            }
        }
    }

    async fn scan_all(&self) {
        let owners: Vec<Uuid> = match notifications::enabled(&self.pool, None).await {
            Ok(c) => c.into_iter().map(|c| c.owner_id).collect(),
            Err(e) => {
                tracing::warn!("notifications: {e}");
                return;
            }
        };
        let owners: HashSet<Uuid> = owners.into_iter().collect();
        let mut ok = true;
        for owner in owners {
            if let Err(e) = self.scan(owner).await {
                tracing::warn!("notifications: {e}");
                ok = false;
            }
        }
        crate::metrics::task("notifications", ok);
    }

    /// Tells a printer as offline after `grace` instead of `OFFLINE_GRACE`.
    /// For tests, which can't wait ten minutes.
    #[doc(hidden)]
    pub fn set_offline_grace(&self, grace: Duration) {
        if let Ok(mut g) = self.offline_grace.lock() {
            *g = grace;
        }
    }

    fn grace(&self) -> Duration {
        self.offline_grace.lock().map_or(OFFLINE_GRACE, |g| *g)
    }

    /// How long a printer has been out of reach, noting when it began;
    /// None when it's reachable or not followed at all.
    fn away_for(&self, printer: Uuid, state: LinkState) -> Option<Duration> {
        let mut away = self.away.lock().ok()?;
        if matches!(state, LinkState::Offline | LinkState::Connecting) {
            Some(away.entry(printer).or_insert_with(Instant::now).elapsed())
        } else {
            away.remove(&printer);
            None
        }
    }

    /// The accounts whose time has come (`Now::due`).
    fn come_due(&self) -> HashSet<Uuid> {
        let at = crate::db::now();
        let Ok(mut due) = self.due.lock() else {
            return HashSet::new();
        };
        let users: HashSet<Uuid> = due
            .iter()
            .filter(|(_, t)| **t <= at)
            .map(|(u, _)| *u)
            .collect();
        due.retain(|u, _| !users.contains(u));
        users
    }

    /// The accounts with a printer that went out of reach, has been away
    /// long enough to tell, came back, or reports an error, since the last
    /// look. Public for tests.
    #[doc(hidden)]
    pub async fn printers_changed(&self) -> HashSet<Uuid> {
        let Some(printers) = self.printers.get() else {
            return HashSet::new();
        };
        let mut rows = match connections::enabled(&self.pool).await {
            Ok(rows) => rows,
            Err(e) => {
                tracing::warn!("notifications: {e}");
                return HashSet::new();
            }
        };
        // A hosted Rollcall follows only the printers that go through a
        // connector, so only those go away or come back (see
        // `current::printers`).
        if crate::net::hosted() {
            rows.retain(|r| r.connector_id.is_some());
        }
        rows.sort_by_key(|r| r.printer_id);
        let mut looks: HashMap<Uuid, std::collections::hash_map::DefaultHasher> = HashMap::new();
        for r in rows {
            let live = printers.live(r.printer_id).await;
            let away = self.away_for(r.printer_id, live.state);
            (
                r.printer_id,
                away.is_some(),
                away.is_some_and(|a| a >= self.grace()),
                error_state(&live),
                (live.state == LinkState::Online).then_some(&live.faults),
            )
                .hash(looks.entry(r.owner_id).or_default());
        }
        let looks: HashMap<Uuid, u64> = looks.into_iter().map(|(u, h)| (u, h.finish())).collect();
        let Ok(mut before) = self.printer_looks.lock() else {
            return HashSet::new();
        };
        let changed = looks
            .iter()
            .filter(|(u, look)| before.get(*u) != Some(*look))
            .map(|(u, _)| *u)
            // An account whose last printer went: what was told is cleared.
            .chain(before.keys().filter(|u| !looks.contains_key(*u)).copied())
            .collect();
        *before = looks;
        changed
    }

    /// Whether a channel failed a moment ago and is being left alone.
    fn resting(&self, c: &Channel) -> bool {
        self.resting.lock().is_ok_and(|r| {
            r.get(&c.id)
                .is_some_and(|r| r.settings == settings(c) && r.until > Instant::now())
        })
    }

    /// Notes how a send went: a failure rests the channel, longer each time.
    fn went(&self, c: &Channel, ok: bool) {
        let Ok(mut resting) = self.resting.lock() else {
            return;
        };
        if ok {
            resting.remove(&c.id);
            return;
        }
        let settings = settings(c);
        let failures = match resting.get(&c.id) {
            Some(r) if r.settings == settings => r.failures + 1,
            _ => 1,
        };
        resting.insert(
            c.id,
            Rest {
                owner: c.owner_id,
                failures,
                until: Instant::now() + rest_after(failures),
                settings,
            },
        );
    }

    /// The accounts with a channel whose rest is over.
    fn rested(&self) -> HashSet<Uuid> {
        let now = Instant::now();
        self.resting
            .lock()
            .map(|r| {
                r.values()
                    .filter(|r| r.until <= now)
                    .map(|r| r.owner)
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Forgets the failures of an account's channels, but for `held`, the
    /// ones something is held back for: the rest get the next thing straight
    /// away, and nothing is looked at again on their account.
    fn wake(&self, owner: Uuid, held: &HashSet<Uuid>) {
        if let Ok(mut resting) = self.resting.lock() {
            resting.retain(|id, r| r.owner != owner || held.contains(id));
        }
    }

    /// Tells an account's channels what's new since the last check. Something
    /// is remembered as told once a channel took it (or none wants it), so
    /// with every channel down it's told when one is back. A channel that
    /// failed is left alone for a while (`REST`) instead of tried on every
    /// change.
    pub async fn scan(&self, owner: Uuid) -> AppResult<()> {
        let _one = self.scanning.lock().await;
        let channels = notifications::enabled(&self.pool, Some(owner)).await?;
        if channels.is_empty() {
            self.wake(owner, &HashSet::new());
            return Ok(());
        }
        // Things that happened at a moment count for a day, but not from
        // before the account had anywhere to be told.
        let first = channels.iter().map(|c| c.created_at).min();
        let since = first
            .unwrap_or_else(crate::db::now)
            .max(crate::db::now() - RECENT);
        let told: HashSet<String> = notifications::told(&self.pool, owner)
            .await?
            .into_iter()
            .collect();
        let now = self.current(owner, since, &told).await?;
        if let Ok(mut due) = self.due.lock() {
            match now.due {
                Some(at) => due.insert(owner, at),
                None => due.remove(&owner),
            };
        }
        let gone: Vec<String> = told
            .iter()
            .filter(|k| !now.events.contains_key(*k) && !now.back.iter().any(|(b, _)| b == *k))
            .cloned()
            .collect();
        notifications::forget(&self.pool, owner, &gone).await?;
        let mut by_event: BTreeMap<Event, (Vec<String>, Vec<Item>)> = BTreeMap::new();
        for (key, (event, item)) in now.events.iter().filter(|(k, _)| !told.contains(*k)) {
            let (keys, items) = by_event.entry(*event).or_default();
            keys.push(key.clone());
            items.push(item.clone());
        }
        // A printer that's back: its "offline" is forgotten once that's told.
        for (key, item) in &now.back {
            let (keys, items) = by_event.entry(Event::PrinterOnline).or_default();
            keys.push(key.clone());
            items.push(item.clone());
        }

        // Decided once, so a channel that fails one message still gets the others.
        let awake: HashSet<Uuid> = channels
            .iter()
            .filter(|c| !self.resting(c))
            .map(|c| c.id)
            .collect();
        let mut tried: HashSet<Uuid> = HashSet::new();
        let mut failed: HashSet<Uuid> = HashSet::new();
        let mut held: HashSet<Uuid> = HashSet::new();
        for (event, (keys, items)) in by_event {
            let msg = message(event, items);
            let wanted: Vec<&Channel> = channels.iter().filter(|c| event.wanted(c)).collect();
            tracing::debug!(
                "notifications: {} ({} item(s)) for account {owner}: {}",
                event.key(),
                keys.len(),
                if wanted.is_empty() {
                    "no channel wants it".to_string()
                } else {
                    wanted
                        .iter()
                        .map(|c| {
                            let rest = if awake.contains(&c.id) {
                                ""
                            } else {
                                ", resting after a failure"
                            };
                            format!("{:?} ({}{rest})", c.name, c.kind)
                        })
                        .collect::<Vec<_>>()
                        .join(", ")
                }
            );
            // Nobody wants it: it's not kept for a channel that might, later.
            let mut delivered = wanted.is_empty();
            for c in wanted.iter().filter(|c| awake.contains(&c.id)) {
                let result = self.send(c, &msg).await;
                crate::metrics::notification(&c.kind, result.is_ok());
                tried.insert(c.id);
                match &result {
                    Ok(()) => delivered = true,
                    Err(_) => {
                        failed.insert(c.id);
                    }
                }
                if let Err(e) =
                    notifications::sent(&self.pool, c.id, result.as_ref().err().map(String::as_str))
                        .await
                {
                    tracing::warn!("notifications: {e}");
                }
            }
            if delivered && event == Event::PrinterOnline {
                notifications::forget(&self.pool, owner, &keys).await?;
            } else if delivered {
                notifications::remember(&self.pool, owner, &keys).await?;
            } else {
                tracing::debug!(
                    "notifications: {} held back until a channel takes it",
                    event.key()
                );
                held.extend(wanted.iter().map(|c| c.id));
            }
        }
        for c in channels.iter().filter(|c| tried.contains(&c.id)) {
            self.went(c, !failed.contains(&c.id));
        }
        self.wake(owner, &held);
        Ok(())
    }

    pub fn mqtt_status(&self) -> String {
        self.mqtt_status
            .lock()
            .map(|s| s.clone())
            .unwrap_or_default()
    }

    fn set_mqtt_status(&self, s: impl Into<String>) {
        if let Ok(mut st) = self.mqtt_status.lock() {
            *st = s.into();
        }
    }

    /// The MQTT settings changed: reconnect with them.
    pub fn reload_mqtt(&self) {
        self.mqtt_reload.notify_one();
    }

    pub fn pool(&self) -> &Db {
        &self.pool
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failing_channel_rests_longer_each_time() {
        assert_eq!(rest_after(1), REST);
        assert_eq!(rest_after(2), REST * 2);
        assert_eq!(rest_after(4), REST * 8);
        assert_eq!(rest_after(5), SWEEP, "never longer than a sweep");
        assert_eq!(rest_after(u32::MAX), SWEEP);
    }
}
