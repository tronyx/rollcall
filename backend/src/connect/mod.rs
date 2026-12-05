//! Printer connections: Rollcall follows a printer over its own local API
//! and logs each print by itself, with no slicer script. Each connection
//! runs as a background task that reconnects when the printer goes away.
//!
//! - Bambu Lab: MQTT for the printer's state, FTPS for the print's 3MF.
//! - Klipper: Moonraker's HTTP API, polled for the state and print history.
//! - Prusa: PrusaLink's HTTP API, polled for the state and the job.

pub mod bambu;
pub mod ftps;
pub mod http;
pub mod moonraker;
pub mod mqtt;
pub mod prusalink;
pub mod threemf;
pub mod tls;

pub use crate::models::{LinkState, Live, Tray};
use crate::{
    db::Db,
    events::{self, Change, Events},
    gcode::SlicedPrint,
    models::ConnectionKind,
    net::Reach,
    repo::{connections, connections::Stored, prints},
};
use rust_decimal::Decimal;
use std::{
    collections::{BTreeMap, HashMap},
    io,
    sync::Arc,
    time::Duration,
};
use tokio::{
    sync::{Mutex, RwLock},
    task::JoinHandle,
};
use uuid::Uuid;

struct Running {
    task: JoinHandle<()>,
    live: Arc<RwLock<Live>>,
}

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
            Some(ConnectionKind::Bambu) => self.events.spawn(run_bambu(
                self.pool.clone(),
                self.events.clone(),
                row.clone(),
                live.clone(),
                reach,
            )),
            Some(ConnectionKind::Moonraker) => self.events.spawn(run_moonraker(
                self.pool.clone(),
                self.events.clone(),
                row.clone(),
                live.clone(),
                reach,
            )),
            Some(ConnectionKind::PrusaLink) => self.events.spawn(run_prusalink(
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

/// A plain reason a connection failed.
fn reason(host: &str, e: &io::Error) -> String {
    match e.kind() {
        io::ErrorKind::PermissionDenied => {
            "The printer refused the access code. Check it on the printer's screen.".into()
        }
        io::ErrorKind::ConnectionRefused => {
            format!("{host} refused the connection. Check that LAN mode (or Developer Mode) is on.")
        }
        io::ErrorKind::TimedOut
        | io::ErrorKind::HostUnreachable
        | io::ErrorKind::NetworkUnreachable => {
            format!(
                "Can't reach the printer at {host}. Check that it's on and the address is right."
            )
        }
        _ => format!("Lost the connection to the printer: {e}"),
    }
}

/// Tells the owner's open pages that prints and spools changed.
async fn announce(pool: &Db, events: &Events, owner: Uuid) {
    let users = events::audience(pool, owner)
        .await
        .unwrap_or_else(|_| vec![owner]);
    for topic in ["prints", "spools"] {
        events.send(Change {
            topic: topic.into(),
            client: None,
            users: users.clone(),
        });
    }
}

/// How often a printer's RFID tags are matched again when none changed.
const TAG_CHECK: Duration = Duration::from_secs(30);

/// Tells the owner's open pages that a slot's spool changed.
async fn announce_slots(pool: &Db, events: &Events, owner: Uuid) {
    let users = events::audience(pool, owner)
        .await
        .unwrap_or_else(|_| vec![owner]);
    for topic in ["printers", "spools"] {
        events.send(Change {
            topic: topic.into(),
            client: None,
            users: users.clone(),
        });
    }
}

/// How often logging a print that ended is tried before it's given up on.
const LOG_TRIES: u32 = 3;
/// How long a Bambu Lab printer's print waits between those tries; the
/// polled printers wait one poll.
const LOG_WAIT: Duration = Duration::from_secs(5);

/// Runs a step of logging a print that can fail for a moment (the database
/// busy, a download cut off), up to `LOG_TRIES` times. Every step is safe to
/// run again: a print is logged once for its printer and job, whatever
/// number of times it's asked for.
async fn retried<T, F>(
    printer_id: Uuid,
    wait: Duration,
    mut step: impl FnMut() -> F,
) -> Result<T, String>
where
    F: Future<Output = Result<T, String>>,
{
    let mut tries = 1;
    loop {
        match step().await {
            Ok(v) => return Ok(v),
            Err(e) if tries >= LOG_TRIES => return Err(e),
            Err(e) => {
                tracing::info!("printer {printer_id}: {e}; trying again");
                tries += 1;
                tokio::time::sleep(wait).await;
            }
        }
    }
}

/// Remembers that a printer's job is dealt with, after it was logged or
/// couldn't be: it's not looked at again. When this fails after the print
/// was logged, the job comes round again and `prints` finds it's there.
async fn job_done(pool: &Db, printer_id: Uuid, key: &str) {
    if let Err(e) = connections::set_job(pool, printer_id, key, true).await {
        tracing::warn!("printer {printer_id}: {e}");
    }
}

/// The share of a print's filament used when it stopped at `percent`.
pub fn part_of(print: &SlicedPrint, percent: u8) -> SlicedPrint {
    let mut out = print.clone();
    if percent >= 100 {
        return out;
    }
    let share = Decimal::from(percent) / Decimal::from(100);
    for s in &mut out.slots {
        s.grams = (s.grams * share).round_dp(2);
    }
    out.slots.retain(|s| s.grams > Decimal::ZERO);
    out
}

/// A print whose file the printer doesn't share: it's logged with the trays
/// it fed from and the spools in them, and waits for its grams on the Prints
/// page. Nothing is logged when the slicer script already logged it.
async fn needing_grams(
    pool: &Db,
    tracker: &bambu::Tracker,
    printer_id: Uuid,
    owner: Uuid,
    key: &str,
    name: &str,
    finished: bool,
) -> Result<bool, String> {
    let slots = connections::slots(pool, printer_id)
        .await
        .map_err(|e| e.to_string())?;
    let trays: Vec<prints::UsedTray> = tracker
        .trays_used
        .iter()
        .map(|t| {
            let tray = tracker.trays.iter().find(|x| x.slot == *t);
            prints::UsedTray {
                spool_id: slots.iter().find(|p| p.slot == *t).map(|p| p.spool_id),
                filament_type: tray.and_then(|x| x.filament_type.clone()),
                color_hex: tray.and_then(|x| x.color_hex.clone()),
            }
        })
        .collect();
    let title = if name.is_empty() {
        "Untitled print"
    } else {
        name
    };
    match prints::create_needing_grams(pool, owner, printer_id, key, title, &trays, finished)
        .await
        .map_err(|e| e.to_string())?
    {
        // Not a problem with the connection: the print waits on the Prints
        // page, which says why, so the card doesn't keep a message for it.
        Some(_) => {
            tracing::info!(
                "printer {printer_id}: {title:?} logged without its file; it waits for its grams"
            );
            Ok(true)
        }
        None => {
            tracing::info!("printer {printer_id}: {title:?} was already logged from the slicer");
            Ok(false)
        }
    }
}

/// `reach`: how far the owner may connect. Short of an admin's, every
/// connection checks where it goes.
async fn run_bambu(pool: Db, events: Events, row: Stored, live: Arc<RwLock<Live>>, reach: Reach) {
    let target = bambu::Target {
        host: row.host.clone(),
        serial: row.serial.clone().unwrap_or_default(),
        access_code: row.secret.clone().unwrap_or_default(),
        mqtt_port: bambu::MQTT_PORT,
        ftps_port: bambu::FTPS_PORT,
        public_only: reach == Reach::Public,
    };
    follow_bambu(pool, events, row.printer_id, row.owner_id, target, live).await
}

/// Follows a Bambu Lab printer until the task is stopped. Public for tests,
/// which point it at a simulated printer on other ports.
#[doc(hidden)]
pub async fn follow_bambu(
    pool: Db,
    events: Events,
    printer_id: Uuid,
    owner: Uuid,
    target: bambu::Target,
    live: Arc<RwLock<Live>>,
) {
    let config = tls::printer_config();
    let mut tracker = bambu::Tracker::default();
    // The 3MF of the print running now, read when it started.
    let fetched: Arc<Mutex<Option<(String, SlicedPrint)>>> = Arc::default();
    let mut wait = Duration::from_secs(5);
    // RFID tags in the slots, as last matched to spools, and when.
    let mut tags_seen: BTreeMap<i16, connections::TagSeen> = BTreeMap::new();
    let mut tags_checked = tokio::time::Instant::now();
    loop {
        live.write().await.state = LinkState::Connecting;
        let started = tokio::time::Instant::now();
        let result = async {
            let mut session = bambu::Session::open(config.clone(), &target).await?;
            {
                let mut l = live.write().await;
                l.state = LinkState::Online;
                l.message = None;
            }
            loop {
                let report = session.next().await?;
                let jobs = tracker.report(&report);
                {
                    let mut l = live.write().await;
                    tracker.live(&mut l);
                    l.last_seen_at = Some(chrono::Utc::now());
                }
                // Checked when a tag comes or goes, and every half minute
                // for a spool picked by hand.
                let tags: Vec<(i16, String)> = tracker
                    .trays
                    .iter()
                    .filter_map(|t| Some((t.slot, t.tag.clone()?)))
                    .collect();
                let moved = tags.len() != tags_seen.len()
                    || tags
                        .iter()
                        .any(|(slot, tag)| tags_seen.get(slot).is_none_or(|s| s.tag != *tag));
                if moved || (!tags.is_empty() && tags_checked.elapsed() > TAG_CHECK) {
                    tags_checked = tokio::time::Instant::now();
                    match connections::match_tags(&pool, owner, printer_id, &tags, &tags_seen).await
                    {
                        Ok((seen, changed)) => {
                            tags_seen = seen;
                            if changed {
                                announce_slots(&pool, &events, owner).await;
                            }
                        }
                        Err(e) => tracing::warn!("printer {printer_id}: matching tags: {e}"),
                    }
                }
                for job in jobs {
                    match job {
                        bambu::JobEvent::Started {
                            key,
                            name,
                            gcode_file,
                        } => {
                            if let Err(e) =
                                connections::set_job(&pool, printer_id, &key, false).await
                            {
                                tracing::warn!("printer {printer_id}: {e}");
                            }
                            let (config, target, fetched) =
                                (config.clone(), target.clone(), fetched.clone());
                            tokio::spawn(async move {
                                match bambu::fetch_print(
                                    config,
                                    &target,
                                    &name,
                                    gcode_file.as_deref(),
                                )
                                .await
                                {
                                    Ok(Some(p)) => *fetched.lock().await = Some((key, p)),
                                    Ok(None) => tracing::info!(
                                        "printer {printer_id}: no readable 3MF for {name:?} yet"
                                    ),
                                    Err(e) => tracing::info!(
                                        "printer {printer_id}: fetching {name:?}: {e}"
                                    ),
                                }
                            });
                        }
                        bambu::JobEvent::Ended {
                            key,
                            name,
                            gcode_file,
                            finished,
                            percent,
                        } => {
                            let msg = finish(
                                &pool,
                                &config,
                                &target,
                                &tracker,
                                &fetched,
                                printer_id,
                                owner,
                                (&key, &name, gcode_file.as_deref(), finished, percent),
                            )
                            .await;
                            match msg {
                                Ok(true) => {
                                    // A print went through, so an earlier
                                    // print's problem is old news.
                                    live.write().await.message = None;
                                    announce(&pool, &events, owner).await;
                                }
                                Ok(false) => {}
                                Err(m) => {
                                    tracing::warn!("printer {printer_id}: {m}");
                                    live.write().await.message = Some(m);
                                    // A print may have been logged waiting for its grams.
                                    announce(&pool, &events, owner).await;
                                }
                            }
                        }
                    }
                }
            }
            #[allow(unreachable_code)]
            Ok::<(), io::Error>(())
        }
        .await;
        let e = match result {
            Ok(()) => io::Error::other("the connection ended"),
            Err(e) => e,
        };
        tracing::info!("printer {printer_id} ({}): {e}", target.host);
        {
            let mut l = live.write().await;
            l.state = LinkState::Offline;
            l.message = Some(reason(&target.host, &e));
        }
        if started.elapsed() > Duration::from_secs(60) {
            wait = Duration::from_secs(5);
        }
        tokio::time::sleep(wait).await;
        wait = (wait * 2).min(Duration::from_secs(120));
    }
}

/// Logs a print that ended. Ok(true) when a print was recorded, Ok(false)
/// when there was nothing to do, Err with a message for the person. The job
/// is marked as logged after that, not before, so a failure on the way
/// doesn't lose the print; it's tried a few times, then marked all the same
/// so it can't come round forever.
#[allow(clippy::too_many_arguments)]
async fn finish(
    pool: &Db,
    config: &Arc<rustls::ClientConfig>,
    target: &bambu::Target,
    tracker: &bambu::Tracker,
    fetched: &Mutex<Option<(String, SlicedPrint)>>,
    printer_id: Uuid,
    owner: Uuid,
    (key, name, gcode_file, finished, percent): (&str, &str, Option<&str>, bool, u8),
) -> Result<bool, String> {
    let (job, logged) = retried(printer_id, LOG_WAIT, || async {
        connections::job(pool, printer_id)
            .await
            .map_err(|e| e.to_string())
    })
    .await?;
    // Only a print Rollcall saw start, and only once.
    if job.as_deref() != Some(key) || logged {
        tracing::info!(
            "printer {printer_id}: {name:?} ended; not logged ({})",
            if logged {
                "already logged"
            } else {
                "Rollcall didn't see it start"
            }
        );
        return Ok(false);
    }
    let mut sliced = fetched
        .lock()
        .await
        .take()
        .filter(|(k, _)| k == key)
        .map(|(_, p)| p);
    if sliced.is_none() {
        for attempt in 0..3 {
            match bambu::fetch_print(config.clone(), target, name, gcode_file).await {
                Ok(p) => {
                    sliced = p;
                    break;
                }
                Err(e) if attempt == 2 => {
                    tracing::info!("printer {printer_id}: downloading {name:?}: {e}");
                }
                Err(_) => tokio::time::sleep(Duration::from_secs(5)).await,
            }
        }
    }
    let result = log_bambu_job(
        pool,
        tracker,
        printer_id,
        owner,
        sliced,
        (key, name, finished, percent),
    )
    .await;
    job_done(pool, printer_id, key).await;
    result
}

/// The part of `finish` that writes the print.
async fn log_bambu_job(
    pool: &Db,
    tracker: &bambu::Tracker,
    printer_id: Uuid,
    owner: Uuid,
    sliced: Option<SlicedPrint>,
    (key, name, finished, percent): (&str, &str, bool, u8),
) -> Result<bool, String> {
    let Some(sliced) = sliced else {
        return retried(printer_id, LOG_WAIT, || async {
            needing_grams(pool, tracker, printer_id, owner, key, name, finished).await
        })
        .await;
    };
    let used = part_of(&sliced, percent);
    if used.slots.is_empty() {
        if percent > 0 {
            return Err(format!(
                "\"{name}\" ended, but its file says no filament was used, so nothing was logged."
            ));
        }
        return Ok(false);
    }
    let title = if finished || name.is_empty() {
        if name.is_empty() {
            "Untitled print".to_string()
        } else {
            name.to_string()
        }
    } else {
        format!("{name} (stopped at {percent}%)")
    };
    retried(printer_id, LOG_WAIT, || async {
        let slots = connections::slots(pool, printer_id)
            .await
            .map_err(|e| e.to_string())?;
        let spools: HashMap<i16, Uuid> = used
            .slots
            .iter()
            .filter_map(|s| {
                let tray = tracker.tray_for(&sliced, s.slot)?;
                let spool = slots.iter().find(|p| p.slot == tray)?.spool_id;
                Some((s.slot, spool))
            })
            .collect();
        prints::create_from_printer(
            pool, owner, printer_id, key, &title, &used, &spools, finished,
        )
        .await
        .map_err(|e| e.to_string())?;
        Ok(true)
    })
    .await
}

/// `reach`: how far the owner may connect. Short of an admin's, every
/// connection checks where it goes.
async fn run_moonraker(
    pool: Db,
    events: Events,
    row: Stored,
    live: Arc<RwLock<Live>>,
    reach: Reach,
) {
    let target = moonraker::Target {
        base: moonraker::base_url(&row.host),
        api_key: row.secret.clone().filter(|k| !k.is_empty()),
        every: Duration::from_secs(5),
        public_only: reach == Reach::Public,
    };
    let client = moonraker::Client::with_http(target.clone(), http::client_within(reach));
    follow_moonraker_with(
        pool,
        events,
        row.printer_id,
        row.owner_id,
        client,
        target,
        live,
    )
    .await
}

/// A plain reason Moonraker can't be followed.
fn moonraker_reason(host: &str, e: &moonraker::Error) -> String {
    match e {
        moonraker::Error::Denied => "Moonraker turned Rollcall away. Add its API key, or add \
                                     Rollcall's address to trusted_clients in moonraker.conf."
            .into(),
        moonraker::Error::Missing => "Moonraker's print history is off. Add a [history] \
                                      section to moonraker.conf and restart it."
            .into(),
        moonraker::Error::Unreachable(_) => format!(
            "Can't reach Moonraker at {host}. Check that the printer is on and the address \
             and port are right."
        ),
        moonraker::Error::Other(e) => format!("Lost the connection to Moonraker: {e}"),
    }
}

/// Follows a Klipper printer through Moonraker until the task is stopped.
/// Public for tests, which point it at a simulated Moonraker.
#[doc(hidden)]
pub async fn follow_moonraker(
    pool: Db,
    events: Events,
    printer_id: Uuid,
    owner: Uuid,
    target: moonraker::Target,
    live: Arc<RwLock<Live>>,
) {
    let client = moonraker::Client::new(target.clone());
    follow_moonraker_with(pool, events, printer_id, owner, client, target, live).await
}

async fn follow_moonraker_with(
    pool: Db,
    events: Events,
    printer_id: Uuid,
    owner: Uuid,
    client: moonraker::Client,
    target: moonraker::Target,
    live: Arc<RwLock<Live>>,
) {
    let mut wait = Duration::from_secs(5);
    loop {
        live.write().await.state = LinkState::Connecting;
        let started = tokio::time::Instant::now();
        let result = async {
            let tools = client.tools().await?;
            live.write().await.message = None;
            loop {
                let status = client.status().await?;
                let jobs = client.history(5).await?;
                {
                    let mut l = live.write().await;
                    l.state = LinkState::Online;
                    let meta = jobs.first().map(|j| &j.metadata);
                    moonraker::live(
                        &mut l,
                        &status,
                        moonraker::trays(tools, meta.unwrap_or(&serde_json::Value::Null)),
                    );
                    l.last_seen_at = Some(chrono::Utc::now());
                }
                match moonraker_history(&pool, &client, printer_id, owner, jobs).await? {
                    Ok(true) => {
                        live.write().await.message = None;
                        announce(&pool, &events, owner).await;
                    }
                    Ok(false) => {}
                    Err(m) => {
                        tracing::warn!("printer {printer_id}: {m}");
                        live.write().await.message = Some(m);
                    }
                }
                tokio::time::sleep(target.every).await;
            }
            #[allow(unreachable_code)]
            Ok::<(), moonraker::Error>(())
        }
        .await;
        let e = match result {
            Ok(()) => moonraker::Error::Other("the connection ended".into()),
            Err(e) => e,
        };
        tracing::info!("printer {printer_id} ({}): {e}", target.base);
        {
            let mut l = live.write().await;
            l.state = LinkState::Offline;
            l.message = Some(moonraker_reason(&target.base, &e));
        }
        if started.elapsed() > Duration::from_secs(60) {
            wait = Duration::from_secs(5);
        }
        tokio::time::sleep(wait).await;
        wait = (wait * 2).min(Duration::from_secs(120));
    }
}

/// Logs the jobs that ended since the last look. The outer error is
/// Moonraker's; the inner result is the same as `finish`.
async fn moonraker_history(
    pool: &Db,
    client: &moonraker::Client,
    printer_id: Uuid,
    owner: Uuid,
    mut jobs: Vec<moonraker::Job>,
) -> Result<Result<bool, String>, moonraker::Error> {
    let mut seen = match connections::job(pool, printer_id).await {
        Ok((seen, _)) => seen,
        Err(e) => return Ok(Err(e.to_string())),
    };
    if let Some(s) = seen.as_deref()
        && !moonraker::knows(&jobs, s)
    {
        jobs = client.history(100).await?;
        if !moonraker::knows(&jobs, s) {
            // The history was cleared, or this was another kind of
            // connection: start again from the newest job.
            seen = None;
        }
    }
    let (todo, mark) = moonraker::plan(&jobs, seen.as_deref());
    if let Some(mark) = mark
        && let Err(e) = connections::set_job(pool, printer_id, mark, true).await
    {
        return Ok(Err(e.to_string()));
    }
    let mut logged = false;
    for job in todo {
        // Remembered after it's logged, not before, so a failure on the way
        // doesn't lose the print. One that still fails after its tries is
        // remembered too: it mustn't hold up the prints after it.
        let result = log_moonraker_job(pool, client, printer_id, owner, job).await;
        if let Err(e) = connections::set_job(pool, printer_id, &job.job_id, true).await {
            // The next look comes back to this job, and finds it logged.
            return Ok(Err(e.to_string()));
        }
        match result {
            Ok(l) => logged |= l,
            Err(m) => return Ok(Err(m)),
        }
    }
    Ok(Ok(logged))
}

async fn log_moonraker_job(
    pool: &Db,
    client: &moonraker::Client,
    printer_id: Uuid,
    owner: Uuid,
    job: &moonraker::Job,
) -> Result<bool, String> {
    let name = job.name();
    let wait = client.every();
    let mut sliced = moonraker::sliced_from_metadata(&job.metadata);
    if sliced.is_none() && job.exists {
        sliced = retried(printer_id, wait, || async {
            client
                .download(&job.filename)
                .await
                .map_err(|e| format!("Couldn't download \"{name}\" to read its filament: {e}"))
        })
        .await?;
    }
    let Some(sliced) = sliced else {
        return Err(format!(
            "Couldn't find the filament used by \"{name}\". Slice it with OrcaSlicer, \
             PrusaSlicer or SuperSlicer so the G-code says how much it needs."
        ));
    };
    let Some(percent) = job.percent() else {
        return Err(format!(
            "\"{name}\" stopped early and Moonraker didn't say how far it got, so it wasn't logged."
        ));
    };
    retried(printer_id, wait, || async {
        log_on_tools(
            pool,
            printer_id,
            owner,
            &job.job_id,
            &name,
            &sliced,
            job.finished(),
            percent,
        )
        .await
    })
    .await
}

/// Logs a print from a printer whose slots are its tools: slicer filament
/// N comes off the spool on tool T(N-1).
#[allow(clippy::too_many_arguments)]
async fn log_on_tools(
    pool: &Db,
    printer_id: Uuid,
    owner: Uuid,
    key: &str,
    name: &str,
    sliced: &SlicedPrint,
    finished: bool,
    percent: u8,
) -> Result<bool, String> {
    let used = part_of(sliced, if finished { 100 } else { percent });
    if used.slots.is_empty() {
        return Ok(false);
    }
    let slots = connections::slots(pool, printer_id)
        .await
        .map_err(|e| e.to_string())?;
    let spools: HashMap<i16, Uuid> = used
        .slots
        .iter()
        .filter_map(|s| {
            let spool = slots.iter().find(|p| p.slot == s.slot - 1)?.spool_id;
            Some((s.slot, spool))
        })
        .collect();
    let name = if name.is_empty() {
        "Untitled print"
    } else {
        name
    };
    let title = if finished {
        name.to_string()
    } else {
        format!("{name} (stopped at {percent}%)")
    };
    prints::create_from_printer(
        pool, owner, printer_id, key, &title, &used, &spools, finished,
    )
    .await
    .map_err(|e| e.to_string())?;
    Ok(true)
}

/// `reach`: how far the owner may connect. Short of an admin's, every
/// connection checks where it goes.
async fn run_prusalink(
    pool: Db,
    events: Events,
    row: Stored,
    live: Arc<RwLock<Live>>,
    reach: Reach,
) {
    let target = prusalink::Target {
        base: http::base_url(&row.host, None),
        username: row.username.clone().filter(|u| !u.is_empty()),
        secret: row.secret.clone().filter(|k| !k.is_empty()),
        every: Duration::from_secs(5),
        public_only: reach == Reach::Public,
    };
    let client = prusalink::Client::with_http(target.clone(), http::client_within(reach));
    follow_prusalink_with(
        pool,
        events,
        row.printer_id,
        row.owner_id,
        client,
        target,
        live,
    )
    .await
}

/// A plain reason PrusaLink can't be followed.
fn prusalink_reason(host: &str, e: &http::Error) -> String {
    match e {
        http::Error::Denied => "PrusaLink refused the password. Check the user name (usually \
                                maker) and password on the printer, under Settings › Network \
                                › PrusaLink."
            .into(),
        http::Error::Missing => "This printer's PrusaLink is too old for Rollcall. Update the \
                                 printer's firmware or PrusaLink."
            .into(),
        http::Error::Unreachable(_) => format!(
            "Can't reach the printer at {host}. Check that it's on, that PrusaLink is turned \
             on, and that the address is right."
        ),
        http::Error::Other(e) => format!("Lost the connection to PrusaLink: {e}"),
    }
}

/// Follows a Prusa printer through PrusaLink until the task is stopped.
/// Public for tests, which point it at a simulated printer.
#[doc(hidden)]
pub async fn follow_prusalink(
    pool: Db,
    events: Events,
    printer_id: Uuid,
    owner: Uuid,
    target: prusalink::Target,
    live: Arc<RwLock<Live>>,
) {
    let client = prusalink::Client::new(target.clone());
    follow_prusalink_with(pool, events, printer_id, owner, client, target, live).await
}

async fn follow_prusalink_with(
    pool: Db,
    events: Events,
    printer_id: Uuid,
    owner: Uuid,
    client: prusalink::Client,
    target: prusalink::Target,
    live: Arc<RwLock<Live>>,
) {
    let client = Arc::new(client);
    // The print file's grams, read when the job started.
    let fetched: Arc<Mutex<Option<(String, SlicedPrint)>>> = Arc::default();
    let mut wait = Duration::from_secs(5);
    loop {
        live.write().await.state = LinkState::Connecting;
        let started = tokio::time::Instant::now();
        let result = async {
            let tools = client.tools().await?;
            live.write().await.message = None;
            // A job Rollcall saw start, still to log; it may have ended
            // while Rollcall was away.
            let mut current = match connections::job(&pool, printer_id).await {
                Ok((Some(key), false)) => client.job().await?.filter(|j| j.key() == key),
                _ => None,
            };
            let mut shown: Option<SlicedPrint> = None;
            loop {
                let status = client.status().await?;
                let mut ended = None;
                if status.busy() {
                    if current.as_ref().map(|j| j.id) != status.job_id {
                        // A new job, so the last one ended unseen.
                        ended = current.take().map(|j| (j, None));
                        if let Some(job) = client.job().await? {
                            start_prusalink_job(&pool, &client, &fetched, printer_id, &job).await;
                            current = Some(job);
                        }
                    }
                    if let (Some(j), Some(p)) = (current.as_mut(), status.progress) {
                        j.progress = p;
                    }
                } else if let Some(prev) = current.take() {
                    let last = client.job().await?.filter(|j| j.id == prev.id);
                    ended = Some((prev, last));
                }
                if let Some(j) = &current {
                    shown = prusalink::sliced_from_meta(&j.meta).or(shown);
                }
                {
                    let mut l = live.write().await;
                    l.state = LinkState::Online;
                    prusalink::live(
                        &mut l,
                        &status,
                        current.as_ref(),
                        http::tool_trays(tools, shown.as_ref()),
                    );
                    l.last_seen_at = Some(chrono::Utc::now());
                }
                if let Some((prev, last)) = ended {
                    match end_prusalink_job(&pool, &client, &fetched, printer_id, owner, prev, last)
                        .await
                    {
                        Ok(true) => {
                            live.write().await.message = None;
                            announce(&pool, &events, owner).await;
                        }
                        Ok(false) => {}
                        Err(m) => {
                            tracing::warn!("printer {printer_id}: {m}");
                            live.write().await.message = Some(m);
                        }
                    }
                }
                tokio::time::sleep(target.every).await;
            }
            #[allow(unreachable_code)]
            Ok::<(), http::Error>(())
        }
        .await;
        let e = match result {
            Ok(()) => http::Error::Other("the connection ended".into()),
            Err(e) => e,
        };
        tracing::info!("printer {printer_id} ({}): {e}", target.base);
        {
            let mut l = live.write().await;
            l.state = LinkState::Offline;
            l.message = Some(prusalink_reason(&target.base, &e));
        }
        if started.elapsed() > Duration::from_secs(60) {
            wait = Duration::from_secs(5);
        }
        tokio::time::sleep(wait).await;
        wait = (wait * 2).min(Duration::from_secs(120));
    }
}

/// Remembers a job that started, and reads its file's grams while the
/// file is surely there.
async fn start_prusalink_job(
    pool: &Db,
    client: &Arc<prusalink::Client>,
    fetched: &Arc<Mutex<Option<(String, SlicedPrint)>>>,
    printer_id: Uuid,
    job: &prusalink::Job,
) {
    let key = job.key();
    match connections::job(pool, printer_id).await {
        // Seen before Rollcall restarted: keep whether it's logged.
        Ok((Some(k), _)) if k == key => {}
        _ => {
            if let Err(e) = connections::set_job(pool, printer_id, &key, false).await {
                tracing::warn!("printer {printer_id}: {e}");
            }
        }
    }
    if let Some(p) = prusalink::sliced_from_meta(&job.meta) {
        *fetched.lock().await = Some((key, p));
        return;
    }
    let Some(path) = job.download.clone() else {
        return;
    };
    let (client, fetched, name) = (client.clone(), fetched.clone(), job.name.clone());
    tokio::spawn(async move {
        match client.download(&path).await {
            Ok(Some(p)) => *fetched.lock().await = Some((key, p)),
            Ok(None) => tracing::info!("printer {printer_id}: no grams in {name:?}"),
            Err(e) => tracing::info!("printer {printer_id}: downloading {name:?}: {e}"),
        }
    });
}

/// Logs a job that ended. `last` is the job as PrusaLink reported it after
/// the end, when it still did. As in `finish`, the job is marked as logged
/// after it was, or after its tries.
async fn end_prusalink_job(
    pool: &Db,
    client: &prusalink::Client,
    fetched: &Mutex<Option<(String, SlicedPrint)>>,
    printer_id: Uuid,
    owner: Uuid,
    prev: prusalink::Job,
    last: Option<prusalink::Job>,
) -> Result<bool, String> {
    let key = prev.key();
    let wait = client.every();
    let (stored, logged) = retried(printer_id, wait, || async {
        connections::job(pool, printer_id)
            .await
            .map_err(|e| e.to_string())
    })
    .await?;
    // Only a print Rollcall saw start, and only once.
    if stored.as_deref() != Some(key.as_str()) || logged {
        return Ok(false);
    }
    let result = log_prusalink_job(pool, client, fetched, printer_id, owner, &prev, last).await;
    job_done(pool, printer_id, &key).await;
    result
}

/// The part of `end_prusalink_job` that reads the file and writes the print.
async fn log_prusalink_job(
    pool: &Db,
    client: &prusalink::Client,
    fetched: &Mutex<Option<(String, SlicedPrint)>>,
    printer_id: Uuid,
    owner: Uuid,
    prev: &prusalink::Job,
    last: Option<prusalink::Job>,
) -> Result<bool, String> {
    let key = prev.key();
    let wait = client.every();
    let (finished, progress) = match &last {
        Some(j) => (j.state == "FINISHED", j.progress.max(prev.progress)),
        None => (prev.progress >= 99.5, prev.progress),
    };
    let name = prev.name.clone();
    let mut sliced = fetched
        .lock()
        .await
        .take()
        .filter(|(k, _)| *k == key)
        .map(|(_, p)| p)
        .or_else(|| prusalink::sliced_from_meta(&prev.meta));
    if sliced.is_none()
        && let Some(path) = &prev.download
    {
        sliced = retried(printer_id, wait, || async {
            client
                .download(path)
                .await
                .map_err(|e| format!("Couldn't download \"{name}\" to read its filament: {e}"))
        })
        .await?;
    }
    let Some(sliced) = sliced else {
        return Err(format!(
            "Couldn't find the filament used by \"{name}\". Slice it with PrusaSlicer so the \
             file says how much it needs."
        ));
    };
    retried(printer_id, wait, || async {
        log_on_tools(
            pool,
            printer_id,
            owner,
            &key,
            &name,
            &sliced,
            finished,
            prusalink::percent(progress),
        )
        .await
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gcode::SlotUsage;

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

    #[test]
    fn a_stopped_print_uses_its_share() {
        let p = SlicedPrint {
            slots: vec![
                SlotUsage {
                    slot: 1,
                    grams: Decimal::new(2000, 2),
                    profile: None,
                    filament_type: None,
                    color_hex: None,
                },
                SlotUsage {
                    slot: 2,
                    grams: Decimal::new(1, 2),
                    profile: None,
                    filament_type: None,
                    color_hex: None,
                },
            ],
            ..Default::default()
        };
        let half = part_of(&p, 40);
        assert_eq!(half.slots.len(), 1);
        assert_eq!(half.slots[0].grams, Decimal::new(800, 2));
        assert_eq!(part_of(&p, 100).slots.len(), 2);
    }
}
