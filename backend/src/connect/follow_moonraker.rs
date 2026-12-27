//! Following a Klipper printer through Moonraker. Rollcall listens on
//! Moonraker's WebSocket for the print's state and for history changes, and
//! asks over HTTP every few seconds instead while the socket can't be
//! opened. Either way the print history, read over HTTP, says which prints
//! ended.

use super::{
    dial::Dial,
    http,
    log::{announce, announce_slots, log_used_on_tools, retried},
    moonraker,
    moonraker_ws::{self, Notice},
    supervisor::{Link, supervise},
};
use crate::{
    db::Db,
    events::Events,
    models::{LinkState, Live},
    net::Reach,
    repo::{connections, connections::Stored},
};
use std::{collections::BTreeMap, convert::Infallible, sync::Arc, time::Duration};
use tokio::{sync::RwLock, time::Instant};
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
        Dial::Direct(reach),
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
    let reach = if target.public_only {
        Reach::Public
    } else {
        Reach::Anywhere
    };
    let dial = Dial::Direct(reach);
    follow_with(pool, events, printer_id, owner, client, target, dial, live).await
}

/// [`follow`], with Moonraker's WebSocket opened the way `dial` says. For
/// tests of a socket that goes through a helper; the HTTP requests don't
/// yet, and are made as `target` says.
#[doc(hidden)]
pub async fn follow_through(
    pool: Db,
    events: Events,
    printer_id: Uuid,
    owner: Uuid,
    target: moonraker::Target,
    dial: Dial,
    live: Arc<RwLock<Live>>,
) {
    let client = moonraker::Client::new(target.clone());
    follow_with(pool, events, printer_id, owner, client, target, dial, live).await
}

#[allow(clippy::too_many_arguments)]
async fn follow_with(
    pool: Db,
    events: Events,
    printer_id: Uuid,
    owner: Uuid,
    client: moonraker::Client,
    target: moonraker::Target,
    dial: Dial,
    live: Arc<RwLock<Live>>,
) {
    let link = Moonraker {
        pool,
        events,
        printer_id,
        owner,
        client,
        target,
        dial,
        socket_after: Instant::now(),
        socket_fails: 0,
        tags_seen: BTreeMap::new(),
    };
    supervise(printer_id, live, link).await
}

/// How long the socket may say nothing before it's asked whether it's
/// there, and how many times in a row before it's taken for gone.
const QUIET: Duration = Duration::from_secs(30);
const QUIET_ROUNDS: u8 = 3;
/// How often the history is read anyway while the socket is open, in case
/// a change went by unheard.
const LOOK_EVERY: Duration = Duration::from_secs(10 * 60);
/// How long a socket that didn't open, or dropped, is left before it's
/// tried again: this long the first time, longer each time after.
const SOCKET_RETRY: Duration = Duration::from_secs(60);
const SOCKET_RETRY_MOST: Duration = Duration::from_secs(15 * 60);

struct Moonraker {
    pool: Db,
    events: Events,
    printer_id: Uuid,
    owner: Uuid,
    client: moonraker::Client,
    target: moonraker::Target,
    /// How the socket is opened.
    dial: Dial,
    /// When the socket is tried next, and how often it failed in a row.
    socket_after: Instant,
    socket_fails: u32,
    /// The spool tags a Snapmaker U1's toolheads read, as last matched.
    tags_seen: BTreeMap<i16, connections::TagSeen>,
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
        // Over HTTP first: it says in plain terms why Moonraker can't be
        // reached or turned Rollcall away, which a socket doesn't.
        let klipper = self.client.klipper().await?;
        live.write().await.message = None;
        loop {
            if Instant::now() >= self.socket_after {
                let ended = match self.open_feed().await {
                    Ok(feed) => {
                        self.socket_fails = 0;
                        let why = self.listen(feed, klipper, live).await?;
                        format!("ended ({why})")
                    }
                    Err(e) => format!("didn't open ({e})"),
                };
                let wait = (SOCKET_RETRY * 2u32.saturating_pow(self.socket_fails.min(8)))
                    .min(SOCKET_RETRY_MOST);
                if self.socket_fails == 0 {
                    tracing::info!(
                        "printer {}: Moonraker's WebSocket {ended}; asking over HTTP every {} s \
                         meanwhile",
                        self.printer_id,
                        self.target.every.as_secs()
                    );
                }
                self.socket_fails += 1;
                self.socket_after = Instant::now() + wait;
            }
            self.look(klipper, None, live).await?;
            tokio::time::sleep(self.target.every).await;
        }
    }
}

impl Moonraker {
    async fn open_feed(&self) -> Result<moonraker_ws::Feed, String> {
        // A Moonraker that wants its key gives a token for the socket.
        let token = match &self.target.api_key {
            Some(_) => Some(
                self.client
                    .oneshot_token()
                    .await
                    .map_err(|e| format!("no token for it: {e}"))?,
            ),
            None => None,
        };
        moonraker_ws::Feed::open(&self.dial, &self.target.base, token.as_deref()).await
    }

    /// Reads the print history, logs what ended, and shows the printer's
    /// state: `status` as the socket reported it, else asked for.
    async fn look(
        &mut self,
        klipper: moonraker::Klipper,
        status: Option<moonraker::Status>,
        live: &Arc<RwLock<Live>>,
    ) -> Result<(), moonraker::Error> {
        let (pool, client) = (&self.pool, &self.client);
        let status = match status {
            Some(s) => s,
            None => client.status().await?,
        };
        let jobs = client.history(5).await?;
        // A Snapmaker U1 says what is in each toolhead, and which toolhead
        // each slicer filament prints on; other printers show the last
        // print's filaments.
        let (trays, map) = if klipper.snapmaker {
            let u1 = client.snapmaker().await?;
            (
                moonraker::snapmaker_trays(&u1),
                moonraker::extruder_map(&u1),
            )
        } else {
            let meta = jobs.first().map(|j| &j.metadata);
            (
                moonraker::trays(klipper.tools, meta.unwrap_or(&serde_json::Value::Null)),
                Vec::new(),
            )
        };
        let tags: Vec<(i16, String)> = trays
            .iter()
            .filter_map(|t| Some((t.slot, t.tag.clone()?)))
            .collect();
        {
            let mut l = live.write().await;
            l.state = LinkState::Online;
            moonraker::live(&mut l, &status, trays);
            l.last_seen_at = Some(chrono::Utc::now());
        }
        // A tagged spool goes in its toolhead's slot, as on a Bambu Lab
        // printer.
        if !tags.is_empty() || !self.tags_seen.is_empty() {
            match connections::match_tags(pool, self.owner, self.printer_id, &tags, &self.tags_seen)
                .await
            {
                Ok((seen, changed)) => {
                    self.tags_seen = seen;
                    if changed {
                        announce_slots(pool, &self.events, self.owner).await;
                    }
                }
                Err(e) => tracing::warn!("printer {}: matching tags: {e}", self.printer_id),
            }
        }
        match moonraker_history(
            pool,
            client,
            self.printer_id,
            self.owner,
            jobs,
            &map,
            &status,
        )
        .await?
        {
            Ok(true) => {
                live.write().await.message = None;
                announce(pool, &self.events, self.owner).await;
            }
            Ok(false) => {}
            Err(m) => {
                tracing::warn!("printer {}: {m}", self.printer_id);
                live.write().await.message = Some(m);
            }
        }
        Ok(())
    }

    /// Follows the printer over the socket until the socket fails, and
    /// says why it did. An error is Moonraker's HTTP API failing, which
    /// ends the session.
    async fn listen(
        &mut self,
        mut feed: moonraker_ws::Feed,
        klipper: moonraker::Klipper,
        live: &Arc<RwLock<Live>>,
    ) -> Result<String, moonraker::Error> {
        let mut watched = moonraker::Watched::default();
        match feed.subscribe(klipper.snapmaker).await {
            Ok(status) => watched.merge(&status),
            Err(e) => return Ok(e),
        }
        tracing::info!(
            "printer {}: following Moonraker over its WebSocket{}",
            self.printer_id,
            if feed.agent { ", as an agent" } else { "" }
        );
        self.look(klipper, Some(watched.status()), live).await?;
        let mut looked = Instant::now();
        let mut quiet = 0u8;
        loop {
            let notice = match tokio::time::timeout(QUIET, feed.next()).await {
                Ok(Ok(notice)) => {
                    quiet = 0;
                    notice
                }
                Ok(Err(e)) => return Ok(e),
                Err(_) => {
                    quiet += 1;
                    if quiet > QUIET_ROUNDS {
                        return Ok("it went quiet".into());
                    }
                    if let Err(e) = feed.ping().await {
                        return Ok(e);
                    }
                    Notice::Nothing
                }
            };
            match notice {
                Notice::Status(changes) => {
                    // A U1's toolhead changed: show it, and match its tag.
                    if changes.get("print_task_config").is_some()
                        || changes.get("filament_detect").is_some()
                    {
                        watched.merge(&changes);
                        self.look(klipper, Some(watched.status()), live).await?;
                        looked = Instant::now();
                        continue;
                    }
                    watched.merge(&changes);
                    let status = watched.status();
                    let mut l = live.write().await;
                    l.print_state = Some(status.state).filter(|s| !s.is_empty());
                    if status.filename.is_some() {
                        l.job = status.filename;
                    }
                    l.progress = status.progress;
                    l.last_seen_at = Some(chrono::Utc::now());
                }
                Notice::History => {
                    self.look(klipper, Some(watched.status()), live).await?;
                    looked = Instant::now();
                }
                Notice::KlippyReady => {
                    match feed.subscribe(klipper.snapmaker).await {
                        Ok(status) => watched.merge(&status),
                        Err(e) => return Ok(e),
                    }
                    self.look(klipper, Some(watched.status()), live).await?;
                    looked = Instant::now();
                }
                Notice::KlippyDown(what) => {
                    watched.state = what.to_string();
                    let mut l = live.write().await;
                    l.print_state = Some(what.to_string());
                    l.progress = None;
                    l.last_seen_at = Some(chrono::Utc::now());
                }
                Notice::SetSpool(params) => self.set_spool(&params, live).await,
                Notice::Nothing => {}
            }
            if looked.elapsed() > LOOK_EVERY {
                self.look(klipper, Some(watched.status()), live).await?;
                looked = Instant::now();
            }
        }
    }

    /// A Klipper macro said which spool is on a tool (`SET_SPOOL`): the
    /// spool with that label code or id, among the ones the printer's owner
    /// may change, goes in the tool's slot. An empty name empties the slot.
    async fn set_spool(&self, params: &serde_json::Value, live: &Arc<RwLock<Live>>) {
        let tool = match &params["tool"] {
            serde_json::Value::Null => Some(0),
            serde_json::Value::Number(n) => n.as_i64(),
            serde_json::Value::String(s) => s.trim().parse().ok(),
            _ => None,
        };
        let Some(tool) = tool.filter(|t| (0..=15).contains(t)) else {
            tracing::info!(
                "printer {}: a macro named a tool Rollcall doesn't know: {}",
                self.printer_id,
                params["tool"]
            );
            return;
        };
        let named = match &params["spool"] {
            serde_json::Value::String(s) => s.trim().to_string(),
            serde_json::Value::Number(n) => n.to_string(),
            _ => String::new(),
        };
        // A name is short; anything longer isn't one.
        let named: String = named.chars().take(200).collect();
        let spool = if matches!(named.to_ascii_lowercase().as_str(), "" | "0" | "none") {
            None
        } else {
            match crate::repo::scale::resolve(&self.pool, self.owner, &named).await {
                Ok(id) => Some(id),
                Err(e) => {
                    tracing::info!("printer {}: spool {named:?}: {e}", self.printer_id);
                    live.write().await.message = Some(format!(
                        "A Klipper macro named spool \"{named}\" for tool T{tool}, but no \
                         spool of yours has that label code."
                    ));
                    return;
                }
            }
        };
        match connections::set_slot(&self.pool, self.owner, self.printer_id, tool as i16, spool)
            .await
        {
            Ok(_) => {
                tracing::debug!(
                    "printer {}: a macro put spool {named:?} in tool T{tool}",
                    self.printer_id
                );
                announce_slots(&self.pool, &self.events, self.owner).await
            }
            Err(e) => {
                tracing::info!("printer {}: spool {named:?}: {e}", self.printer_id);
                live.write().await.message = Some(format!(
                    "A Klipper macro named spool \"{named}\" for tool T{tool}, but it \
                     couldn't go there: {e}"
                ));
            }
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
    map: &[usize],
    status: &moonraker::Status,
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
    // Klipper knows the objects of the file it has loaded, the newest
    // job's, and which were excluded; the history doesn't keep them.
    let newest = jobs.first().map(|j| j.job_id.clone());
    if let Some(mark) = mark
        && let Err(e) = connections::set_job(pool, printer_id, mark, true).await
    {
        return Ok(Err(e.to_string()));
    }
    let mut logged = false;
    for job in todo {
        let objects = (newest.as_deref() == Some(job.job_id.as_str())
            && status.filename.as_deref() == Some(job.filename.as_str())
            && !status.objects.is_empty())
        .then_some((status.objects.len(), status.excluded.len()));
        // Remembered after it's logged, not before, so a failure on the way
        // doesn't lose the print. One that still fails after its tries is
        // remembered too: it mustn't hold up the prints after it.
        let result = log_moonraker_job(pool, client, printer_id, owner, job, map, objects).await;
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
    map: &[usize],
    objects: Option<(usize, usize)>,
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
    // On a Snapmaker U1, the toolheads the print's filaments were mapped
    // to. The map can't change during a print and stays until the next.
    let sliced = sliced.map(|s| moonraker::on_toolheads(s, map));
    let Some(sliced) = sliced else {
        return Err(format!(
            "Couldn't find the filament used by \"{name}\". Slice it with OrcaSlicer, \
             PrusaSlicer or SuperSlicer so the G-code says how much it needs."
        ));
    };
    // What it really pushed through, finished or not; objects excluded
    // part way lower its count of objects.
    let (Some(percent), Some(used)) = (job.percent(), job.used(&sliced, objects)) else {
        return Err(format!(
            "\"{name}\" stopped early and Moonraker didn't say how far it got, so it wasn't logged."
        ));
    };
    retried(printer_id, wait, || async {
        log_used_on_tools(
            pool,
            printer_id,
            owner,
            &job.job_id,
            &name,
            &used,
            &sliced,
            job.finished(),
            percent,
        )
        .await
    })
    .await
}
