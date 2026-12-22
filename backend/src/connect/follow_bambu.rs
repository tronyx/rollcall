//! Following a Bambu Lab printer: its MQTT reports say when a print starts
//! and ends and what's in the AMS; the print's 3MF, fetched over FTPS, says
//! how many grams each filament took. A print whose file the printer doesn't
//! share is logged without grams, to be entered on the Prints page.

use super::{
    bambu,
    log::{LOG_WAIT, announce, announce_slots, job_done, part_of, retried, without_skipped},
    supervisor::{Link, supervise},
    tls,
};
use crate::{
    db::Db,
    events::Events,
    gcode::SlicedPrint,
    logging::mask,
    models::{LinkState, Live},
    net::Reach,
    repo::{connections, connections::Stored, prints},
};
use std::{
    collections::{BTreeMap, HashMap},
    convert::Infallible,
    io,
    sync::Arc,
    time::Duration,
};
use tokio::{
    sync::{Mutex, RwLock},
    time::Instant,
};
use uuid::Uuid;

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

/// How often a printer's RFID tags are matched again when none changed.
const TAG_CHECK: Duration = Duration::from_secs(30);

/// How long after a print ended the AMS's count of what's left is still
/// watched: it can settle a moment after the printer says the print is done.
const SETTLE: Duration = Duration::from_secs(120);

/// How often an AMS unit's humidity is noted for the spools in it, when its
/// level stays the same; and the least time between two notes when it doesn't.
const AIR_EVERY: Duration = Duration::from_secs(60 * 60);
const AIR_AT_MOST_EVERY: Duration = Duration::from_secs(10 * 60);
/// Without a level from the printer, a move of this many percent counts as one.
const AIR_STEP: u8 = 10;

/// The humidity last noted for an AMS unit.
struct AirNoted {
    at: Instant,
    level: Option<u8>,
    pct: u8,
}

/// Notes each AMS unit's humidity as a reading for the spools in it: once an
/// hour, or sooner when its level changes. It goes the way a reading typed
/// in does, so the humidity alert sees it. Returns whether any was noted.
async fn note_air(
    pool: &Db,
    printer_id: Uuid,
    owner: Uuid,
    tracker: &bambu::Tracker,
    noted: &mut BTreeMap<i16, AirNoted>,
) -> bool {
    let mut any = false;
    for unit in &tracker.ams {
        let Some(pct) = unit.humidity_pct else {
            continue;
        };
        let due = match noted.get(&unit.unit) {
            None => true,
            Some(n) => {
                let moved = match (n.level, unit.humidity_level) {
                    (Some(a), Some(b)) => a != b,
                    _ => n.pct.abs_diff(pct) >= AIR_STEP,
                };
                n.at.elapsed() >= AIR_EVERY || (moved && n.at.elapsed() >= AIR_AT_MOST_EVERY)
            }
        };
        if !due {
            continue;
        }
        noted.insert(
            unit.unit,
            AirNoted {
                at: Instant::now(),
                level: unit.humidity_level,
                pct,
            },
        );
        let slots = match connections::slots(pool, printer_id).await {
            Ok(s) => s,
            Err(e) => {
                tracing::warn!("printer {printer_id}: {e}");
                continue;
            }
        };
        for slot in slots
            .iter()
            .filter(|s| bambu::unit_of(s.slot).is_some_and(|(u, _)| u == unit.unit))
        {
            let reading = crate::models::NewHumidityReading {
                measured_at: None,
                humidity_pct: pct.into(),
                temperature_c: unit.temperature_c,
                note: Some(format!("From {}", unit.label)),
            };
            match crate::repo::humidity::add(pool, owner, slot.spool_id, reading).await {
                Ok(_) => any = true,
                Err(e) => tracing::warn!("printer {printer_id}: noting humidity: {e}"),
            }
        }
    }
    any
}

/// What each tray held when the printer's job started, if that was kept.
async fn start_remains(pool: &Db, printer_id: Uuid, key: &str) -> bambu::Remains {
    match connections::job_trays(pool, printer_id, key).await {
        Ok(Some(json)) => serde_json::from_str(&json).unwrap_or_default(),
        Ok(None) => Default::default(),
        Err(e) => {
            tracing::warn!("printer {printer_id}: {e}");
            Default::default()
        }
    }
}

/// A print whose file the printer doesn't share: it's logged with the trays
/// it fed from and the spools in them, and waits for its grams on the Prints
/// page. Where the AMS counted what its spools lost over the print, that is
/// kept as a suggestion for the grams. Nothing is logged when the slicer
/// script already logged it.
#[allow(clippy::too_many_arguments)]
async fn needing_grams(
    pool: &Db,
    tracker: &bambu::Tracker,
    printer_id: Uuid,
    owner: Uuid,
    (key, run): (&str, &str),
    name: &str,
    finished: bool,
    skips: (&[u8], u8),
) -> Result<bool, String> {
    let slots = connections::slots(pool, printer_id)
        .await
        .map_err(|e| e.to_string())?;
    let estimates = tracker.used_since(&start_remains(pool, printer_id, key).await);
    // The trays seen feeding, and any other whose spool lost some: a tray
    // that fed while Rollcall was away still counts.
    let mut used = tracker.trays_used.clone();
    used.extend(estimates.keys().copied());
    let trays: Vec<prints::UsedTray> = used
        .iter()
        .map(|t| {
            let tray = tracker.trays.iter().find(|x| x.slot == *t);
            prints::UsedTray {
                spool_id: slots.iter().find(|p| p.slot == *t).map(|p| p.spool_id),
                filament_type: tray.and_then(|x| x.filament_type.clone()),
                color_hex: tray.and_then(|x| x.color_hex.clone()),
                printer_slot: Some(*t),
                label: Some(bambu::slot_label(*t)),
                estimated_grams: estimates.get(t).copied(),
            }
        })
        .collect();
    let title = if name.is_empty() {
        "Untitled print"
    } else {
        name
    };
    match prints::create_needing_grams(pool, owner, printer_id, run, title, &trays, finished, skips)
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
pub(super) async fn run(
    pool: Db,
    events: Events,
    row: Stored,
    live: Arc<RwLock<Live>>,
    reach: Reach,
) {
    let target = bambu::Target {
        host: row.host.clone(),
        serial: row.serial.clone().unwrap_or_default(),
        access_code: row.secret.clone().unwrap_or_default(),
        mqtt_port: bambu::MQTT_PORT,
        ftps_port: bambu::FTPS_PORT,
        reach,
    };
    follow(pool, events, row.printer_id, row.owner_id, target, live).await
}

/// Follows a Bambu Lab printer until the task is stopped. Public for tests,
/// which point it at a simulated printer on other ports.
#[doc(hidden)]
pub async fn follow(
    pool: Db,
    events: Events,
    printer_id: Uuid,
    owner: Uuid,
    target: bambu::Target,
    live: Arc<RwLock<Live>>,
) {
    let link = Bambu {
        pool,
        events,
        printer_id,
        owner,
        target,
        config: tls::printer_config(),
        tracker: bambu::Tracker::default(),
        fetched: Arc::default(),
        tags_seen: BTreeMap::new(),
        tags_checked: Instant::now(),
        air_noted: BTreeMap::new(),
        settling: None,
    };
    supervise(printer_id, live, link).await
}

struct Bambu {
    pool: Db,
    events: Events,
    printer_id: Uuid,
    owner: Uuid,
    target: bambu::Target,
    config: Arc<rustls::ClientConfig>,
    /// The printer's state, kept across reconnects.
    tracker: bambu::Tracker,
    /// The 3MF of the print running now, read when it started.
    fetched: Arc<Mutex<Option<(String, SlicedPrint)>>>,
    /// RFID tags in the slots, as last matched to spools, and when.
    tags_seen: BTreeMap<i16, connections::TagSeen>,
    tags_checked: Instant,
    /// The humidity last noted for each AMS unit.
    air_noted: BTreeMap<i16, AirNoted>,
    /// The print that just ended, while the AMS's count may still settle.
    settling: Option<Settling>,
}

/// A print that ended a moment ago: its job, what the trays held when it
/// started and when last looked at, and when it ended.
struct Settling {
    key: String,
    start: bambu::Remains,
    seen: bambu::Remains,
    since: Instant,
}

impl Link for Bambu {
    type Error = io::Error;

    fn address(&self) -> &str {
        &self.target.host
    }

    fn reason(&self, e: &io::Error) -> String {
        reason(&self.target.host, e)
    }

    async fn session(&mut self, live: &Arc<RwLock<Live>>) -> Result<Infallible, io::Error> {
        let (pool, events, config, target) = (&self.pool, &self.events, &self.config, &self.target);
        let (printer_id, owner) = (self.printer_id, self.owner);
        let (tracker, fetched) = (&mut self.tracker, &self.fetched);
        let (tags_seen, tags_checked) = (&mut self.tags_seen, &mut self.tags_checked);
        let (air_noted, settling) = (&mut self.air_noted, &mut self.settling);
        let mut session = bambu::Session::open(config.clone(), target).await?;
        {
            let mut l = live.write().await;
            l.state = LinkState::Online;
            l.message = None;
        }
        tracing::debug!("printer {printer_id}: connected over MQTT");
        loop {
            let report = session.next().await?;
            tracing::trace!("printer {printer_id}: report {}", mask::json(&report));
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
                *tags_checked = Instant::now();
                match connections::match_tags(pool, owner, printer_id, &tags, tags_seen).await {
                    Ok((seen, changed)) => {
                        *tags_seen = seen;
                        if changed {
                            announce_slots(pool, events, owner).await;
                        }
                    }
                    Err(e) => tracing::warn!("printer {printer_id}: matching tags: {e}"),
                }
            }
            if note_air(pool, printer_id, owner, tracker, air_noted).await {
                announce_slots(pool, events, owner).await;
            }
            // The AMS's count of the print that just ended, if it moved.
            if settling
                .as_ref()
                .is_some_and(|s| s.since.elapsed() > SETTLE)
            {
                *settling = None;
            }
            if let Some(s) = settling.as_mut() {
                let now = tracker.remains();
                if now != s.seen {
                    s.seen = now;
                    let estimates = tracker.used_since(&s.start);
                    match prints::estimate(pool, owner, printer_id, &s.key, &estimates).await {
                        Ok(true) => announce(pool, events, owner).await,
                        Ok(false) => {}
                        Err(e) => tracing::warn!("printer {printer_id}: {e}"),
                    }
                }
            }
            for job in jobs {
                match job {
                    bambu::JobEvent::Started {
                        key,
                        name,
                        gcode_file,
                    } => {
                        tracing::debug!(
                            "printer {printer_id}: job {key} ({name:?}) started; file {gcode_file:?}"
                        );
                        *settling = None;
                        if let Err(e) = connections::start_job(pool, printer_id, &key).await {
                            tracing::warn!("printer {printer_id}: {e}");
                        }
                        // The slice it prints, kept from a new slice of the
                        // same name until the job ends.
                        if let Err(e) =
                            prints::mark_printing(pool, owner, printer_id, &name, None, true).await
                        {
                            tracing::warn!("printer {printer_id}: {e}");
                        }
                        // What the AMS says is left on each spool, to
                        // compare with at the end.
                        let remains = tracker.remains();
                        if !remains.is_empty()
                            && let Ok(json) = serde_json::to_string(&remains)
                            && let Err(e) =
                                connections::set_job_trays(pool, printer_id, &key, &json).await
                        {
                            tracing::warn!("printer {printer_id}: {e}");
                        }
                        let (config, target, fetched, pool) = (
                            config.clone(),
                            target.clone(),
                            fetched.clone(),
                            pool.clone(),
                        );
                        events.spawn(async move {
                            match bambu::fetch_print(config, &target, &name, gcode_file.as_deref())
                                .await
                            {
                                Ok(Some(p)) => {
                                    tracing::debug!(
                                        "printer {printer_id}: read {name:?} from the printer: {} filament(s), {} g",
                                        p.slots.len(),
                                        p.slots.iter().map(|s| s.grams).sum::<rust_decimal::Decimal>()
                                    );
                                    // Its own file says which plate it is.
                                    if let Err(e) = prints::mark_printing(
                                        &pool, owner, printer_id, &name, Some(&p), false,
                                    )
                                    .await
                                    {
                                        tracing::warn!("printer {printer_id}: {e}");
                                    }
                                    *fetched.lock().await = Some((key, p))
                                }
                                Ok(None) => tracing::info!(
                                    "printer {printer_id}: no readable 3MF for {name:?} yet"
                                ),
                                Err(e) => {
                                    tracing::info!("printer {printer_id}: fetching {name:?}: {e}")
                                }
                            }
                        });
                    }
                    bambu::JobEvent::Ended {
                        key,
                        name,
                        gcode_file,
                        finished,
                        percent,
                        skipped,
                    } => {
                        tracing::debug!(
                            "printer {printer_id}: job {key} ({name:?}) ended; finished {finished}, at {percent}%, {} object(s) skipped",
                            skipped.len()
                        );
                        let msg = finish(
                            pool,
                            config,
                            target,
                            tracker,
                            fetched,
                            printer_id,
                            owner,
                            (&key, &name, gcode_file.as_deref(), finished, percent),
                            &skipped,
                        )
                        .await;
                        let start = start_remains(pool, printer_id, &key).await;
                        // The run just logged: the AMS's count goes on it.
                        let run = prints::runs(pool, owner, printer_id, &key)
                            .await
                            .ok()
                            .and_then(|r| r.last().map(|(run, _)| run.clone()))
                            .unwrap_or_else(|| key.clone());
                        if !start.is_empty() {
                            *settling = Some(Settling {
                                key: run,
                                start,
                                seen: tracker.remains(),
                                since: Instant::now(),
                            });
                        }
                        match msg {
                            Ok(true) => {
                                // A print went through, so an earlier
                                // print's problem is old news.
                                live.write().await.message = None;
                                announce(pool, events, owner).await;
                            }
                            Ok(false) => {}
                            Err(m) => {
                                tracing::warn!("printer {printer_id}: {m}");
                                live.write().await.message = Some(m);
                                // A print may have been logged waiting for its grams.
                                announce(pool, events, owner).await;
                            }
                        }
                    }
                }
            }
        }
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
    skipped: &[u8],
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
    // The same job printed again is a print of its own.
    let runs = retried(printer_id, LOG_WAIT, || async {
        prints::runs(pool, owner, printer_id, key)
            .await
            .map_err(|e| e.to_string())
    })
    .await?;
    let run = prints::next_run(key, &runs);
    let mut sliced = fetched
        .lock()
        .await
        .take()
        .filter(|(k, _)| k == key)
        .map(|(_, p)| p);
    tracing::debug!(
        "printer {printer_id}: {name:?}: {}",
        if sliced.is_some() {
            "grams from the 3MF read when it started"
        } else {
            "no 3MF read at the start; downloading it"
        }
    );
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
    // A reprint whose file the printer doesn't share took what its last
    // whole run took: a run of this job, else a print of a job of the same
    // name, which a print sent again gets as a new task.
    if sliced.is_none() {
        // Not when the slicer script has it: a new slice has its own grams.
        let earlier = if runs.is_empty() {
            match prints::slicer_has(pool, owner, printer_id, name).await {
                Ok(false) => prints::same_name_runs(pool, owner, printer_id, name)
                    .await
                    .unwrap_or_else(|e| {
                        tracing::warn!("printer {printer_id}: {e}");
                        Vec::new()
                    }),
                Ok(true) => Vec::new(),
                Err(e) => {
                    tracing::warn!("printer {printer_id}: {e}");
                    Vec::new()
                }
            }
        } else {
            runs.clone()
        };
        match prints::reprint_of(pool, owner, &earlier).await {
            Ok(Some(p)) => {
                tracing::info!(
                    "printer {printer_id}: {name:?} printed again; its grams are the last run's"
                );
                sliced = Some(p);
            }
            Ok(None) => {}
            Err(e) => tracing::warn!("printer {printer_id}: {e}"),
        }
    }
    let result = log_bambu_job(
        pool,
        tracker,
        printer_id,
        owner,
        sliced,
        (key, &run, name, finished, percent),
        skipped,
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
    (key, run, name, finished, percent): (&str, &str, &str, bool, u8),
    skipped: &[u8],
) -> Result<bool, String> {
    let Some(sliced) = sliced else {
        return retried(printer_id, LOG_WAIT, || async {
            needing_grams(
                pool,
                tracker,
                printer_id,
                owner,
                (key, run),
                name,
                finished,
                (skipped, percent),
            )
            .await
        })
        .await;
    };
    // Objects skipped part way take off an estimate of what they'd have used.
    let used = without_skipped(&sliced, part_of(&sliced, percent), skipped, percent);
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
            pool, owner, printer_id, run, &title, &used, &sliced, &spools, finished,
        )
        .await
        .map_err(|e| e.to_string())?;
        Ok(true)
    })
    .await
}
