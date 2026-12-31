//! Drying sessions: a spool (or several at once) goes to dry at a
//! temperature for a planned time, in one of your dryers when there is
//! one. A session ends by hand or when its time is up; either way the
//! spool leaves the Drying status and "last dried" is set, so the
//! "dry again" reminder counts from there. It also ends, as `other`, when
//! the spool's status is changed some other way (that change sets "last
//! dried" itself, when it leaves Drying). Every session stays as the
//! spool's drying history. A spool that goes to Drying some other way (an
//! edit, the API, a spreadsheet, a restored backup) gets a session too, in
//! no dryer, for as long and as hot as its filament says, so every drying
//! spool has one.

use super::{dryers, spools};
use crate::{
    db::{Db, Tx, new_id, now, q},
    error::{AppError, AppResult},
    models::{
        ExtraColors, Finish, MultiColor, SpoolStatus, SpoolView, UpdateSpool, color_list, trim_opt,
    },
};
use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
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
    /// `timer` when the planned time ran out, `hand` when someone ended it,
    /// `other` when the spool's status was changed some other way.
    pub ended_by: Option<String>,
    pub note: Option<String>,
    /// When the planned time is up. Computed.
    #[sqlx(skip)]
    pub ends_at: Option<DateTime<Utc>>,
    #[serde(skip)]
    pub owner_id: Uuid,
    /// Who owns the dryer it is in.
    #[serde(skip)]
    pub dryer_owner_id: Option<Uuid>,
    #[serde(skip)]
    brand_name: String,
    #[serde(skip)]
    product_name: Option<String>,
    #[serde(skip)]
    material_code: String,
    /// The spool's filament color, for its swatch: as on a spool.
    pub color_name: String,
    pub color_hex: Option<String>,
    pub color_hex_secondary: Option<String>,
    /// Every color in order, the two above included. Computed.
    #[sqlx(skip)]
    pub color_hexes: Vec<String>,
    #[serde(skip)]
    #[sqlx(try_from = "Option<String>")]
    extra_color_hexes: ExtraColors,
    pub multi_color: Option<MultiColor>,
    pub finish: Option<Finish>,
    /// HueForge transmission distance (mm), which says how see-through it is.
    #[sqlx(try_from = "crate::db::OptDec")]
    pub td_value: Option<Decimal>,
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
        self.color_hexes = color_list(
            self.color_hex.as_ref(),
            self.color_hex_secondary.as_ref(),
            &self.extra_color_hexes,
        );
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
    /// whose filament has no drying time dries until someone ends it. Leave
    /// it out with `until_stopped`.
    #[serde(default)]
    pub planned_min: Option<i32>,
    /// True: no planned time, so it dries until someone ends it, whatever
    /// the filament says. With `planned_min` too, refused. Left out or
    /// false: `planned_min`, else the filament's (or its material's) time.
    #[serde(default)]
    pub until_stopped: bool,
    /// One of your dryers.
    #[serde(default)]
    pub dryer_id: Option<Uuid>,
    /// Which slot of the dryer a spool goes in. Spools left out get the
    /// lowest free slots, in the order of `spool_ids`.
    #[serde(default)]
    pub slots: Vec<SpoolSlot>,
    #[serde(default)]
    pub note: Option<String>,
}

/// A spool and the dryer slot it goes in, 1 up.
#[derive(Debug, Clone, Copy, Deserialize, utoipa::ToSchema)]
pub struct SpoolSlot {
    pub spool_id: Uuid,
    pub slot: i32,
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
           s.owner_id, dr.owner_id AS dryer_owner_id, b.name AS brand_name, f.product_name,
           m.code AS material_code, f.color_name, f.color_hex, f.color_hex_secondary,
           f.extra_color_hexes, f.multi_color, f.finish, f.td_value, s.label_code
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
        UPDATE drying_sessions SET ended_at = $1, ended_by = 'other'
        WHERE ended_at IS NULL
          AND spool_id IN (SELECT id FROM spools WHERE status <> 'drying')
        "#)
        .bind(now()),
    )
    .await?;
    Ok(())
}

/// What a spool's filament, or else its material, says about drying it.
const SUGGESTED: &str = r#"
    SELECT coalesce(f.drying_temp_c, m.default_drying_temp_c) AS temperature_c,
           coalesce(f.drying_time_min, m.default_drying_time_min) AS planned_min
    FROM spools s
    JOIN filaments f ON f.id = s.filament_id
    JOIN materials m ON m.id = f.material_id
    WHERE s.id = $1
"#;

async fn suggested(pool: &Db, spool_id: Uuid) -> AppResult<Suggested> {
    Ok(pool
        .opt(q(SUGGESTED).bind(spool_id))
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

/// Starts a session for a spool that is drying without one: one that went
/// to Drying some other way than [`start`] (an edit, adding it as drying,
/// a spreadsheet). It is in no dryer or slot, and takes the temperature and
/// time the filament (or else its material) says, as the Dry dialog starts
/// from, so the timer ends it like any other. With no time it runs until
/// someone ends it or the status changes. A spool that isn't drying, or has
/// a session running, is left as it is. Returns whether it started one.
/// The caller has written the spool's row in `tx`, which holds off
/// [`start`] for it until `tx` ends.
pub(crate) async fn start_by_status(
    tx: &mut Tx,
    spool_id: Uuid,
    at: DateTime<Utc>,
) -> AppResult<bool> {
    let missing: bool = tx
        .scalar(
            q(r#"
        SELECT EXISTS (
            SELECT 1 FROM spools s
            WHERE s.id = $1 AND s.status = 'drying'
              AND NOT EXISTS (SELECT 1 FROM drying_sessions d
                              WHERE d.spool_id = s.id AND d.ended_at IS NULL))
        "#)
            .bind(spool_id),
        )
        .await?;
    if !missing {
        return Ok(false);
    }
    // Only what a run could be given by hand.
    let hint: Suggested = tx
        .opt(q(SUGGESTED).bind(spool_id))
        .await?
        .unwrap_or_default();
    let temperature = hint.temperature_c.filter(|t| (20..=150).contains(t));
    let planned = hint.planned_min.filter(|m| (1..=MOST_MINUTES).contains(m));
    tx.run(
        q(r#"
        INSERT INTO drying_sessions
            (id, spool_id, batch_id, temperature_c, planned_min, started_at, created_at)
        VALUES ($1, $2, $3, $4, $5, $6, $7)
        "#)
        .bind(new_id())
        .bind(spool_id)
        .bind(new_id())
        .bind(temperature)
        .bind(planned)
        .bind(at)
        .bind(now()),
    )
    .await?;
    Ok(true)
}

/// Ends, as `other`, the session running for a spool that isn't drying:
/// its status was just changed some other way, in `tx`. Done at once, so a
/// spool set back to Drying straight after gets a session of its own rather
/// than the old one ([`close_stale`] would only catch it later).
pub(crate) async fn end_left(tx: &mut Tx, spool_id: Uuid, at: DateTime<Utc>) -> AppResult<()> {
    tx.run(
        q(r#"
        UPDATE drying_sessions SET ended_at = $2, ended_by = 'other'
        WHERE spool_id = $1 AND ended_at IS NULL
          AND NOT EXISTS (SELECT 1 FROM spools WHERE id = $1 AND status = 'drying')
        "#)
        .bind(spool_id)
        .bind(at),
    )
    .await?;
    Ok(())
}

/// Starts a session, as [`start_by_status`] does, for every spool that is
/// drying without one. It starts at the later of when the activity feed
/// says it went to Drying and when the notifications of an older version
/// first saw it drying (the feed can name an earlier time it dried), else
/// at its last change, as the database migration does. For a restored
/// backup, which may come from a version where a spool could dry without a
/// session. One whose time is up already is ended by the timer, as any
/// other. Returns how many.
pub(crate) async fn start_missing(tx: &mut Tx) -> AppResult<usize> {
    let spools: Vec<(Uuid, Uuid, DateTime<Utc>)> = tx
        .all(q(r#"
        SELECT s.id, s.owner_id, s.updated_at FROM spools s
        WHERE s.status = 'drying'
          AND NOT EXISTS (SELECT 1 FROM drying_sessions d
                          WHERE d.spool_id = s.id AND d.ended_at IS NULL)
        ORDER BY s.id
        "#))
        .await?;
    let mut started = 0;
    for (id, owner, updated) in spools {
        let feed = super::activity::status_since(tx, id, SpoolStatus::Drying).await?;
        let mark: Option<DateTime<Utc>> = tx
            .scalar_opt(
                q("SELECT created_at FROM notification_state \
                   WHERE owner_id = $1 AND event_key = $2")
                .bind(owner)
                .bind(format!("drying:{id}")),
            )
            .await?;
        let since = feed.max(mark).unwrap_or(updated);
        if start_by_status(tx, id, since).await? {
            started += 1;
        }
    }
    Ok(started)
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
/// does). With a dryer, each spool takes a slot of it: the one picked, or
/// the lowest free one. Returns the sessions, and each spool before and
/// after for the activity feed.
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
    if input.until_stopped && input.planned_min.is_some() {
        return Err(AppError::BadRequest(
            "Give a drying time or dry until stopped, not both.".into(),
        ));
    }
    if !input.slots.is_empty() && input.dryer_id.is_none() {
        return Err(AppError::BadRequest("Pick the dryer for the slots.".into()));
    }
    // The dryer's name goes into each session, so the history still says
    // it after the dryer is gone.
    let dryer = match input.dryer_id {
        Some(id) => Some((id, dryers::mine(pool, me, id).await?)),
        None => None,
    };
    let picked: HashMap<Uuid, i32> = input.slots.iter().map(|s| (s.spool_id, s.slot)).collect();
    let picked: Vec<Option<i32>> = ids.iter().map(|id| picked.get(id).copied()).collect();
    if let Some((_, (name, slots))) = &dryer {
        let mut seen = HashSet::new();
        for slot in picked.iter().flatten() {
            if !(1..=*slots).contains(slot) {
                return Err(AppError::BadRequest(format!(
                    "{name} has slots 1 to {slots}."
                )));
            }
            if !seen.insert(*slot) {
                return Err(AppError::BadRequest(format!(
                    "Slot {slot} is picked for two spools."
                )));
            }
        }
    }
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
        if view.status != SpoolStatus::Drying {
            spools::check_update(pool, me, *id, &with_status(&view, SpoolStatus::Drying)).await?;
        }
        let hint = suggested(pool, *id).await?;
        views.push((view, hint));
    }

    // The slots are checked and taken in one transaction, so two runs
    // can't get the same slot.
    let mut tx = pool.begin_write().await?;
    let slots = match &dryer {
        None => picked,
        Some((id, (name, slots))) => {
            // Writing the dryer's row first holds off another run into it
            // until this one is in.
            tx.run(q("UPDATE dryers SET slots = slots WHERE id = $1").bind(*id))
                .await?;
            let taken: HashSet<i32> = tx
                .column(
                    q("SELECT slot FROM drying_sessions \
                       WHERE dryer_id = $1 AND ended_at IS NULL AND slot IS NOT NULL")
                    .bind(*id),
                )
                .await?
                .into_iter()
                .collect();
            if let Some(slot) = picked.iter().flatten().find(|s| taken.contains(s)) {
                return Err(AppError::Conflict(format!(
                    "Slot {slot} of {name} is in use."
                )));
            }
            let free: Vec<i32> = (1..=*slots)
                .filter(|s| !taken.contains(s) && !picked.contains(&Some(*s)))
                .collect();
            let (left, needed) = (free.len(), picked.iter().filter(|s| s.is_none()).count());
            if left == 0 && needed > 0 {
                return Err(AppError::BadRequest(format!("{name} has no free slot.")));
            }
            if left < needed {
                let plural =
                    |n: usize, what: &str| format!("{n} {what}{}", if n == 1 { "" } else { "s" });
                return Err(AppError::BadRequest(format!(
                    "{name} has {} for {}.",
                    plural(left, "free slot"),
                    plural(needed, "spool")
                )));
            }
            let mut free = free.into_iter();
            picked
                .into_iter()
                .map(|s| s.or_else(|| free.next()))
                .collect()
        }
    };
    let dryer_name = dryer.as_ref().map(|(_, (name, _))| name.as_str());
    let batch = new_id();
    let note = trim_opt(input.note);
    let at = now();
    let mut made = Vec::with_capacity(views.len());
    for ((before, hint), slot) in views.into_iter().zip(slots) {
        // Locked first, so two runs for the same spool take turns, and the
        // second sees the first's session.
        spools::lock(&mut tx, before.id).await?;
        let drying: bool = tx
            .scalar(
                q("SELECT EXISTS (SELECT 1 FROM drying_sessions \
                   WHERE spool_id = $1 AND ended_at IS NULL)")
                .bind(before.id),
            )
            .await?;
        if drying {
            return Err(AppError::Conflict(format!(
                "{} is drying already. End that session first.",
                super::activity::spool_name(&before)
            )));
        }
        let changed = if before.status == SpoolStatus::Drying {
            None
        } else {
            let update = with_status(&before, SpoolStatus::Drying);
            Some(spools::update_spool_in(&mut tx, before.id, update).await?)
        };
        let id = new_id();
        tx.run(
            q(r#"
            INSERT INTO drying_sessions
                (id, spool_id, batch_id, dryer_id, dryer_name, slot, temperature_c, planned_min,
                 started_at, note, created_at)
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $9)
            "#)
            .bind(id)
            .bind(changed.map_or(before.id, |(spool, _)| spool))
            .bind(batch)
            .bind(input.dryer_id)
            .bind(dryer_name)
            .bind(slot)
            .bind(input.temperature_c.or(hint.temperature_c))
            .bind(if input.until_stopped {
                None
            } else {
                input.planned_min.or(hint.planned_min)
            })
            .bind(at)
            .bind(note.clone()),
        )
        .await?;
        made.push((id, before, changed));
    }
    tx.commit().await?;

    let mut sessions = Vec::with_capacity(made.len());
    let mut changed = Vec::new();
    for (id, before, update) in made {
        sessions.push(fetch(pool, id).await?);
        if let Some(update) = update {
            let after = spools::after_update(pool, me, update).await?;
            if before.status != after.status || before.id != after.id {
                changed.push((before, after));
            }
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
                    // The spools' owners, and the owners of the dryers they
                    // were in (a spool shared with you dries in your dryer).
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
                        for owner in [Some(session.owner_id), session.dryer_owner_id]
                            .into_iter()
                            .flatten()
                        {
                            if !owners.contains(&owner) {
                                owners.push(owner);
                            }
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
