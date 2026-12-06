//! A scale that weighs a spool and reads its NFC tag: `POST /api/spools/scale`.

use super::{spool_access, spools};
use crate::{
    db::{Db, q},
    error::{AppError, AppResult},
    models::{SpoolView, WeightAdjustment, WeightEventKind},
};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// What the scale sends.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct ScaleReading {
    /// The scale's reading, spool and all, in grams.
    pub weight_g: Decimal,
    /// What the tag holds: the spool's id (an OpenSpool tag's `rollcall_id`,
    /// or the whole OpenSpool JSON), its page address (a link tag), or its
    /// label code.
    pub spool: Option<String>,
    /// The tag's serial number. Sent with `spool` once, it's remembered, so
    /// a reader that sees only serial numbers finds the spool after that.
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

/// "04:a2:3b..." → "04A23B...": hex digits only, upper case.
fn uid(raw: &str) -> Option<String> {
    let hex: String = raw
        .chars()
        .filter(|c| !matches!(c, ':' | '-' | ' '))
        .collect::<String>()
        .to_ascii_uppercase();
    (!hex.is_empty() && hex.len() <= 64 && hex.chars().all(|c| c.is_ascii_hexdigit()))
        .then_some(hex)
}

async fn find(pool: &Db, me: Uuid, column: &str, value: &str) -> AppResult<Option<Uuid>> {
    let ids: Vec<Uuid> = pool
        .column(
            q(format!(
                "SELECT s.id FROM spools s WHERE s.{column} = $1 AND {} IS NOT NULL \
                 ORDER BY (s.owner_id = $2) DESC, s.updated_at DESC LIMIT 1",
                spool_access("s.owner_id", "s.location_id", "$2")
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
        Some(raw) => Some(uid(raw).ok_or_else(|| {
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
        (None, Some(t)) => find(pool, me, "nfc_uid", t).await?.ok_or(AppError::NotFound(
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
        pool.run(
            q("UPDATE spools SET nfc_uid = NULL WHERE owner_id = $1 AND nfc_uid = $2 AND id <> $3")
                .bind(owner)
                .bind(t.as_str())
                .bind(id),
        )
        .await?;
        pool.run(
            q("UPDATE spools SET nfc_uid = $1 WHERE id = $2")
                .bind(t.as_str())
                .bind(id),
        )
        .await?;
    }
    let spool = spools::get_spool(pool, me, id).await?;
    let Some(tare) = spool.tare_weight_g else {
        return Err(AppError::BadRequest(
            "set the empty spool's weight on the spool page first".into(),
        ));
    };
    // A scale sends the same reading again and again; a gram either way
    // isn't worth a line in the history.
    if spool.spool_count == 1 && (r.weight_g - tare - spool.remaining_weight_g).abs() < Decimal::ONE
    {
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
    use super::{spool_id, uid};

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
        assert_eq!(uid("04:a2:3b:4c").as_deref(), Some("04A23B4C"));
        assert_eq!(uid("zz"), None);
    }
}
