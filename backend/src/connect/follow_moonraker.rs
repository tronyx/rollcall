//! Following a Klipper printer through Moonraker. Rollcall listens on
//! Moonraker's WebSocket for the print's state and for history changes, and
//! falls back to asking over HTTP every few seconds when the socket can't
//! be opened. Either way the print history says which prints ended.

use super::{
    http,
    log::{announce, log_on_tools, retried},
    moonraker,
    supervisor::{Link, supervise},
};
use crate::{
    db::Db,
    events::Events,
    models::{LinkState, Live},
    net::Reach,
    repo::{connections, connections::Stored},
};
use std::{convert::Infallible, sync::Arc, time::Duration};
use tokio::sync::RwLock;
use uuid::Uuid;

/// `reach`: how far the owner may connect. Short of an admin's, every
/// connection checks where it goes.
pub(super) async fn run(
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
pub async fn follow(
    pool: Db,
    events: Events,
    printer_id: Uuid,
    owner: Uuid,
    target: moonraker::Target,
    live: Arc<RwLock<Live>>,
) {
    let client = moonraker::Client::new(target.clone());
    follow_with(pool, events, printer_id, owner, client, target, live).await
}
async fn follow_with(
    pool: Db,
    events: Events,
    printer_id: Uuid,
    owner: Uuid,
    client: moonraker::Client,
    target: moonraker::Target,
    live: Arc<RwLock<Live>>,
) {
    let link = Moonraker {
        pool,
        events,
        printer_id,
        owner,
        client,
        target,
    };
    supervise(printer_id, live, link).await
}

struct Moonraker {
    pool: Db,
    events: Events,
    printer_id: Uuid,
    owner: Uuid,
    client: moonraker::Client,
    target: moonraker::Target,
}

impl Link for Moonraker {
    type Error = moonraker::Error;

    fn address(&self) -> &str {
        &self.target.base
    }

    fn reason(&self, e: &moonraker::Error) -> String {
        moonraker_reason(&self.target.base, e)
    }

    async fn session(&mut self, live: &Arc<RwLock<Live>>) -> Result<Infallible, moonraker::Error> {
        let (pool, events, client) = (&self.pool, &self.events, &self.client);
        let (printer_id, owner) = (self.printer_id, self.owner);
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
            match moonraker_history(pool, client, printer_id, owner, jobs).await? {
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
            tokio::time::sleep(self.target.every).await;
        }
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
