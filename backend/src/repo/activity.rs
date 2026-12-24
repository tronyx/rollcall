//! The activity feed: who added, changed, moved, weighed or deleted what.

use crate::{
    db::{Db, Tx, new_id, now, q},
    error::AppResult,
};
use chrono::{DateTime, Utc};
use serde::Serialize;
use uuid::Uuid;

/// The most entries one page returns.
pub const MAX_PAGE: i64 = 200;

/// What happened, as stored in `activity.action`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// A spool was added.
    Added,
    /// A spool's details changed.
    Changed,
    /// A spool went to another location.
    Moved,
    /// Filament was taken off or put back.
    Weight,
    /// A spool was deleted.
    Deleted,
    /// Entries were folded into one.
    Merged,
    /// A spool was taken out of an entry into its own.
    Split,
    /// A print was logged.
    Printed,
    /// A print was deleted and its filament put back.
    Unprinted,
}

impl Action {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Added => "added",
            Self::Changed => "changed",
            Self::Moved => "moved",
            Self::Weight => "weight",
            Self::Deleted => "deleted",
            Self::Merged => "merged",
            Self::Split => "split",
            Self::Printed => "printed",
            Self::Unprinted => "unprinted",
        }
    }
}

/// One thing to record.
pub struct Entry {
    /// Whose inventory it happened in.
    pub owner: Uuid,
    /// Who did it; None for a printer or the server itself.
    pub actor: Option<Uuid>,
    pub spool_id: Option<Uuid>,
    pub print_id: Option<Uuid>,
    pub action: Action,
    /// What it happened to, as it was named then.
    pub subject: String,
    pub detail: Option<String>,
}

/// Records an entry. The feed is a convenience, so a failure is logged and
/// never fails the change it describes.
pub async fn record(pool: &Db, e: Entry) {
    let subject: String = e.subject.chars().take(300).collect();
    let result = pool
        .run(
            q(r#"
        INSERT INTO activity
            (id, owner_id, actor_id, spool_id, print_id, action, subject, detail, created_at)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
        "#)
            .bind(new_id())
            .bind(e.owner)
            .bind(e.actor)
            .bind(e.spool_id)
            .bind(e.print_id)
            .bind(e.action.as_str())
            .bind(subject)
            .bind(e.detail)
            .bind(now()),
        )
        .await;
    if let Err(err) = result {
        tracing::warn!("could not record activity: {err}");
    }
}

/// An entry in the feed.
#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct Activity {
    pub id: Uuid,
    pub action: String,
    pub subject: String,
    pub detail: Option<String>,
    pub created_at: DateTime<Utc>,
    /// Who did it; None for a printer, or an account that's gone.
    pub actor_username: Option<String>,
    /// True when you did it.
    pub by_me: bool,
    /// The inventory's owner, when it isn't yours (a shared location).
    pub owner_username: Option<String>,
    /// The spool, while it still exists.
    pub spool_id: Option<Uuid>,
    pub print_id: Option<Uuid>,
    /// The spool's color, for a swatch beside it, while the spool exists.
    pub color_hex: Option<String>,
}

/// Your inventory's activity, what you did in others', and what happened to
/// spools in locations shared with you; newest first. `before` pages back.
pub async fn list(
    pool: &Db,
    me: Uuid,
    before: Option<Uuid>,
    spool_id: Option<Uuid>,
    limit: i64,
) -> AppResult<Vec<Activity>> {
    let limit = limit.clamp(1, MAX_PAGE);
    Ok(pool
        .all(
            q(r#"
        SELECT a.id, a.action, a.subject, a.detail, a.created_at,
               actor.username AS actor_username,
               CASE WHEN a.actor_id = $1 THEN true ELSE false END AS by_me,
               CASE WHEN a.owner_id = $1 THEN NULL ELSE o.username END AS owner_username,
               a.spool_id, a.print_id, f.color_hex
        FROM activity a
        JOIN users o ON o.id = a.owner_id
        LEFT JOIN users actor ON actor.id = a.actor_id
        LEFT JOIN spools s ON s.id = a.spool_id
        LEFT JOIN filaments f ON f.id = s.filament_id
        WHERE (a.owner_id = $1 OR a.actor_id = $1
               OR EXISTS (SELECT 1 FROM location_shares ls
                          WHERE ls.location_id = s.location_id AND ls.user_id = $1))
          AND ($2 IS NULL OR a.id < $2)
          AND ($3 IS NULL OR a.spool_id = $3)
        ORDER BY a.id DESC
        LIMIT $4
        "#)
            .bind(me)
            .bind(before)
            .bind(spool_id)
            .bind(limit),
        )
        .await?)
}

// -----------------------------------------------------------------------------
// Describing changes
// -----------------------------------------------------------------------------

use crate::models::{Print, PrintSlotStatus, SpoolStatus, SpoolView, WeightEvent, WeightEventKind};
use rust_decimal::Decimal;

/// "Bambu Lab PLA Basic · Black (A12)".
pub fn spool_name(s: &SpoolView) -> String {
    let product = s.product_name.as_deref().unwrap_or(&s.material_code);
    let mut name = format!("{} {product} · {}", s.brand_name, s.color_name);
    if let Some(code) = &s.label_code {
        name.push_str(&format!(" ({code})"));
    }
    name
}

fn grams(g: Decimal) -> String {
    format!("{} g", g.round_dp(0).normalize())
}

/// Records something that happened to a spool.
pub async fn spool(
    pool: &Db,
    actor: Option<Uuid>,
    s: &SpoolView,
    action: Action,
    detail: Option<String>,
) {
    record(
        pool,
        Entry {
            owner: s.owner_id,
            actor,
            spool_id: (action != Action::Deleted).then_some(s.id),
            print_id: None,
            action,
            subject: spool_name(s),
            detail,
        },
    )
    .await;
}

/// A new spool: how much, and where.
pub fn added(s: &SpoolView) -> String {
    let mut d = if s.spool_count > 1 {
        format!("{} × {}", s.spool_count, grams(s.spool_weight_g))
    } else {
        grams(s.remaining_weight_g)
    };
    if let Some(loc) = &s.location_name {
        d.push_str(&format!(" in {loc}"));
    }
    d
}

/// Between the old status and the new one in a change's detail.
const STATUS_ARROW: &str = " → ";

/// When a spool's status last changed to `status`, as far as the feed
/// knows: None when it never did, or the feed has no entry for it (the
/// spool was added that way, or the entry couldn't be written).
pub(crate) async fn status_since(
    tx: &mut Tx,
    spool_id: Uuid,
    status: SpoolStatus,
) -> AppResult<Option<DateTime<Utc>>> {
    let rows: Vec<(Option<String>, DateTime<Utc>)> = tx
        .all(
            q("SELECT detail, created_at FROM activity \
               WHERE spool_id = $1 AND action = $2 ORDER BY created_at DESC, id DESC LIMIT 50")
            .bind(spool_id)
            .bind(Action::Changed.as_str()),
        )
        .await?;
    Ok(rows
        .into_iter()
        .find(|(detail, _)| says_status(detail.as_deref(), status))
        .map(|(_, at)| at))
}

/// True when a change's detail says the status went to `status`: the part
/// of it that `changes` writes for a status.
pub(crate) fn says_status(detail: Option<&str>, status: SpoolStatus) -> bool {
    let to = format!("{STATUS_ARROW}{}", status.as_str());
    detail.unwrap_or("").split(", ").any(|part| {
        part.strip_suffix(&to)
            .is_some_and(|from| from.parse::<SpoolStatus>().is_ok())
    })
}

/// What an edit changed: a move on its own is a move, anything else a change.
pub fn changes(before: &SpoolView, after: &SpoolView) -> Option<(Action, String)> {
    let mut parts = Vec::new();
    let moved = before.location_id != after.location_id;
    if moved {
        let name = |n: &Option<String>| n.clone().unwrap_or_else(|| "no location".into());
        parts.push(format!(
            "{} → {}",
            name(&before.location_name),
            name(&after.location_name)
        ));
    }
    if before.status != after.status {
        parts.push(format!(
            "{}{STATUS_ARROW}{}",
            before.status.as_str(),
            after.status.as_str()
        ));
    }
    if before.spool_count != after.spool_count {
        parts.push(format!(
            "{} → {} spools",
            before.spool_count, after.spool_count
        ));
    }
    if before.remaining_weight_g != after.remaining_weight_g {
        parts.push(format!("{} left", grams(after.remaining_weight_g)));
    }
    let only_moved = moved && parts.len() == 1;
    let other = before.updated_at != after.updated_at && parts.is_empty();
    if other {
        parts.push("details".into());
    }
    if parts.is_empty() {
        return None;
    }
    let action = if only_moved {
        Action::Moved
    } else {
        Action::Changed
    };
    Some((action, parts.join(", ")))
}

/// A weight change: "−25 g used, 975 g left".
pub fn weight(e: &WeightEvent) -> String {
    let how = match e.kind {
        WeightEventKind::Print => "printed",
        WeightEventKind::QuickAdjust => "used",
        WeightEventKind::WeighIn => "weighed",
        WeightEventKind::Correction => "set",
        WeightEventKind::Initial => "started",
    };
    let delta = if e.delta_g.is_sign_negative() {
        format!("−{}", grams(-e.delta_g))
    } else {
        format!("+{}", grams(e.delta_g))
    };
    format!("{delta} {how}, {} left", grams(e.weight_after_g))
}

/// Records a print: what it took and from where.
pub async fn print(pool: &Db, owner: Uuid, actor: Option<Uuid>, p: &Print, how: &str) {
    let taken: Decimal = p
        .slots
        .iter()
        .filter(|s| s.status == PrintSlotStatus::Logged)
        .filter_map(|s| s.grams)
        .sum();
    let waiting = p
        .slots
        .iter()
        .filter(|s| s.status == PrintSlotStatus::Pending)
        .count();
    let mut detail = format!("{how}, took {}", grams(taken));
    if waiting > 0 {
        detail.push_str(&format!(", {waiting} waiting for a spool"));
    }
    record(
        pool,
        Entry {
            owner,
            actor,
            spool_id: None,
            print_id: Some(p.id),
            action: Action::Printed,
            subject: p.name.clone(),
            detail: Some(detail),
        },
    )
    .await;
}
