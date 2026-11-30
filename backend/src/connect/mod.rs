//! Printer connections: Rollcall follows a printer over its own local API
//! and logs each print by itself, with no slicer script. Each connection
//! runs as a background task that reconnects when the printer goes away.
//!
//! - Bambu Lab: MQTT for the printer's state, FTPS for the print's 3MF.

pub mod bambu;
pub mod ftps;
pub mod mqtt;
pub mod threemf;
pub mod tls;

pub use crate::models::{LinkState, Live, Tray};
use crate::{
    db::Db,
    events::{self, Change, Events},
    gcode::SlicedPrint,
    models::ConnectionKind,
    repo::{connections, connections::Stored, prints},
};
use rust_decimal::Decimal;
use std::{collections::HashMap, io, sync::Arc, time::Duration};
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

    async fn start(self: &Arc<Self>, row: Stored) {
        let live = Arc::new(RwLock::new(Live {
            state: LinkState::Connecting,
            ..Default::default()
        }));
        let task = match row.kind() {
            Some(ConnectionKind::Bambu) => tokio::spawn(run_bambu(
                self.pool.clone(),
                self.events.clone(),
                row.clone(),
                live.clone(),
            )),
            None => return,
        };
        self.running
            .lock()
            .await
            .insert(row.printer_id, Running { task, live });
    }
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

async fn run_bambu(pool: Db, events: Events, row: Stored, live: Arc<RwLock<Live>>) {
    let target = bambu::Target {
        host: row.host.clone(),
        serial: row.serial.clone().unwrap_or_default(),
        access_code: row.secret.clone().unwrap_or_default(),
        mqtt_port: bambu::MQTT_PORT,
        ftps_port: bambu::FTPS_PORT,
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
                                Ok(true) => announce(&pool, &events, owner).await,
                                Ok(false) => {}
                                Err(m) => {
                                    tracing::warn!("printer {printer_id}: {m}");
                                    live.write().await.message = Some(m);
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
/// when there was nothing to do, Err with a message for the person.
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
    let (job, logged) = connections::job(pool, printer_id)
        .await
        .map_err(|e| e.to_string())?;
    // Only a print Rollcall saw start, and only once.
    if job.as_deref() != Some(key) || logged {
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
                    connections::set_job(pool, printer_id, key, true)
                        .await
                        .map_err(|e| e.to_string())?;
                    return Err(format!(
                        "Couldn't download \"{name}\" from the printer to read its filament: {e}"
                    ));
                }
                Err(_) => tokio::time::sleep(Duration::from_secs(5)).await,
            }
        }
    }
    connections::set_job(pool, printer_id, key, true)
        .await
        .map_err(|e| e.to_string())?;
    let Some(sliced) = sliced else {
        return Err(format!(
            "Couldn't find the filament used by \"{name}\" in the printer's copy of it."
        ));
    };
    let used = part_of(&sliced, percent);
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
            let tray = tracker.tray_for(&sliced, s.slot)?;
            let spool = slots.iter().find(|p| p.slot == tray)?.spool_id;
            Some((s.slot, spool))
        })
        .collect();
    let title = if finished || name.is_empty() {
        if name.is_empty() {
            "Untitled print".to_string()
        } else {
            name.to_string()
        }
    } else {
        format!("{name} (stopped at {percent}%)")
    };
    prints::create_from_printer(pool, owner, printer_id, key, &title, &used, &spools)
        .await
        .map_err(|e| e.to_string())?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gcode::SlotUsage;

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
