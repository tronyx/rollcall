//! Background jobs: work that takes longer than a request should wait for.
//! A request starts one and gets it back at once (`202 Accepted`); the page
//! follows it through `GET /api/jobs/{id}` and the `jobs` live update.
//!
//! There is no queue and no other service: a job is a task of this server.
//! Its row in `jobs` says how far it is and how it ended, so the answer is
//! still there after the page is reloaded, and a job that was running when
//! Rollcall stopped shows as `interrupted` afterwards. An account runs one
//! job of a kind at a time.

use crate::{
    db::Db,
    error::{AppError, AppResult},
    events::{Change, Events},
    repo::jobs::{self as repo, Job},
};
use serde_json::Value;
use std::{
    collections::HashMap,
    sync::{
        Arc, LazyLock, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use uuid::Uuid;

/// Reading the model library folder.
pub const LIBRARY_SCAN: &str = "library_scan";
/// Making a backup, checking it and copying it to the remote storage.
pub const BACKUP: &str = "backup";
/// Checking that a backup can be restored.
pub const BACKUP_CHECK: &str = "backup_check";

/// Why a job that was running when Rollcall stopped didn't finish.
pub const INTERRUPTED: &str = "Rollcall stopped while this was running. Start it again.";
const CANCELLED: &str = "Cancelled.";

/// How often a running job's progress is written down and announced.
const FLUSH: Duration = Duration::from_millis(400);

#[derive(Default, Clone)]
struct Shown {
    done: u64,
    total: u64,
    message: Option<String>,
}

struct Live {
    owner: Uuid,
    kind: &'static str,
    shown: Mutex<Shown>,
    dirty: AtomicBool,
    cancel: AtomicBool,
}

/// The jobs running in this server, by id.
static RUNNING: LazyLock<Mutex<HashMap<Uuid, Arc<Live>>>> = LazyLock::new(Default::default);

fn running() -> std::sync::MutexGuard<'static, HashMap<Uuid, Arc<Live>>> {
    RUNNING.lock().unwrap_or_else(|e| e.into_inner())
}

/// What a job's work is handed to say how far it is and to hear that it
/// was cancelled. Cheap to clone, and usable from a blocking thread. The
/// same work runs outside a job (the backup schedule, the command line)
/// with [`Progress::none`], which keeps nothing and is never cancelled.
#[derive(Clone, Default)]
pub struct Progress(Option<Arc<Live>>);

impl Progress {
    /// For work that isn't a job.
    pub fn none() -> Self {
        Self(None)
    }

    fn update(&self, change: impl FnOnce(&mut Shown)) {
        if let Some(live) = &self.0 {
            change(&mut live.shown.lock().unwrap_or_else(|e| e.into_inner()));
            live.dirty.store(true, Ordering::Release);
        }
    }

    /// `done` of `total` steps (files, bytes, tables) are behind it.
    pub fn at(&self, done: u64, total: u64) {
        self.update(|s| {
            s.done = done;
            s.total = total;
        });
    }

    /// What it's doing now, for the page.
    pub fn say(&self, message: impl Into<String>) {
        let message = message.into();
        self.update(|s| s.message = Some(message));
    }

    /// A new phase: its message, with the count back at nothing of `total`.
    pub fn phase(&self, message: impl Into<String>, total: u64) {
        let message = message.into();
        self.update(|s| {
            s.message = Some(message);
            s.done = 0;
            s.total = total;
        });
    }

    /// Whether someone asked for the job to stop.
    pub fn cancelled(&self) -> bool {
        self.0
            .as_ref()
            .is_some_and(|l| l.cancel.load(Ordering::Acquire))
    }

    /// Stops the work here if the job was cancelled. Call it where stopping
    /// is safe: between two files, never in the middle of a change.
    pub fn check(&self) -> AppResult<()> {
        if self.cancelled() {
            return Err(AppError::Conflict(CANCELLED.into()));
        }
        Ok(())
    }
}

/// Starts `work` as a job of `kind` for `owner` and returns the job, which
/// is running by then. `touches` are the live-update topics its end is
/// announced under besides `jobs` (what it changed, like `models`). A
/// second job of the same kind for the same account is refused while the
/// first runs.
///
/// The work is dropped where it waits when the server shuts down, so it
/// must be safe to cut off between two awaits; the job then ends as
/// `interrupted`.
pub async fn start<F, Fut>(
    pool: &Db,
    events: &Events,
    owner: Uuid,
    kind: &'static str,
    touches: &'static [&'static str],
    work: F,
) -> AppResult<Job>
where
    F: FnOnce(Progress) -> Fut + Send + 'static,
    Fut: Future<Output = AppResult<Value>> + Send + 'static,
{
    let id = crate::db::new_id();
    let live = Arc::new(Live {
        owner,
        kind,
        shown: Mutex::default(),
        dirty: AtomicBool::new(false),
        cancel: AtomicBool::new(false),
    });
    {
        let mut running = running();
        if running.values().any(|l| l.owner == owner && l.kind == kind) {
            return Err(AppError::Conflict(format!(
                "{} is already running. Wait for it to finish.",
                title(kind)
            )));
        }
        running.insert(id, live.clone());
    }
    let job = match repo::insert(pool, id, owner, kind).await {
        Ok(job) => job,
        Err(e) => {
            running().remove(&id);
            return Err(e);
        }
    };
    let (pool, events) = (pool.clone(), events.clone());
    tokio::spawn(async move {
        run(&pool, &events, id, &live, work).await;
        let mut topics = vec!["jobs"];
        topics.extend(touches);
        announce(&pool, &events, owner, &topics).await;
    });
    Ok(job)
}

/// A kind of job, as a sentence starts with it.
fn title(kind: &str) -> &'static str {
    match kind {
        LIBRARY_SCAN => "A library scan",
        BACKUP => "A backup",
        BACKUP_CHECK => "A backup check",
        _ => "This",
    }
}

async fn run<F, Fut>(pool: &Db, events: &Events, id: Uuid, live: &Arc<Live>, work: F)
where
    F: FnOnce(Progress) -> Fut + Send + 'static,
    Fut: Future<Output = AppResult<Value>> + Send + 'static,
{
    // A task of its own, so work that panics ends the job as failed
    // instead of leaving it running for good.
    let mut work = tokio::spawn(work(Progress(Some(live.clone()))));
    let closed = events.closed();
    tokio::pin!(closed);
    let mut tick = tokio::time::interval(FLUSH);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let outcome = loop {
        tokio::select! {
            ended = &mut work => break Some(ended),
            _ = &mut closed => {
                work.abort();
                break None;
            }
            _ = tick.tick() => {
                if live.dirty.swap(false, Ordering::AcqRel) {
                    flush(pool, id, live).await;
                    announce(pool, events, live.owner, &["jobs"]).await;
                }
            }
        }
    };
    flush(pool, id, live).await;
    let (state, result, error) = match outcome {
        None => ("interrupted", None, Some(INTERRUPTED.to_string())),
        Some(Ok(Ok(result))) => ("done", Some(result), None),
        Some(Ok(Err(_))) if live.cancel.load(Ordering::Acquire) => {
            ("cancelled", None, Some(CANCELLED.to_string()))
        }
        Some(Ok(Err(e))) => ("failed", None, Some(why(live.kind, e))),
        Some(Err(e)) => {
            tracing::error!(
                kind = live.kind,
                "a background job stopped unexpectedly: {e}"
            );
            (
                "failed",
                None,
                Some("Something went wrong on the server. Its log has the details.".to_string()),
            )
        }
    };
    // The work is over, so the next of its kind may start. Before the end
    // is written down, not after: whoever reads that it ended can start
    // another straight away.
    running().remove(&id);
    if let Err(e) = repo::finish(pool, id, state, result.as_ref(), error.as_deref()).await {
        tracing::error!(
            kind = live.kind,
            "could not note how a background job ended: {e}"
        );
    }
}

/// Why a job failed, for the page. Every kind of job is an admin's, so
/// the reason is given whole (a full disk, a folder that can't be read),
/// as the backup schedule's is.
fn why(kind: &str, e: AppError) -> String {
    match e {
        AppError::Internal(e) => {
            tracing::error!(kind, "a background job failed: {e:#}");
            format!("{e:#}")
        }
        AppError::Database(e) => {
            tracing::error!(kind, "a background job failed: {e}");
            "The database refused it. The server's log has the details.".into()
        }
        e => e.to_string(),
    }
}

async fn flush(pool: &Db, id: Uuid, live: &Live) {
    let shown = live.shown.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let n = |v: u64| i64::try_from(v).unwrap_or(i64::MAX);
    if let Err(e) = repo::progress(
        pool,
        id,
        n(shown.done),
        n(shown.total),
        shown.message.as_deref(),
    )
    .await
    {
        tracing::warn!("could not note a background job's progress: {e}");
    }
}

/// Tells the job's account, the accounts that see what it changes, and
/// the admins.
async fn announce(pool: &Db, events: &Events, owner: Uuid, topics: &[&str]) {
    let mut users = crate::events::audience(pool, owner)
        .await
        .unwrap_or_else(|_| vec![owner]);
    users.extend(repo::admins(pool).await.unwrap_or_default());
    users.sort();
    users.dedup();
    for topic in topics {
        events.send(Change {
            topic: (*topic).into(),
            client: None,
            users: users.clone(),
        });
    }
}

/// Asks a running job to stop. It stops at the next place that is safe
/// (see [`Progress::check`]) and ends as `cancelled`; work that has no such
/// place runs to its end. False when the job isn't running here.
pub fn cancel(id: Uuid) -> bool {
    match running().get(&id) {
        Some(live) => {
            live.cancel.store(true, Ordering::Release);
            true
        }
        None => false,
    }
}

/// At startup: the jobs that were running when Rollcall stopped didn't
/// finish, and say so.
pub async fn recover(pool: &Db) {
    match repo::interrupt_all(pool).await {
        Ok(0) => {}
        Ok(n) => tracing::info!("{n} background jobs were cut off when Rollcall stopped"),
        Err(e) => tracing::warn!("could not look for unfinished background jobs: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_outside_a_job_keeps_nothing() {
        let p = Progress::none();
        p.phase("Reading", 10);
        p.at(3, 10);
        p.say("Still reading");
        assert!(!p.cancelled());
        assert!(p.check().is_ok());
    }

    #[test]
    fn a_cancelled_job_stops_at_the_next_check() {
        let live = Arc::new(Live {
            owner: Uuid::nil(),
            kind: LIBRARY_SCAN,
            shown: Mutex::default(),
            dirty: AtomicBool::new(false),
            cancel: AtomicBool::new(false),
        });
        let p = Progress(Some(live.clone()));
        p.phase("Reading", 4);
        p.at(2, 4);
        assert!(live.dirty.load(Ordering::Acquire));
        let shown = live.shown.lock().unwrap().clone();
        assert_eq!((shown.done, shown.total), (2, 4));
        assert_eq!(shown.message.as_deref(), Some("Reading"));
        assert!(p.check().is_ok());
        live.cancel.store(true, Ordering::Release);
        assert!(matches!(p.check(), Err(AppError::Conflict(_))));
    }
}
