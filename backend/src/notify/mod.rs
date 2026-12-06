//! Notifications: tells you, through ntfy, a webhook, email or Home
//! Assistant, when a spool runs low, a print needs a spool picked, or an open
//! spool is due for drying. Each is told once; when it clears it can be
//! told again. It counts as told once a channel has taken it, so an outage
//! holds it back instead of losing it. Also runs the Home Assistant MQTT
//! sensors (`homeassistant`).
//!
//! Everything told is read from what is true now, so nothing is queued.
//! Something that happens at a moment (a print finished, a spool was used
//! up, a backup failed) is "true" for a day (`RECENT`) after it happened:
//! told once like the rest, and still told after an outage shorter than
//! that.

pub mod homeassistant;
pub mod ingest;

use crate::{
    connect::Connections,
    db::Db,
    error::AppResult,
    events::Events,
    models::{LinkState, PrintFilter, PrintOutcome, SpoolFilter, SpoolStatus, SpoolView},
    repo::{
        connections, drying, humidity,
        notifications::{self, Channel, ServerRow},
        prints, reorder, spools, wear,
    },
};
use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use serde_json::json;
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
/// The marks for when a spool went to dry (`notifications::marks`).
const DRYING_MARK: &str = "drying:";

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
    "reorder",
    // Backups, made by hand (`/api/admin/backups`) or by the schedule.
    "admin",
    "backups",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Event {
    LowStock,
    Reorder,
    PrintPending,
    PrintNeedsGrams,
    DryingDue,
    PrintFinished,
    PrintFailed,
    PrinterOffline,
    PrinterOnline,
    PrinterError,
    HumidityHigh,
    SpoolEmptied,
    DryingFinished,
    MaintenanceDue,
    BackupFailed,
    BackupOk,
    UpdateAvailable,
    Test,
}

impl Event {
    /// Every event but the test message, for the docs and the tests.
    pub const ALL: &[Event] = &[
        Self::LowStock,
        Self::Reorder,
        Self::PrintPending,
        Self::PrintNeedsGrams,
        Self::DryingDue,
        Self::PrintFinished,
        Self::PrintFailed,
        Self::PrinterOffline,
        Self::PrinterOnline,
        Self::PrinterError,
        Self::HumidityHigh,
        Self::SpoolEmptied,
        Self::DryingFinished,
        Self::MaintenanceDue,
        Self::BackupFailed,
        Self::BackupOk,
        Self::UpdateAvailable,
    ];

    /// The name a webhook gets as `event`.
    pub fn key(self) -> &'static str {
        match self {
            Self::LowStock => "low_stock",
            Self::Reorder => "reorder",
            Self::PrintPending => "print_pending",
            Self::PrintNeedsGrams => "print_needs_grams",
            Self::DryingDue => "drying_due",
            Self::PrintFinished => "print_finished",
            Self::PrintFailed => "print_failed",
            Self::PrinterOffline => "printer_offline",
            Self::PrinterOnline => "printer_online",
            Self::PrinterError => "printer_error",
            Self::HumidityHigh => "humidity_high",
            Self::SpoolEmptied => "spool_emptied",
            Self::DryingFinished => "drying_finished",
            Self::MaintenanceDue => "maintenance_due",
            Self::BackupFailed => "backup_failed",
            Self::BackupOk => "backup_ok",
            Self::UpdateAvailable => "update_available",
            Self::Test => "test",
        }
    }

    fn wanted(self, c: &Channel) -> bool {
        match self {
            // Running low covers both a spool and a filament to reorder.
            Self::LowStock | Self::Reorder => c.on_low_stock,
            // A print that waits, for a spool or for its grams.
            Self::PrintPending | Self::PrintNeedsGrams => c.on_print_pending,
            Self::DryingDue => c.on_drying_due,
            // Whoever hears a printer went offline hears it's back.
            Self::PrinterOnline => c.events.iter().any(|e| e == "printer_offline"),
            Self::Test => true,
            other => c.events.iter().any(|e| e == other.key()),
        }
    }

    /// An emoji name for ntfy.
    fn tag(self) -> &'static str {
        match self {
            Self::LowStock | Self::PrinterError | Self::HumidityHigh => "warning",
            Self::Reorder => "shopping_cart",
            Self::PrintPending | Self::PrintNeedsGrams => "receipt",
            Self::DryingDue => "droplet",
            Self::MaintenanceDue => "wrench",
            Self::PrintFinished | Self::BackupOk | Self::DryingFinished => "white_check_mark",
            Self::PrintFailed | Self::BackupFailed => "x",
            Self::PrinterOffline => "electric_plug",
            Self::PrinterOnline => "satellite",
            Self::SpoolEmptied => "wastebasket",
            Self::UpdateAvailable => "arrow_up",
            Self::Test => "wave",
        }
    }
}

/// One thing to tell: a spool, a print, a printer.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Item {
    /// What `id` is the id of: `spool`, `filament`, `print`, `printer`,
    /// `location`, `equipment`, `backup` or `update`.
    pub kind: &'static str,
    /// None for a backup or an update.
    pub id: Option<Uuid>,
    pub name: String,
    /// "120 g left".
    pub detail: Option<String>,
}

fn item(kind: &'static str, id: Uuid, name: impl Into<String>, detail: Option<String>) -> Item {
    Item {
        kind,
        id: Some(id),
        name: name.into(),
        detail,
    }
}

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

#[derive(Debug, Clone)]
pub struct Message {
    pub event: Event,
    pub title: String,
    pub items: Vec<Item>,
    /// The page to open, under the app, like `/prints?pending`.
    pub path: String,
}

impl Message {
    fn body(&self) -> String {
        if self.items.is_empty() {
            return "Notifications from Rollcall reach you here.".into();
        }
        self.items
            .iter()
            .map(|i| match &i.detail {
                Some(d) => format!("{}: {d}", i.name),
                None => i.name.clone(),
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}

pub use crate::net::LOCAL_OFF;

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

fn spool_name(s: &SpoolView) -> String {
    let product = s.product_name.as_deref().unwrap_or(&s.material_code);
    let mut name = format!("{} {product} · {}", s.brand_name, s.color_name);
    if let Some(code) = &s.label_code {
        name.push_str(&format!(" ({code})"));
    }
    name
}

fn grams(g: rust_decimal::Decimal) -> String {
    format!("{} g left", g.round_dp(0))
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
                        attempt.error("redirect to a local network address")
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
    pub fn start(self: &Arc<Self>, events: &Events) {
        let me = self.clone();
        let mut rx = events.subscribe();
        let events_ = events.clone();
        tokio::spawn(async move {
            // The server shutting down: a check that's running finishes, no
            // other starts.
            let closed = events_.closed();
            tokio::pin!(closed);
            let mut dirty: HashSet<Uuid> = HashSet::new();
            let mut flush: Option<Instant> = None;
            let mut sweep = tokio::time::interval(SWEEP);
            let mut retry = tokio::time::interval(REST);
            // After a long check, one look, not one for each minute missed.
            retry.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            loop {
                tokio::select! {
                    _ = &mut closed => break,
                    _ = sweep.tick() => me.scan_all().await,
                    // Something is held back for a channel that failed, has
                    // come due by time, or a printer's state changed.
                    _ = retry.tick() => {
                        let mut users = me.rested();
                        users.extend(me.come_due());
                        users.extend(me.printers_changed().await);
                        for user in users {
                            if let Err(e) = me.scan(user).await {
                                tracing::warn!("notifications: {e}");
                            }
                        }
                    }
                    change = rx.recv() => match change {
                        Ok(c) if TOPICS.contains(&c.topic.as_str()) => {
                            dirty.extend(c.users.iter().copied());
                            flush.get_or_insert(Instant::now() + SETTLE);
                        }
                        Ok(_) => {}
                        Err(RecvError::Lagged(_)) => me.scan_all().await,
                        Err(RecvError::Closed) => break,
                    },
                    _ = tokio::time::sleep_until(flush.unwrap_or_else(Instant::now)), if flush.is_some() => {
                        flush = None;
                        for user in dirty.drain() {
                            if let Err(e) = me.scan(user).await {
                                tracing::warn!("notifications: {e}");
                            }
                        }
                    }
                }
            }
        });
        homeassistant::spawn(self.clone(), events);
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
    /// look.
    async fn printers_changed(&self) -> HashSet<Uuid> {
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

    /// What's true now for an account. `since` is how far back things that
    /// happened at a moment still count; `told` is what was told already.
    async fn current(
        &self,
        owner: Uuid,
        since: DateTime<Utc>,
        told: &HashSet<String>,
    ) -> AppResult<Now> {
        let mut now = Now::default();
        let mine: Vec<SpoolView> = spools::list_spools(&self.pool, owner, &SpoolFilter::default())
            .await?
            .into_iter()
            .filter(|s| s.owner_id == owner)
            .collect();
        for s in &mine {
            if s.is_low_stock {
                now.put(
                    format!("low:{}", s.id),
                    Event::LowStock,
                    item(
                        "spool",
                        s.id,
                        spool_name(s),
                        Some(grams(s.remaining_weight_g)),
                    ),
                );
            }
            if s.needs_drying
                && let Some(by) = s.dry_by
            {
                now.put(
                    format!("dry:{}:{}", s.id, by.format("%Y-%m-%d")),
                    Event::DryingDue,
                    item("spool", s.id, spool_name(s), None),
                );
            }
        }
        // Used-up spools aren't among the ones listed above.
        for s in notifications::emptied_spools(&self.pool, owner, since).await? {
            let product = s.product_name.as_deref().unwrap_or(&s.material_code);
            let mut name = format!("{} {product} · {}", s.brand_name, s.color_name);
            if let Some(code) = &s.label_code {
                name.push_str(&format!(" ({code})"));
            }
            now.put(
                format!("empty:{}", s.id),
                Event::SpoolEmptied,
                item("spool", s.id, name, None),
            );
        }
        self.humidity(owner, &mine, told, &mut now).await?;
        self.drying(owner, &mine, &mut now).await?;
        // A drying session whose time ran out: the spool is out of the
        // Drying status by then, so it's told as something that happened.
        for d in drying::timed_out(&self.pool, owner, since).await? {
            let detail = d.plan().map(|plan| format!("{plan} are up"));
            now.put(
                format!("dried:{}", d.id),
                Event::DryingFinished,
                item("spool", d.spool_id, d.spool_name, detail),
            );
        }
        // A filament that was told stays told until it's restocked, so a
        // pace that wavers around the days ahead is one message.
        let reordered: HashSet<Uuid> = told
            .iter()
            .filter_map(|k| k.strip_prefix("reorder:")?.parse().ok())
            .collect();
        for r in reorder::to_tell(&self.pool, owner, &reordered).await? {
            now.put(
                format!("reorder:{}", r.filament_id),
                Event::Reorder,
                item("filament", r.filament_id, r.name, Some(r.reason)),
            );
        }
        // Past its "replace after" limit, until its counters are reset.
        for w in wear::due(&self.pool, owner).await? {
            now.put(
                format!("wear:{}", w.equipment_id),
                Event::MaintenanceDue,
                item("equipment", w.equipment_id, w.name, w.due_reason),
            );
        }
        let waiting = prints::list(
            &self.pool,
            owner,
            &PrintFilter {
                pending: true,
                project_id: None,
                model_id: None,
                limit: Some(100),
            },
        )
        .await?;
        for p in waiting {
            // Its file couldn't be read, so it waits for its grams; else for
            // a spool.
            let grams = p
                .slots
                .iter()
                .any(|s| s.status == crate::models::PrintSlotStatus::Pending && s.grams.is_none());
            let event = if grams {
                Event::PrintNeedsGrams
            } else {
                Event::PrintPending
            };
            now.put(
                format!("print:{}", p.id),
                event,
                item("print", p.id, p.name, None),
            );
        }
        for p in notifications::recent_prints(&self.pool, owner, since).await? {
            let detail = match (&p.printer_name, p.grams.filter(|g| *g > Decimal::ZERO)) {
                (Some(n), Some(g)) => Some(format!("on {n}, {} g", g.round_dp(0))),
                (Some(n), None) => Some(format!("on {n}")),
                (None, Some(g)) => Some(format!("{} g", g.round_dp(0))),
                (None, None) => None,
            };
            let (key, event) = match p.outcome {
                PrintOutcome::Success => (format!("done:{}", p.id), Event::PrintFinished),
                PrintOutcome::Failed => (format!("fail:{}", p.id), Event::PrintFailed),
            };
            now.put(key, event, item("print", p.id, p.name, detail));
        }
        self.printers(owner, told, &mut now).await?;
        if notifications::is_admin(&self.pool, owner).await? {
            let b = notifications::backup_state(&self.pool).await?;
            // Since the first failure after one that worked: failing
            // every minute is one thing to tell, until one works again.
            if let Some(t) = b.last_backup_error_at {
                now.put(
                    format!("backup_failed:{}", t.timestamp()),
                    Event::BackupFailed,
                    Item {
                        kind: "backup",
                        id: None,
                        name: "Automatic backup".into(),
                        detail: b.last_backup_error.clone(),
                    },
                );
            }
            // A backup that was written but then failed its check or
            // wasn't copied to the remote storage is told as failed above,
            // not as made.
            let made = b
                .last_backup_at
                .filter(|_| b.last_backup_error_at.is_none());
            if let Some(t) = made.filter(|t| *t >= since) {
                now.put(
                    format!("backup_ok:{}", t.timestamp()),
                    Event::BackupOk,
                    Item {
                        kind: "backup",
                        id: None,
                        name: "Backup".into(),
                        detail: Some(t.format("%Y-%m-%d %H:%M UTC").to_string()),
                    },
                );
            }
            if let Some(n) = crate::update::status().newer {
                now.put(
                    format!("update:{}", n.commit),
                    Event::UpdateAvailable,
                    Item {
                        kind: "update",
                        id: None,
                        name: format!("Build {}", n.commit),
                        detail: Some(if n.changes == 1 {
                            "1 change".to_string()
                        } else {
                            format!("{} changes", n.changes)
                        }),
                    },
                );
            }
        }
        Ok(now)
    }

    /// Spools whose newest humidity reading of the last day is over the
    /// account's limit.
    async fn humidity(
        &self,
        owner: Uuid,
        mine: &[SpoolView],
        told: &HashSet<String>,
        now: &mut Now,
    ) -> AppResult<()> {
        let Some(limit) = notifications::humidity_alert(&self.pool, owner).await? else {
            return Ok(());
        };
        let latest =
            notifications::latest_humidity(&self.pool, owner, crate::db::now() - RECENT).await?;
        for s in mine {
            if matches!(s.status, SpoolStatus::Empty | SpoolStatus::Archived) {
                continue;
            }
            let Some(pct) = latest.get(&s.id) else {
                continue;
            };
            let key = format!("humid:{}", s.id);
            if *pct > limit || (told.contains(&key) && *pct > limit - HUMIDITY_SLACK) {
                let pct = pct.normalize();
                let detail = match &s.location_name {
                    Some(place) => format!("{pct}% in {place}"),
                    None => format!("{pct}%"),
                };
                now.put(
                    key,
                    Event::HumidityHigh,
                    item("spool", s.id, spool_name(s), Some(detail)),
                );
            }
        }
        // A reading for a location goes for the spools kept there, and in
        // the locations inside it that have no newer reading of their own:
        // one thing to tell for the place, not one for each spool.
        let places =
            humidity::latest_by_location(&self.pool, owner, crate::db::now() - RECENT).await?;
        if places.is_empty() {
            return Ok(());
        }
        let parents = humidity::parents(&self.pool, owner).await?;
        let mut held: HashMap<Uuid, u32> = HashMap::new();
        for s in mine {
            if matches!(s.status, SpoolStatus::Empty | SpoolStatus::Archived) {
                continue;
            }
            let measured = s.location_id.and_then(|at| {
                humidity::chain(&parents, at)
                    .into_iter()
                    .find(|place| places.contains_key(place))
            });
            if let Some(place) = measured {
                *held.entry(place).or_default() += s.spools_left.max(1);
            }
        }
        for (place, (name, pct)) in places {
            // An empty box may be as humid as it likes.
            let Some(n) = held.get(&place) else {
                continue;
            };
            let key = format!("humid:loc:{place}");
            if pct > limit || (told.contains(&key) && pct > limit - HUMIDITY_SLACK) {
                let detail = format!(
                    "{}%, with {n} spool{}",
                    pct.normalize(),
                    if *n == 1 { "" } else { "s" }
                );
                now.put(
                    key,
                    Event::HumidityHigh,
                    item("location", place, name, Some(detail)),
                );
            }
        }
        Ok(())
    }

    /// Spools that have been drying for as long as their filament takes.
    /// When each went to dry is kept as a mark, made the first time it's
    /// seen drying.
    async fn drying(&self, owner: Uuid, mine: &[SpoolView], now: &mut Now) -> AppResult<()> {
        let at = crate::db::now();
        let minutes = notifications::drying_minutes(&self.pool, owner).await?;
        let marks: HashMap<String, DateTime<Utc>> =
            notifications::marks(&self.pool, owner, DRYING_MARK)
                .await?
                .into_iter()
                .collect();
        let mut kept: HashSet<String> = HashSet::new();
        // A spool in a drying session is done when the session says: that
        // ends it and is told from there (`drying::timed_out`).
        let in_session = drying::running_spools(&self.pool, owner).await?;
        for s in mine
            .iter()
            .filter(|s| s.status == SpoolStatus::Drying && !in_session.contains(&s.id))
        {
            let Some(min) = minutes.get(&s.id) else {
                continue;
            };
            let mark = format!("{DRYING_MARK}{}", s.id);
            let began = match marks.get(&mark) {
                Some(t) => *t,
                None => {
                    // Setting it to dry was the spool's last change, or
                    // nearly: late at worst, never early.
                    let t = s.updated_at.min(at);
                    notifications::mark(&self.pool, owner, &mark, t).await?;
                    t
                }
            };
            kept.insert(mark);
            let done = began + chrono::Duration::minutes(*min);
            if done <= at {
                let took = if min % 60 == 0 {
                    format!("{} h", min / 60)
                } else if *min > 60 {
                    format!("{} h {} min", min / 60, min % 60)
                } else {
                    format!("{min} min")
                };
                now.put(
                    format!("dried:{}", s.id),
                    Event::DryingFinished,
                    item("spool", s.id, spool_name(s), Some(format!("{took} are up"))),
                );
            } else {
                now.look_at(done);
            }
        }
        let stale: Vec<String> = marks.into_keys().filter(|k| !kept.contains(k)).collect();
        notifications::forget(&self.pool, owner, &stale).await?;
        Ok(())
    }

    /// Printers out of reach for `OFFLINE_GRACE`, back after that was told,
    /// or reporting an error.
    async fn printers(&self, owner: Uuid, told: &HashSet<String>, now: &mut Now) -> AppResult<()> {
        let Some(printers) = self.printers.get() else {
            return Ok(());
        };
        let rows = connections::list(&self.pool, owner).await?;
        if rows.is_empty() {
            return Ok(());
        }
        let names = notifications::printer_names(&self.pool, owner).await?;
        for r in rows.into_iter().filter(|r| r.enabled) {
            let live = printers.live(r.printer_id).await;
            let name = names
                .get(&r.printer_id)
                .cloned()
                .unwrap_or_else(|| "Printer".into());
            let key = format!("offline:{}", r.printer_id);
            match self.away_for(r.printer_id, live.state) {
                // Once told it stays told until the printer is back, also
                // across a restart, when the count starts again.
                Some(away) if away >= self.grace() || told.contains(&key) => now.put(
                    key,
                    Event::PrinterOffline,
                    item("printer", r.printer_id, name.as_str(), live.message.clone()),
                ),
                Some(away) => now.look_at(
                    crate::db::now()
                        + chrono::Duration::from_std(self.grace().saturating_sub(away))
                            .unwrap_or_default()
                        + chrono::Duration::seconds(1),
                ),
                None if live.state == LinkState::Online && told.contains(&key) => now
                    .back
                    .push((key, item("printer", r.printer_id, name.as_str(), None))),
                None => {}
            }
            if live.state == LinkState::Online
                && let Some(state) = error_state(&live)
            {
                let what = if state == "ATTENTION" {
                    "It needs you at the printer"
                } else {
                    "It reports an error"
                };
                let detail = match live.job.as_deref().filter(|j| !j.is_empty()) {
                    Some(job) => format!("{what}, on {job}"),
                    None => what.to_string(),
                };
                now.put(
                    format!("perr:{}:{state}", r.printer_id),
                    Event::PrinterError,
                    item("printer", r.printer_id, name.as_str(), Some(detail)),
                );
            }
            // What the printer itself says is wrong (a Bambu Lab printer's
            // HMS messages and print errors), each told once, by its code.
            if live.state == LinkState::Online {
                for fault in &live.faults {
                    let detail = match live.job.as_deref().filter(|j| !j.is_empty()) {
                        Some(job) => format!("{} (on {job})", fault.text),
                        None => fault.text.clone(),
                    };
                    now.put(
                        format!("perr:{}:{}", r.printer_id, fault.code),
                        Event::PrinterError,
                        item("printer", r.printer_id, name.as_str(), Some(detail)),
                    );
                }
            }
        }
        Ok(())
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
            .filter(|k| !k.starts_with(DRYING_MARK))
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
                held.extend(wanted.iter().map(|c| c.id));
            }
        }
        for c in channels.iter().filter(|c| tried.contains(&c.id)) {
            self.went(c, !failed.contains(&c.id));
        }
        self.wake(owner, &held);
        Ok(())
    }

    /// Sends a test message; the error is the reason, in plain words.
    pub async fn test(&self, c: &Channel) -> Result<(), String> {
        let msg = Message {
            event: Event::Test,
            title: "Rollcall test".into(),
            items: Vec::new(),
            path: "/settings#notifications".into(),
        };
        let result = self.send(c, &msg).await;
        crate::metrics::notification(&c.kind, result.is_ok());
        if result.is_ok() {
            // It works again: what was held back for it goes on the next check.
            self.went(c, true);
        }
        notifications::sent(&self.pool, c.id, result.as_ref().err().map(String::as_str))
            .await
            .map_err(|e| e.to_string())?;
        result
    }

    fn link(&self, path: &str) -> Option<String> {
        self.public_url.as_ref().map(|u| format!("{u}{path}"))
    }

    async fn send(&self, c: &Channel, msg: &Message) -> Result<(), String> {
        let body = msg.body();
        let link = self.link(&msg.path);
        let reach = crate::repo::accounts::reach(&self.pool, c.owner_id)
            .await
            .map_err(|e| e.to_string())?;
        if let Some(url) = c.url.as_deref().filter(|u| !u.trim().is_empty())
            && reach.refuses_target(url).await
        {
            return Err(reach.why().into());
        }
        let http = match reach {
            crate::net::Reach::Anywhere => &self.http,
            crate::net::Reach::Network => &self.network_http,
            crate::net::Reach::Public => &self.public_http,
        };
        let req = match c.kind.as_str() {
            "ntfy" => {
                let mut r = http
                    .post(c.url.as_deref().unwrap_or_default())
                    .header("Title", msg.title.as_str())
                    .header("Tags", msg.event.tag())
                    .body(body);
                if let Some(l) = &link {
                    r = r.header("Click", l.as_str());
                }
                r
            }
            "webhook" => {
                let payload = webhook_payload(msg, &body, link.as_deref());
                let bytes = payload.to_string().into_bytes();
                let mut r = http
                    .post(c.url.as_deref().unwrap_or_default())
                    .header(reqwest::header::CONTENT_TYPE, "application/json")
                    .header("X-Rollcall-Event", msg.event.key());
                // Signed with the secret, which then isn't sent.
                if signs(c)
                    && let Some(secret) = c.token.as_deref().filter(|t| !t.is_empty())
                {
                    r = r.header("X-Rollcall-Signature", signature(secret, &bytes));
                }
                r.body(bytes)
            }
            "home_assistant" => {
                let base = c.url.as_deref().unwrap_or_default().trim_end_matches('/');
                let service = c.target.as_deref().unwrap_or("notify");
                let mut data = json!({ "title": msg.title, "message": body });
                if let Some(l) = &link {
                    // The Home Assistant app opens it when you tap the notification.
                    data["data"] = json!({ "url": l, "clickAction": l });
                }
                http.post(format!("{base}/api/services/notify/{service}"))
                    .json(&data)
            }
            "slack" => {
                // Slack's format; Mattermost and Rocket.Chat take it too.
                let mut text = format!("*{}*\n{body}", msg.title);
                if let Some(l) = &link {
                    text.push_str(&format!("\n<{l}|Open in Rollcall>"));
                }
                http.post(c.url.as_deref().unwrap_or_default())
                    .json(&json!({ "text": text }))
            }
            "discord" => {
                let mut embed = json!({
                    "title": msg.title,
                    "description": body,
                    "color": 0xc2410c,
                });
                if let Some(l) = &link {
                    embed["url"] = json!(l);
                }
                http.post(c.url.as_deref().unwrap_or_default())
                    .json(&json!({ "username": "Rollcall", "embeds": [embed] }))
            }
            "telegram" => {
                let mut text = format!("{}\n{body}", msg.title);
                if let Some(l) = &link {
                    text.push_str(&format!("\n{l}"));
                }
                http.post(format!(
                    "https://api.telegram.org/bot{}/sendMessage",
                    c.token.as_deref().unwrap_or_default()
                ))
                .json(
                    &json!({ "chat_id": c.target, "text": text, "disable_web_page_preview": true }),
                )
            }
            "pushover" => {
                let mut form = vec![
                    ("token", c.token.clone().unwrap_or_default()),
                    ("user", c.target.clone().unwrap_or_default()),
                    ("title", msg.title.clone()),
                    ("message", body),
                ];
                if let Some(l) = &link {
                    form.push(("url", l.clone()));
                    form.push(("url_title", "Open in Rollcall".into()));
                }
                http.post("https://api.pushover.net/1/messages.json")
                    .form(&form)
            }
            "gotify" => {
                let base = c.url.as_deref().unwrap_or_default().trim_end_matches('/');
                let mut m = json!({ "title": msg.title, "message": body, "priority": 5 });
                if let Some(l) = &link {
                    m["extras"] = json!({ "client::notification": { "click": { "url": l } } });
                }
                http.post(format!("{base}/message"))
                    .header("X-Gotify-Key", c.token.as_deref().unwrap_or_default())
                    .json(&m)
            }
            "email" => {
                let server = notifications::server(&self.pool)
                    .await
                    .map_err(|e| e.to_string())?;
                let mut text = body;
                if let Some(l) = &link {
                    text.push_str(&format!("\n\n{l}"));
                }
                return send_email(
                    &server,
                    c.target.as_deref().unwrap_or_default(),
                    &msg.title,
                    text,
                )
                .await;
            }
            other => return Err(format!("unknown kind {other}")),
        };
        // The others carry their token in the address or the body.
        let bearer = matches!(c.kind.as_str(), "ntfy" | "webhook" | "home_assistant") && !signs(c);
        let req = match c.token.as_deref().filter(|t| bearer && !t.is_empty()) {
            Some(t) => req.bearer_auth(t),
            None => req,
        };
        let res = req.send().await.map_err(|e| {
            if e.is_timeout() {
                "it didn't answer in time".to_string()
            } else if e.is_connect() {
                "couldn't connect to it".to_string()
            } else {
                // Without the address: Telegram's has the bot token in it.
                e.without_url().to_string()
            }
        })?;
        let status = res.status();
        if status.is_success() {
            Ok(())
        } else if matches!(status.as_u16(), 401 | 403) {
            Err(format!("it refused the token ({status})"))
        } else {
            let text: String = res
                .text()
                .await
                .unwrap_or_default()
                .chars()
                .take(200)
                .collect();
            Err(format!("it answered {status} {text}").trim().to_string())
        }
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

/// Whether a webhook signs its body with the secret instead of sending it.
fn signs(c: &Channel) -> bool {
    c.kind == "webhook" && c.target.as_deref() == Some("hmac")
}

/// What a webhook is sent.
pub fn webhook_payload(msg: &Message, body: &str, link: Option<&str>) -> serde_json::Value {
    json!({
        "event": msg.event.key(),
        "title": msg.title,
        "message": body,
        "items": msg.items,
        "url": link,
        "sent_at": crate::db::now(),
    })
}

/// `sha256=` and the HMAC-SHA256 of `body` with `secret`, in hex: what a
/// signed webhook carries as `X-Rollcall-Signature`.
pub fn signature(secret: &str, body: &[u8]) -> String {
    let key = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, secret.as_bytes());
    format!(
        "sha256={}",
        crate::secrets::hex(ring::hmac::sign(&key, body).as_ref())
    )
}

/// The printer's own state when it's one that needs someone: Klipper's
/// `error`, PrusaLink's `ERROR` and `ATTENTION`, and OctoPrint's `Error`,
/// `Error: <what the printer said>` (older versions) and `Offline after
/// error`, which is what it says once it has dropped a printer that
/// reported one. OctoPrint's are all the one error, told once.
fn error_state(live: &crate::models::Live) -> Option<&'static str> {
    let state = live.print_state.as_deref()?.trim().to_ascii_uppercase();
    if state == "ATTENTION" {
        Some("ATTENTION")
    } else if state.starts_with("ERROR") || state.starts_with("OFFLINE AFTER ERROR") {
        Some("ERROR")
    } else {
        None
    }
}

/// The message for an event and the things it's about.
pub fn message(event: Event, items: Vec<Item>) -> Message {
    let n = items.len();
    let one = n == 1;
    let (title, path) = match event {
        Event::LowStock => (
            if one {
                "A spool is running low".to_string()
            } else {
                format!("{n} spools are running low")
            },
            "/?low_stock=1",
        ),
        Event::Reorder => (
            if one {
                "Time to reorder a filament".to_string()
            } else {
                format!("Time to reorder {n} filaments")
            },
            "/",
        ),
        Event::PrintPending => (
            if one {
                "A print needs a spool picked".to_string()
            } else {
                format!("{n} prints need a spool picked")
            },
            "/prints?pending",
        ),
        Event::PrintNeedsGrams => (
            if one {
                "A print needs its grams entered".to_string()
            } else {
                format!("{n} prints need their grams entered")
            },
            "/prints?pending",
        ),
        Event::DryingDue => (
            if one {
                "A spool is due for drying".to_string()
            } else {
                format!("{n} spools are due for drying")
            },
            "/",
        ),
        Event::PrintFinished => (
            if one {
                "A print finished".to_string()
            } else {
                format!("{n} prints finished")
            },
            "/prints",
        ),
        Event::PrintFailed => (
            if one {
                "A print failed or was stopped".to_string()
            } else {
                format!("{n} prints failed or were stopped")
            },
            "/prints",
        ),
        Event::PrinterOffline => (
            if one {
                "A printer is offline".to_string()
            } else {
                format!("{n} printers are offline")
            },
            "/equipment",
        ),
        Event::PrinterOnline => (
            if one {
                "A printer is back online".to_string()
            } else {
                format!("{n} printers are back online")
            },
            "/equipment",
        ),
        Event::PrinterError => (
            if one {
                "A printer needs attention".to_string()
            } else {
                format!("{n} printers need attention")
            },
            "/equipment",
        ),
        Event::HumidityHigh => (
            match (one, items.iter().any(|i| i.kind == "location")) {
                (true, false) => "Humidity is high for a spool".to_string(),
                (false, false) => format!("Humidity is high for {n} spools"),
                (true, true) => "Humidity is high in a location".to_string(),
                (false, true) => format!("Humidity is high in {n} places"),
            },
            "/",
        ),
        Event::SpoolEmptied => (
            if one {
                "A spool is used up".to_string()
            } else {
                format!("{n} spools are used up")
            },
            "/",
        ),
        Event::DryingFinished => (
            if one {
                "A spool has finished drying".to_string()
            } else {
                format!("{n} spools have finished drying")
            },
            "/",
        ),
        Event::MaintenanceDue => (
            if one {
                "An item is due for replacement".to_string()
            } else {
                format!("{n} items are due for replacement")
            },
            "/equipment",
        ),
        Event::BackupFailed => (
            "The automatic backup failed".to_string(),
            "/settings#backups",
        ),
        Event::BackupOk => ("A backup was made".to_string(), "/settings#backups"),
        Event::UpdateAvailable => ("A newer Rollcall is out".to_string(), "/settings"),
        Event::Test => ("Rollcall test".to_string(), "/"),
    };
    // One spool: open it.
    let path = match (event, items.as_slice()) {
        (
            Event::LowStock
            | Event::DryingDue
            | Event::HumidityHigh
            | Event::SpoolEmptied
            | Event::DryingFinished,
            [
                Item {
                    kind: "spool",
                    id: Some(id),
                    ..
                },
            ],
        ) => format!("/spools/{id}"),
        // One location: the spools kept there.
        (
            Event::HumidityHigh,
            [
                Item {
                    kind: "location",
                    id: Some(id),
                    ..
                },
            ],
        ) => format!("/?location_id={id}"),
        _ => path.to_string(),
    };
    Message {
        event,
        title,
        items,
        path,
    }
}

async fn send_email(
    server: &ServerRow,
    to: &str,
    subject: &str,
    text: String,
) -> Result<(), String> {
    use lettre::{
        AsyncSmtpTransport, AsyncTransport, Message as Mail, Tokio1Executor,
        transport::smtp::authentication::Credentials,
    };
    let Some(host) = server.smtp_host.as_deref() else {
        return Err(
            "no mail server yet: an admin sets one under Settings › Email and Home Assistant"
                .into(),
        );
    };
    let from = server
        .smtp_from
        .as_deref()
        .unwrap_or_default()
        .parse()
        .map_err(|_| "the sender address in Settings isn't valid".to_string())?;
    let to = to
        .parse()
        .map_err(|_| "that email address isn't valid".to_string())?;
    let mail = Mail::builder()
        .from(from)
        .to(to)
        .subject(subject)
        .body(text)
        .map_err(|e| e.to_string())?;
    let mut builder = match server.smtp_security.as_str() {
        "tls" => AsyncSmtpTransport::<Tokio1Executor>::relay(host),
        "none" => Ok(AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(
            host,
        )),
        _ => AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(host),
    }
    .map_err(|e| e.to_string())?
    .timeout(Some(Duration::from_secs(30)));
    if let Some(port) = server.smtp_port {
        builder = builder.port(port as u16);
    }
    if let Some(user) = server.smtp_username.as_deref().filter(|u| !u.is_empty()) {
        builder = builder.credentials(Credentials::new(
            user.to_string(),
            server.smtp_password.clone().unwrap_or_default(),
        ));
    }
    builder
        .build()
        .send(mail)
        .await
        .map(|_| ())
        .map_err(|e| format!("the mail server said: {e}"))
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

    /// Each kind of printer's way of saying it needs someone.
    #[test]
    fn printers_say_they_need_someone() {
        let state = |s: &str| {
            error_state(&crate::models::Live {
                print_state: Some(s.to_string()),
                ..Default::default()
            })
        };
        // Klipper, PrusaLink.
        assert_eq!(state("error"), Some("ERROR"));
        assert_eq!(state("ERROR"), Some("ERROR"));
        assert_eq!(state("ATTENTION"), Some("ATTENTION"));
        // OctoPrint: now, in older versions, and after it dropped the printer.
        assert_eq!(state("Error"), Some("ERROR"));
        assert_eq!(state("Error: Too many consecutive timeouts"), Some("ERROR"));
        assert_eq!(state("Offline after error"), Some("ERROR"));
        for fine in ["Operational", "Printing", "Offline", "Paused", "FINISH", ""] {
            assert_eq!(state(fine), None, "{fine}");
        }
        assert_eq!(error_state(&crate::models::Live::default()), None);
    }
}
