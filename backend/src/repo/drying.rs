//! Drying sessions: a spool (or several at once) goes to dry at a
//! temperature for a planned time, in one of your dryers when there is
//! one. A session ends by hand or when its time is up; either way the
//! spool leaves the Drying status and "last dried" is set, so the
//! "dry again" reminder counts from there. Every session stays as the
//! spool's drying history.

use super::spools;
use crate::{
    db::{Db, new_id, now, q},
    error::{AppError, AppResult},
    models::{SpoolStatus, SpoolView, UpdateSpool, trim_opt},
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use uuid::Uuid;

/// The most spools one session takes.
const MOST_SPOOLS: usize = 50;
/// The longest a session is planned for: a week.
const MOST_MINUTES: i32 = 7 * 24 * 60;

/// One spool's stay in the dryer.
#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct DryingSession {
    pub id: Uuid,
    pub spool_id: Uuid,
    /// "Bambu Lab PETG HF · Black (A-12)".
    #[sqlx(skip)]
    pub spool_name: String,
    /// The same for the spools that went in together.
    pub batch_id: Uuid,
    pub dryer_id: Option<Uuid>,
    pub dryer_name: Option<String>,
    /// Which slot of the dryer it is in, when it has one.
    pub slot: Option<i32>,
    pub temperature_c: Option<i16>,
    /// How long it was meant to dry; None for until someone ends it.
    pub planned_min: Option<i32>,
    pub started_at: DateTime<Utc>,
    /// None while it's drying.
    pub ended_at: Option<DateTime<Utc>>,
    /// `timer` when the planned time ran out, `hand` when someone ended it.
    pub ended_by: Option<String>,
    pub note: Option<String>,
    /// When the planned time is up. Computed.
    #[sqlx(skip)]
    pub ends_at: Option<DateTime<Utc>>,
    #[serde(skip)]
    pub owner_id: Uuid,
    #[serde(skip)]
    brand_name: String,
    #[serde(skip)]
    product_name: Option<String>,
    #[serde(skip)]
    material_code: String,
    #[serde(skip)]
    color_name: String,
    #[serde(skip)]
    label_code: Option<String>,
}

impl DryingSession {
    fn finish(mut self) -> Self {
        let product = self.product_name.as_deref().unwrap_or(&self.material_code);
        self.spool_name = format!("{} {product} · {}", self.brand_name, self.color_name);
        if let Some(code) = &self.label_code {
            self.spool_name.push_str(&format!(" ({code})"));
        }
        self.ends_at = self
            .planned_min
            .map(|m| self.started_at + chrono::Duration::minutes(m.into()));
        self
    }

    /// "4 h at 55°C", "45 min", or nothing when neither was given.
    pub fn plan(&self) -> Option<String> {
        let time = self.planned_min.map(minutes);
        let temp = self.temperature_c.map(|t| format!("{t}°C"));
        match (time, temp) {
            (Some(time), Some(temp)) => Some(format!("{time} at {temp}")),
            (Some(time), None) => Some(time),
            (None, Some(temp)) => Some(format!("at {temp}")),
            (None, None) => None,
        }
    }
}

/// "4 h", "4 h 30 min", "45 min".
pub fn minutes(min: i32) -> String {
    match (min / 60, min % 60) {
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m} min"),
    }
}

/// `POST /api/drying`.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct StartDrying {
    pub spool_ids: Vec<Uuid>,
    /// Left out, each spool's filament says (or its material).
    #[serde(default)]
    pub temperature_c: Option<i16>,
    /// Left out, each spool's filament says (or its material); a spool
    /// whose filament has no drying time dries until someone ends it.
    #[serde(default)]
    pub planned_min: Option<i32>,
    /// One of your dryers.
    #[serde(default)]
    pub dryer_id: Option<Uuid>,
    #[serde(default)]
    pub note: Option<String>,
}

/// What a spool's filament says about drying it.
#[derive(Debug, Clone, Copy, Default, Serialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct Suggested {
    pub temperature_c: Option<i16>,
    pub planned_min: Option<i32>,
}

/// `GET /api/spools/{id}/drying`.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct SpoolDrying {
    /// Newest first; the first is the one running, if one is.
    pub sessions: Vec<DryingSession>,
    pub suggested: Suggested,
}

const SELECT: &str = r#"
    SELECT d.id, d.spool_id, d.batch_id, d.dryer_id, coalesce(dr.name, d.dryer_name) AS dryer_name,
           d.slot, d.temperature_c, d.planned_min, d.started_at, d.ended_at, d.ended_by, d.note,
           s.owner_id, b.name AS brand_name, f.product_name, m.code AS material_code,
           f.color_name, s.label_code
    FROM drying_sessions d
    JOIN spools s ON s.id = d.spool_id
    JOIN filaments f ON f.id = s.filament_id
    JOIN brands b ON b.id = f.brand_id
    JOIN materials m ON m.id = f.material_id
    LEFT JOIN dryers dr ON dr.id = d.dryer_id
"#;

async fn fetch(pool: &Db, id: Uuid) -> AppResult<DryingSession> {
    let s: DryingSession = pool
        .opt(q(format!("{SELECT} WHERE d.id = $1")).bind(id))
        .await?
        .ok_or(AppError::NotFound("drying session"))?;
    Ok(s.finish())
}

/// A session whose spool left the Drying status some other way (its
/// status was changed, it was used up) is over.
pub(super) async fn close_stale(pool: &Db) -> AppResult<()> {
    pool.run(
        q(r#"
        UPDATE drying_sessions SET ended_at = $1, ended_by = 'hand'
        WHERE ended_at IS NULL
          AND spool_id IN (SELECT id FROM spools WHERE status <> 'drying')
        "#)
        .bind(now()),
    )
    .await?;
    Ok(())
}

async fn suggested(pool: &Db, spool_id: Uuid) -> AppResult<Suggested> {
    Ok(pool
        .opt(
            q(r#"
        SELECT coalesce(f.drying_temp_c, m.default_drying_temp_c) AS temperature_c,
               coalesce(f.drying_time_min, m.default_drying_time_min) AS planned_min
        FROM spools s
        JOIN filaments f ON f.id = s.filament_id
        JOIN materials m ON m.id = f.material_id
        WHERE s.id = $1
        "#)
            .bind(spool_id),
        )
        .await?
        .unwrap_or_default())
}

/// A spool's drying history, and what its filament says about drying.
pub async fn for_spool(pool: &Db, me: Uuid, spool_id: Uuid) -> AppResult<SpoolDrying> {
    spools::access(pool, me, spool_id).await?;
    close_stale(pool).await?;
    let sessions: Vec<DryingSession> = pool
        .all(
            q(format!(
                "{SELECT} WHERE d.spool_id = $1 ORDER BY d.started_at DESC, d.id DESC LIMIT 200"
            ))
            .bind(spool_id),
        )
        .await?;
    Ok(SpoolDrying {
        sessions: sessions.into_iter().map(DryingSession::finish).collect(),
        suggested: suggested(pool, spool_id).await?,
    })
}

/// Your spools that are drying now, the soonest done first.
pub async fn running(pool: &Db, me: Uuid) -> AppResult<Vec<DryingSession>> {
    close_stale(pool).await?;
    let sessions: Vec<DryingSession> = pool
        .all(
            q(format!(
                "{SELECT} WHERE s.owner_id = $1 AND d.ended_at IS NULL ORDER BY d.started_at, d.id"
            ))
            .bind(me),
        )
        .await?;
    let mut sessions: Vec<DryingSession> =
        sessions.into_iter().map(DryingSession::finish).collect();
    sessions.sort_by_key(|s| (s.ends_at.is_none(), s.ends_at, s.started_at));
    Ok(sessions)
}

/// The sessions running in a dryer, by slot. Not filtered by who owns the
/// spool: a spool shared with you can be drying in your dryer.
pub async fn running_in(pool: &Db, dryer_id: Uuid) -> AppResult<Vec<DryingSession>> {
    close_stale(pool).await?;
    let sessions: Vec<DryingSession> = pool
        .all(
            q(format!(
                "{SELECT} WHERE d.dryer_id = $1 AND d.ended_at IS NULL ORDER BY d.slot, d.id"
            ))
            .bind(dryer_id),
        )
        .await?;
    Ok(sessions.into_iter().map(DryingSession::finish).collect())
}

/// The spool ids of an account that have a session running.
pub async fn running_spools(pool: &Db, owner: Uuid) -> AppResult<HashSet<Uuid>> {
    let ids: Vec<Uuid> = pool
        .column(
            q(r#"
        SELECT d.spool_id FROM drying_sessions d
        JOIN spools s ON s.id = d.spool_id
        WHERE s.owner_id = $1 AND d.ended_at IS NULL
        "#)
            .bind(owner),
        )
        .await?;
    Ok(ids.into_iter().collect())
}

/// An account's sessions whose planned time ran out since `since`.
pub async fn timed_out(
    pool: &Db,
    owner: Uuid,
    since: DateTime<Utc>,
) -> AppResult<Vec<DryingSession>> {
    let sessions: Vec<DryingSession> = pool
        .all(
            q(format!(
                "{SELECT} WHERE s.owner_id = $1 AND d.ended_by = 'timer' AND d.ended_at >= $2 \
                 ORDER BY d.ended_at, d.id"
            ))
            .bind(owner)
            .bind(since),
        )
        .await?;
    Ok(sessions.into_iter().map(DryingSession::finish).collect())
}

/// The spool as it is, set to `status`.
fn with_status(s: &SpoolView, status: SpoolStatus) -> UpdateSpool {
    UpdateSpool {
        status,
        ..spools::as_update(s)
    }
}

/// Starts drying the spools. Each goes to the Drying status (one of a
/// sealed entry of several is taken out into its own entry, as opening it
/// does). Returns the sessions, and each spool before and after for the
/// activity feed.
pub async fn start(
    pool: &Db,
    me: Uuid,
    input: StartDrying,
) -> AppResult<(Vec<DryingSession>, Vec<(SpoolView, SpoolView)>)> {
    // Each spool once, in the order given.
    let mut seen = HashSet::new();
    let ids: Vec<Uuid> = input
        .spool_ids
        .iter()
        .copied()
        .filter(|id| seen.insert(*id))
        .collect();
    if ids.is_empty() {
        return Err(AppError::BadRequest("Pick the spools to dry.".into()));
    }
    if ids.len() > MOST_SPOOLS {
        return Err(AppError::BadRequest(format!(
            "A drying session takes at most {MOST_SPOOLS} spools."
        )));
    }
    if input
        .temperature_c
        .is_some_and(|t| !(20..=150).contains(&t))
    {
        return Err(AppError::BadRequest(
            "The drying temperature is between 20 and 150°C.".into(),
        ));
    }
    if input
        .planned_min
        .is_some_and(|m| !(1..=MOST_MINUTES).contains(&m))
    {
        return Err(AppError::BadRequest(
            "The drying time is between a minute and a week.".into(),
        ));
    }
    // The dryer's name goes into each session, so the history still says
    // it after the dryer is gone.
    let dryer_name: Option<String> = match input.dryer_id {
        Some(dryer) => Some(
            pool.scalar_opt(
                q("SELECT name FROM dryers WHERE id = $1 AND owner_id = $2")
                    .bind(dryer)
                    .bind(me),
            )
            .await?
            .ok_or(AppError::NotFound("dryer"))?,
        ),
        None => None,
    };
    close_stale(pool).await?;
    // Everything is checked before the first spool changes.
    let mut views = Vec::with_capacity(ids.len());
    for id in &ids {
        spools::require_edit(pool, me, *id).await?;
        let view = spools::get_spool(pool, me, *id).await?;
        if matches!(view.status, SpoolStatus::Empty | SpoolStatus::Archived) {
            return Err(AppError::BadRequest(format!(
                "{} is used up or archived, so there is nothing to dry.",
                super::activity::spool_name(&view)
            )));
        }
        let drying: bool = pool
            .scalar(
                q("SELECT EXISTS (SELECT 1 FROM drying_sessions \
                   WHERE spool_id = $1 AND ended_at IS NULL)")
                .bind(*id),
            )
            .await?;
        if drying {
            return Err(AppError::Conflict(format!(
                "{} is drying already. End that session first.",
                super::activity::spool_name(&view)
            )));
        }
        views.push(view);
    }
    let batch = new_id();
    let note = trim_opt(input.note);
    let at = now();
    let mut sessions = Vec::with_capacity(views.len());
    let mut changed = Vec::new();
    for before in views {
        let after = if before.status == SpoolStatus::Drying {
            before.clone()
        } else {
            let update = with_status(&before, SpoolStatus::Drying);
            spools::update_spool(pool, me, before.id, update).await?
        };
        let hint = suggested(pool, after.id).await?;
        let id = new_id();
        pool.run(
            q(r#"
            INSERT INTO drying_sessions
                (id, spool_id, batch_id, dryer_id, dryer_name, temperature_c, planned_min,
                 started_at, note, created_at)
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $8)
            "#)
            .bind(id)
            .bind(after.id)
            .bind(batch)
            .bind(input.dryer_id)
            .bind(dryer_name.as_deref())
            .bind(input.temperature_c.or(hint.temperature_c))
            .bind(input.planned_min.or(hint.planned_min))
            .bind(at)
            .bind(note.clone()),
        )
        .await?;
        sessions.push(fetch(pool, id).await?);
        if before.status != after.status || before.id != after.id {
            changed.push((before, after));
        }
    }
    Ok((sessions, changed))
}

/// Ends a session at `at`: the spool goes back to Active with that as its
/// "last dried". Returns None when someone else ended it first.
async fn end_at(
    pool: &Db,
    actor: Uuid,
    session: &DryingSession,
    at: DateTime<Utc>,
    by: &str,
) -> AppResult<Option<(SpoolView, SpoolView)>> {
    let n = pool
        .run(
            q("UPDATE drying_sessions SET ended_at = $2, ended_by = $3 \
               WHERE id = $1 AND ended_at IS NULL")
            .bind(session.id)
            .bind(at)
            .bind(by),
        )
        .await?;
    if n == 0 {
        return Ok(None);
    }
    let before = spools::get_spool(pool, actor, session.spool_id).await?;
    if before.status != SpoolStatus::Drying {
        return Ok(None);
    }
    let update = UpdateSpool {
        last_dried_at: Some(at),
        ..with_status(&before, SpoolStatus::Active)
    };
    let after = spools::update_spool(pool, actor, before.id, update).await?;
    Ok(Some((before, after)))
}

/// Ends a running session by hand. Ending one that is over changes nothing.
pub async fn end(
    pool: &Db,
    me: Uuid,
    id: Uuid,
) -> AppResult<(DryingSession, Option<(SpoolView, SpoolView)>)> {
    let session = fetch(pool, id).await?;
    spools::require_edit(pool, me, session.spool_id).await?;
    let changed = if session.ended_at.is_none() {
        end_at(pool, me, &session, now(), "hand").await?
    } else {
        None
    };
    Ok((fetch(pool, id).await?, changed))
}

/// Takes a finished session out of the history.
pub async fn delete(pool: &Db, me: Uuid, id: Uuid) -> AppResult<()> {
    let session = fetch(pool, id).await?;
    spools::require_edit(pool, me, session.spool_id).await?;
    if session.ended_at.is_none() {
        return Err(AppError::Conflict(
            "It's still drying. End the session first.".into(),
        ));
    }
    pool.run(q("DELETE FROM drying_sessions WHERE id = $1").bind(id))
        .await?;
    Ok(())
}

/// Ends every session, of any account, whose planned time is up, at the
/// moment it was up. Returns each with its spool before and after.
pub async fn finish_due(pool: &Db) -> AppResult<Vec<(DryingSession, SpoolView, SpoolView)>> {
    close_stale(pool).await?;
    let open: Vec<DryingSession> = pool
        .all(q(format!(
            "{SELECT} WHERE d.ended_at IS NULL AND d.planned_min IS NOT NULL"
        )))
        .await?;
    let at = now();
    let mut done = Vec::new();
    for session in open.into_iter().map(DryingSession::finish) {
        let Some(ends) = session.ends_at.filter(|t| *t <= at) else {
            continue;
        };
        match end_at(pool, session.owner_id, &session, ends, "timer").await {
            Ok(Some((before, after))) => done.push((fetch(pool, session.id).await?, before, after)),
            Ok(None) => {}
            Err(e) => tracing::warn!("drying session {}: {e}", session.id),
        }
    }
    Ok(done)
}

/// How often running sessions are checked for their time being up.
const CHECK_EVERY: std::time::Duration = std::time::Duration::from_secs(30);

/// Ends sessions when their time is up, for as long as the server runs,
/// and tells open pages (and the notifications) that the spools changed.
pub fn spawn(pool: Db, events: &crate::events::Events) {
    let tell = events.clone();
    events.spawn(async move {
        let mut tick = tokio::time::interval(CHECK_EVERY);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            match finish_due(&pool).await {
                Ok(done) => {
                    let mut owners: Vec<Uuid> = Vec::new();
                    for (session, _, after) in &done {
                        let detail = match session.plan() {
                            Some(plan) => format!("Finished drying: {plan}"),
                            None => "Finished drying".to_string(),
                        };
                        super::activity::spool(
                            &pool,
                            None,
                            after,
                            super::activity::Action::Changed,
                            Some(detail),
                        )
                        .await;
                        if !owners.contains(&session.owner_id) {
                            owners.push(session.owner_id);
                        }
                    }
                    if !owners.is_empty() {
                        tell.send(crate::events::Change {
                            topic: "spools".into(),
                            client: None,
                            users: owners,
                        });
                    }
                }
                Err(e) => tracing::warn!("drying sessions: {e}"),
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_read_as_hours_and_minutes() {
        assert_eq!(minutes(45), "45 min");
        assert_eq!(minutes(240), "4 h");
        assert_eq!(minutes(270), "4 h 30 min");
    }
}
