//! Following a Bambu Lab printer: its MQTT reports say when a print starts
//! and ends and what's in the AMS; the print's 3MF, fetched over FTPS, says
//! how many grams each filament took. A print whose file the printer doesn't
//! share is logged without grams, to be entered on the Prints page.

use super::{
    bambu,
    log::{LOG_WAIT, announce, announce_slots, job_done, part_of, retried},
    supervisor::{Link, supervise},
    tls,
};
use crate::{
    db::Db,
    events::Events,
    gcode::SlicedPrint,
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
        public_only: reach == Reach::Public,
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
        let mut session = bambu::Session::open(config.clone(), target).await?;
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
            for job in jobs {
                match job {
                    bambu::JobEvent::Started {
                        key,
                        name,
                        gcode_file,
                    } => {
                        if let Err(e) = connections::set_job(pool, printer_id, &key, false).await {
                            tracing::warn!("printer {printer_id}: {e}");
                        }
                        let (config, target, fetched) =
                            (config.clone(), target.clone(), fetched.clone());
                        events.spawn(async move {
                            match bambu::fetch_print(config, &target, &name, gcode_file.as_deref())
                                .await
                            {
                                Ok(Some(p)) => *fetched.lock().await = Some((key, p)),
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
                    } => {
                        let msg = finish(
                            pool,
                            config,
                            target,
                            tracker,
                            fetched,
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
