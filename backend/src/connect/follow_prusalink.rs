//! Following a Prusa printer through PrusaLink: the status and the job are
//! polled, a job that starts is remembered and its file's grams read, and a
//! job that ends is logged.

use super::{
    dial::Dial,
    http,
    log::{announce, job_done, log_on_tools, retried},
    prusalink,
    supervisor::{Link, supervise},
};
use crate::{
    db::Db,
    events::Events,
    gcode::SlicedPrint,
    models::{LinkState, Live},
    repo::{connections, connections::Stored},
};
use std::{convert::Infallible, sync::Arc, time::Duration};
use tokio::sync::{Mutex, RwLock};
use uuid::Uuid;

/// `dial`: how the printer's connections are opened. Directly, that is as
/// far as the owner may connect: short of an admin's reach, every
/// connection checks where it goes. Through a connector, all of them are the
/// connector's.
pub(super) async fn run(
    pool: Db,
    events: Events,
    row: Stored,
    live: Arc<RwLock<Live>>,
    dial: Dial,
) {
    let target = prusalink::Target {
        base: http::base_url(&row.host, None),
        username: row.username.clone().filter(|u| !u.is_empty()),
        secret: row.secret.clone().filter(|k| !k.is_empty()),
        every: Duration::from_secs(5),
        dial,
    };
    let client = prusalink::Client::new(target.clone());
    follow_with(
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
        http::Error::Connector { shown } => (*shown).into(),
    }
}

/// Follows a Prusa printer through PrusaLink until the task is stopped.
/// Public for tests, which point it at a simulated printer.
#[doc(hidden)]
pub async fn follow(
    pool: Db,
    events: Events,
    printer_id: Uuid,
    owner: Uuid,
    target: prusalink::Target,
    live: Arc<RwLock<Live>>,
) {
    let client = prusalink::Client::new(target.clone());
    follow_with(pool, events, printer_id, owner, client, target, live).await
}

async fn follow_with(
    pool: Db,
    events: Events,
    printer_id: Uuid,
    owner: Uuid,
    client: prusalink::Client,
    target: prusalink::Target,
    live: Arc<RwLock<Live>>,
) {
    let link = PrusaLink {
        pool,
        events,
        printer_id,
        owner,
        client: Arc::new(client),
        target,
        fetched: Arc::default(),
    };
    supervise(printer_id, live, link).await
}

struct PrusaLink {
    pool: Db,
    events: Events,
    printer_id: Uuid,
    owner: Uuid,
    client: Arc<prusalink::Client>,
    target: prusalink::Target,
    /// The print file's grams, read when the job started.
    fetched: Arc<Mutex<Option<(String, SlicedPrint)>>>,
}

impl Link for PrusaLink {
    type Error = http::Error;

    fn address(&self) -> &str {
        &self.target.base
    }

    fn reason(&self, e: &http::Error) -> String {
        prusalink_reason(&self.target.base, e)
    }

    async fn session(&mut self, live: &Arc<RwLock<Live>>) -> Result<Infallible, http::Error> {
        let (pool, events, client, fetched) =
            (&self.pool, &self.events, &self.client, &self.fetched);
        let (printer_id, owner) = (self.printer_id, self.owner);
        let tools = client.tools().await?;
        live.write().await.message = None;
        // A job Rollcall saw start, still to log; it may have ended
        // while Rollcall was away.
        let mut current = match connections::job(pool, printer_id).await {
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
                        start_prusalink_job(pool, client, fetched, printer_id, owner, &job).await;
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
                tracing::debug!(
                    "printer {printer_id}: job {} ({:?}) ended; PrusaLink {} it afterwards",
                    prev.id,
                    prev.name,
                    if last.is_some() {
                        "still showed"
                    } else {
                        "no longer showed"
                    }
                );
                match end_prusalink_job(pool, client, fetched, printer_id, owner, prev, last).await
                {
                    Ok(true) => {
                        live.write().await.message = None;
                        announce(pool, events, owner).await;
                    }
                    Ok(false) => {}
                    Err(m) => {
                        tracing::warn!("printer {printer_id}: {m}");
                        live.write().await.message = Some(m);
                    }
                }
            }
            tokio::time::sleep(self.target.every).await;
        }
    }
}

/// Remembers a job that started, and reads its file's grams while the
/// file is surely there.
async fn start_prusalink_job(
    pool: &Db,
    client: &Arc<prusalink::Client>,
    fetched: &Arc<Mutex<Option<(String, SlicedPrint)>>>,
    printer_id: Uuid,
    owner: Uuid,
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
            // The slice it prints, kept from a new slice of the same name
            // until the job ends.
            if let Err(e) =
                crate::repo::prints::mark_printing(pool, owner, printer_id, &job.name, None, true)
                    .await
            {
                tracing::warn!("printer {printer_id}: {e}");
            }
        }
    }
    tracing::debug!("printer {printer_id}: job {key} ({:?}) started", job.name);
    if let Some(p) = prusalink::sliced_from_meta(&job.meta) {
        tracing::debug!("printer {printer_id}: grams from the job's metadata");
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
