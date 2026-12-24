//! A scale that weighs a spool and reads its NFC tag: `POST /api/spools/scale`.

use super::{spool_tags, spool_visible, spools};
use crate::{
    db::{Db, now, q},
    error::{AppError, AppResult},
    models::{SpoolView, WeightAdjustment, WeightEventKind},
};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// How long an unchanged reading waits before it marks the spool checked again.
const RECHECK_AFTER: chrono::TimeDelta = chrono::TimeDelta::hours(1);

/// What the scale sends.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct ScaleReading {
    /// The scale's reading, spool and all, in grams.
    pub weight_g: Decimal,
    /// What the tag holds: the spool's id (an OpenSpool tag's `rollcall_id`,
    /// or the whole OpenSpool JSON), its page address (a link tag), or its
    /// label code.
    pub spool: Option<String>,
    /// The tag's serial number. Sent with `spool` once, it's linked to that
    /// spool (and taken off any other), so a reader that sees only serial
    /// numbers finds the spool after that. A spool can have several tags.
    pub tag_uid: Option<String>,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct ScaleResult {
    pub spool: SpoolView,
    /// False when the reading was within a gram of what Rollcall had, so
    /// nothing was logged.
    pub changed: bool,
}

/// A spool id from what a tag holds, if it holds one.
pub(crate) fn spool_id(raw: &str) -> Option<Uuid> {
    let raw = raw.trim();
    if let Ok(id) = raw.parse() {
        return Some(id);
    }
    if raw.starts_with('{')
        && let Ok(v) = serde_json::from_str::<serde_json::Value>(raw)
    {
        return v.get("rollcall_id")?.as_str()?.trim().parse().ok();
    }
    let after = raw.rsplit_once("/spools/")?.1;
    after
        .split(['/', '?', '#'])
        .next()
        .and_then(|s| s.parse().ok())
}

async fn find(pool: &Db, me: Uuid, column: &str, value: &str) -> AppResult<Option<Uuid>> {
    let ids: Vec<Uuid> = pool
        .column(
            q(format!(
                "SELECT s.id FROM spools s WHERE s.{column} = $1 AND {} \
                 ORDER BY (s.owner_id = $2) DESC, s.updated_at DESC LIMIT 1",
                spool_visible("s.owner_id", "s.location_id", "$2")
            ))
            .bind(value)
            .bind(me),
        )
        .await?;
    Ok(ids.into_iter().next())
}

/// The spool `raw` names: its id, a tag's contents or address, or its label code.
pub(crate) async fn resolve(pool: &Db, me: Uuid, raw: &str) -> AppResult<Uuid> {
    match spool_id(raw) {
        Some(id) => Ok(id),
        None => find(pool, me, "label_code", raw.trim())
            .await?
            .ok_or(AppError::NotFound("spool")),
    }
}

pub async fn weigh(pool: &Db, me: Uuid, r: ScaleReading) -> AppResult<ScaleResult> {
    if r.weight_g <= Decimal::ZERO || r.weight_g > Decimal::from(100_000) {
        return Err(AppError::BadRequest(
            "weight_g is the scale's reading in grams".into(),
        ));
    }
    let tag = match r.tag_uid.as_deref() {
        Some(raw) => Some(spool_tags::normalize(raw).ok_or_else(|| {
            AppError::BadRequest("tag_uid is the tag's serial number, in hex".into())
        })?),
        None => None,
    };
    let named = r.spool.as_deref().map(str::trim).filter(|s| !s.is_empty());
    let id = match named {
        Some(raw) => match spool_id(raw) {
            Some(id) => Some(id),
            None => find(pool, me, "label_code", raw).await?,
        },
        None => None,
    };
    let id = match (id, &tag) {
        (Some(id), _) => id,
        (None, Some(t)) => spool_tags::find(pool, me, t).await?.ok_or(AppError::NotFound(
            "spool with that tag; send its Rollcall id with the tag's serial number once to link them",
        ))?,
        (None, None) if named.is_some() => return Err(AppError::NotFound("spool")),
        (None, None) => {
            return Err(AppError::BadRequest(
                "send the spool (what its tag holds) or the tag's tag_uid".into(),
            ));
        }
    };
    let owner = spools::require_edit(pool, me, id).await?;
    if let Some(t) = &tag {
        // A tag is on one spool: moving it to this one takes it off the other.
        let mut tx = pool.begin_write().await?;
        spool_tags::put(&mut tx, me, owner, id, t).await?;
        tx.commit().await?;
    }
    let spool = spools::get_spool(pool, me, id).await?;
    let Some(tare) = spool.tare_weight_g else {
        return Err(AppError::BadRequest(
            "set the empty spool's weight on the spool page first".into(),
        ));
    };
    // A scale sends the same reading again and again; a gram either way
    // isn't worth a line in the history. The spool was on the scale, though,
    // so it counts as checked, as any weigh-in does. Only that is written,
    // not `updated_at` (nothing about the spool changed), and at most once
    // an hour, so a spool left on the scale isn't a write every few seconds.
    if spool.spool_count == 1 && (r.weight_g - tare - spool.remaining_weight_g).abs() < Decimal::ONE
    {
        let mut spool = spool;
        let at = now();
        if spool
            .last_checked_at
            .is_none_or(|t| at - t >= RECHECK_AFTER)
        {
            pool.run(
                q("UPDATE spools SET last_checked_at = $2 WHERE id = $1")
                    .bind(id)
                    .bind(at),
            )
            .await?;
            spool.last_checked_at = Some(at);
        }
        return Ok(ScaleResult {
            spool,
            changed: false,
        });
    }
    let change = spools::adjust_weight(
        pool,
        me,
        id,
        WeightAdjustment {
            kind: WeightEventKind::WeighIn,
            delta_g: None,
            gross_reading_g: Some(r.weight_g),
            print_name: None,
            note: Some("From the scale".into()),
            undoes: None,
            allow_empty: None,
            measured: Default::default(),
        },
    )
    .await?;
    Ok(ScaleResult {
        spool: change.spool,
        changed: true,
    })
}

#[cfg(test)]
mod tests {
    use super::spool_id;

    #[test]
    fn what_a_tag_holds() {
        let id = "0192f0a4-7b1c-7d2e-9f00-123456789abc";
        assert_eq!(spool_id(id).unwrap().to_string(), id);
        assert_eq!(
            spool_id(&format!("https://r.example/rollcall/spools/{id}?x=1"))
                .unwrap()
                .to_string(),
            id
        );
        let open = format!(r#"{{"protocol":"openspool","type":"PLA","rollcall_id":"{id}"}}"#);
        assert_eq!(spool_id(&open).unwrap().to_string(), id);
        assert_eq!(spool_id("A-12"), None);
    }
}
