//! Following a printer through OctoPrint: the job is polled, a print that
//! starts is remembered, and one that ends is logged with the grams worked
//! out from OctoPrint's analysis of the file. A print it can't work out
//! (no analysis, or no spool on the tool to take the density from) is
//! logged without grams, to be entered on the Prints page.

use super::{
    dial::Dial,
    http,
    log::{announce, job_done, log_on_tools, retried},
    octoprint::{self, ToolUse},
    supervisor::{Link, supervise},
};
use crate::{
    db::Db,
    events::Events,
    gcode::{SlicedPrint, SlotUsage},
    models::{LinkState, Live},
    repo::{connections, connections::Stored, prints},
};
use rust_decimal::Decimal;
use std::{convert::Infallible, sync::Arc, time::Duration};
use tokio::sync::RwLock;
use uuid::Uuid;

/// `dial`: how the printer's connections are opened. Directly, that is as
/// far as the owner may connect: short of an admin's reach, every
/// connection checks where it goes. Through a helper, all of them are the
/// helper's.
pub(super) async fn run(
    pool: Db,
    events: Events,
    row: Stored,
    live: Arc<RwLock<Live>>,
    dial: Dial,
) {
    let target = octoprint::Target {
        base: http::base_url(&row.host, None),
        api_key: row.secret.clone().unwrap_or_default(),
        every: Duration::from_secs(5),
        dial,
    };
    let client = octoprint::Client::new(target.clone());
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

/// A plain reason OctoPrint can't be followed.
fn reason(host: &str, e: &http::Error) -> String {
    match e {
        http::Error::Denied => "OctoPrint refused the API key. Make one for Rollcall in \
                                OctoPrint's settings, under Application Keys, and save it here."
            .into(),
        http::Error::Missing => format!(
            "{host} answers, but not like OctoPrint. Check the address and the port \
             (OctoPrint by itself listens on port 5000)."
        ),
        http::Error::Unreachable(_) => format!(
            "Can't reach OctoPrint at {host}. Check that it's running and that the address \
             and port are right (OctoPrint by itself listens on port 5000)."
        ),
        http::Error::Other(e) => format!("Lost the connection to OctoPrint: {e}"),
        http::Error::Helper { shown } => (*shown).into(),
    }
}

/// Follows a printer through OctoPrint until the task is stopped. Public
/// for tests, which point it at a simulated OctoPrint.
#[doc(hidden)]
pub async fn follow(
    pool: Db,
    events: Events,
    printer_id: Uuid,
    owner: Uuid,
    target: octoprint::Target,
    live: Arc<RwLock<Live>>,
) {
    let client = octoprint::Client::new(target.clone());
    follow_with(pool, events, printer_id, owner, client, target, live).await
}

async fn follow_with(
    pool: Db,
    events: Events,
    printer_id: Uuid,
    owner: Uuid,
    client: octoprint::Client,
    target: octoprint::Target,
    live: Arc<RwLock<Live>>,
) {
    let link = OctoPrint {
        pool,
        events,
        printer_id,
        owner,
        client,
        target,
        current: None,
    };
    supervise(printer_id, live, link).await
}

/// The print Rollcall saw start and follows.
#[derive(Debug, Clone)]
struct Running {
    /// The job as Rollcall remembers it: the file and when it was seen
    /// starting, since OctoPrint numbers no jobs.
    key: String,
    path: String,
    /// The furthest it got, in percent.
    best: f64,
    filament: Vec<ToolUse>,
}

struct OctoPrint {
    pool: Db,
    events: Events,
    printer_id: Uuid,
    owner: Uuid,
    client: octoprint::Client,
    target: octoprint::Target,
    /// Kept across reconnects, so a print isn't lost with the connection.
    current: Option<Running>,
}

/// A completion this much lower than the furthest seen is the same file
/// printing again, not the same print.
const STARTED_OVER: f64 = 50.0;

impl Link for OctoPrint {
    type Error = http::Error;

    fn address(&self) -> &str {
        &self.target.base
    }

    fn reason(&self, e: &http::Error) -> String {
        reason(&self.target.base, e)
    }

    async fn session(&mut self, live: &Arc<RwLock<Live>>) -> Result<Infallible, http::Error> {
        let (pool, events, client) = (&self.pool, &self.events, &self.client);
        let (printer_id, owner) = (self.printer_id, self.owner);
        let current = &mut self.current;
        let tools = client.tools().await?;
        live.write().await.message = None;
        // A job Rollcall saw start before it restarted, still to log.
        if current.is_none()
            && let Ok((Some(key), false)) = connections::job(pool, printer_id).await
        {
            let job = client.job().await?;
            if let Some(path) = job.path.clone()
                && key.starts_with(&format!("{path}@"))
            {
                *current = Some(Running {
                    key,
                    path,
                    best: job.completion.unwrap_or(0.0),
                    filament: job.filament,
                });
            }
        }
        loop {
            let job = client.job().await?;
            let printer = client.printer_state().await?;
            let mut ended = None;
            if job.busy() {
                let path = job.path.clone().unwrap_or_default();
                let same = current.as_ref().is_some_and(|c| {
                    c.path == path && job.completion.is_none_or(|p| p + STARTED_OVER >= c.best)
                });
                if !same {
                    // A new print, so the last one ended unseen.
                    ended = current.take().map(|c| {
                        let done = c.best >= 99.5;
                        (c, done)
                    });
                    let key = format!("{path}@{}", chrono::Utc::now().timestamp());
                    if let Err(e) = connections::set_job(pool, printer_id, &key, false).await {
                        tracing::warn!("printer {printer_id}: {e}");
                    }
                    // The slice it prints, kept from a new slice of the same
                    // name until the job ends.
                    let name = octoprint::name_of(&path);
                    if let Err(e) =
                        prints::mark_printing(pool, owner, printer_id, &name, None, true).await
                    {
                        tracing::warn!("printer {printer_id}: {e}");
                    }
                    *current = Some(Running {
                        key,
                        path,
                        best: 0.0,
                        filament: Vec::new(),
                    });
                }
                if let Some(c) = current.as_mut() {
                    c.best = c.best.max(job.completion.unwrap_or(0.0));
                    // The analysis can come a moment after the print starts.
                    if !job.filament.is_empty() {
                        c.filament = job.filament.clone();
                    }
                }
            } else if let Some(prev) = current.take() {
                let same = job.path.as_deref() == Some(prev.path.as_str());
                let done = !job.failed()
                    && (prev.best >= 99.5 || (same && job.completion.is_some_and(|p| p >= 99.5)));
                ended = Some((prev, done));
            }
            {
                let mut l = live.write().await;
                l.state = LinkState::Online;
                octoprint::live(
                    &mut l,
                    &job,
                    printer.as_deref(),
                    http::tool_trays(tools, None),
                );
                l.last_seen_at = Some(chrono::Utc::now());
            }
            if let Some((prev, done)) = ended {
                tracing::debug!(
                    "printer {printer_id}: {:?} ended; finished {done}, got to {:.0}%",
                    prev.path,
                    prev.best
                );
                match end_job(pool, client, printer_id, owner, tools, &prev, done).await {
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

/// Logs a job that ended, once: the job is marked as logged after it was,
/// or after its tries.
async fn end_job(
    pool: &Db,
    client: &octoprint::Client,
    printer_id: Uuid,
    owner: Uuid,
    tools: usize,
    prev: &Running,
    done: bool,
) -> Result<bool, String> {
    let wait = client.every();
    let (stored, logged) = retried(printer_id, wait, || async {
        connections::job(pool, printer_id)
            .await
            .map_err(|e| e.to_string())
    })
    .await?;
    // Only a print Rollcall saw start, and only once.
    if stored.as_deref() != Some(prev.key.as_str()) || logged {
        return Ok(false);
    }
    let result = retried(printer_id, wait, || async {
        log_job(pool, printer_id, owner, tools, prev, done).await
    })
    .await;
    job_done(pool, printer_id, &prev.key).await;
    result
}

/// What a person calls a tool, as on the printer's card.
fn tool_label(tools: usize, tool: i16) -> String {
    if tools <= 1 && tool == 0 {
        "Extruder".into()
    } else {
        format!("Tool T{tool}")
    }
}

/// The part of `end_job` that writes the print.
async fn log_job(
    pool: &Db,
    printer_id: Uuid,
    owner: Uuid,
    tools: usize,
    prev: &Running,
    done: bool,
) -> Result<bool, String> {
    let percent = if done {
        100
    } else {
        octoprint::percent(prev.best)
    };
    if percent == 0 {
        // Cancelled before it laid anything down.
        return Ok(false);
    }
    let name = octoprint::name_of(&prev.path);
    let on_tools = connections::slot_filaments(pool, printer_id)
        .await
        .map_err(|e| e.to_string())?;
    // The grams of each tool the print used, where they can be worked out.
    let worked: Vec<(i16, Option<Decimal>)> = prev
        .filament
        .iter()
        .map(|u| {
            let grams = on_tools
                .iter()
                .find(|f| f.slot == u.tool)
                .and_then(|f| octoprint::grams(u, f.diameter_mm, f.density_g_cm3));
            (u.tool, grams)
        })
        .collect();
    if !worked.is_empty() && worked.iter().all(|(_, g)| g.is_some()) {
        let sliced = SlicedPrint {
            slots: worked
                .iter()
                .map(|(tool, grams)| SlotUsage {
                    slot: tool + 1,
                    grams: grams.unwrap_or_default(),
                    profile: None,
                    filament_type: None,
                    color_hex: None,
                })
                .collect(),
            ..Default::default()
        };
        return log_on_tools(
            pool, printer_id, owner, &prev.key, &name, &sliced, done, percent,
        )
        .await;
    }
    // No analysis, or a tool with no spool to take the density from: the
    // print waits for its grams, with what could be worked out suggested.
    let share = Decimal::from(percent) / Decimal::ONE_HUNDRED;
    let used: Vec<(i16, Option<Decimal>)> = if worked.is_empty() {
        vec![(0, None)]
    } else {
        worked
    };
    let trays: Vec<prints::UsedTray> = used
        .into_iter()
        .map(|(tool, grams)| prints::UsedTray {
            spool_id: on_tools.iter().find(|f| f.slot == tool).map(|f| f.spool_id),
            filament_type: None,
            color_hex: None,
            printer_slot: Some(tool),
            label: Some(tool_label(tools, tool)),
            estimated_grams: grams.map(|g| (g * share).round_dp(2)),
        })
        .collect();
    let name = if name.is_empty() {
        "Untitled print".to_string()
    } else {
        name
    };
    let title = if done {
        name
    } else {
        format!("{name} (stopped at {percent}%)")
    };
    let made = prints::create_needing_grams(
        pool,
        owner,
        printer_id,
        &prev.key,
        &title,
        &trays,
        done,
        (&[], 100),
    )
    .await
    .map_err(|e| e.to_string())?;
    if made.is_some() {
        tracing::info!(
            "printer {printer_id}: {title:?} logged without grams (OctoPrint had no usable \
             analysis); it waits for them"
        );
    }
    Ok(made.is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tools_are_named_as_on_the_card() {
        assert_eq!(tool_label(1, 0), "Extruder");
        assert_eq!(tool_label(2, 0), "Tool T0");
        assert_eq!(tool_label(1, 1), "Tool T1");
    }
}
