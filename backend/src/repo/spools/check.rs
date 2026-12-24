//! Stocktake: marking a spool as seen where Rollcall says it is, with what
//! it weighs if that was taken too.

use super::{adjust_weight_in, get_spool, lock, require_edit_in};
use crate::{
    db::{Db, Dec, now, q},
    error::{AppError, AppResult},
    models::{SpoolView, WeightAdjustment, WeightEvent, WeightEventKind},
};
use rust_decimal::Decimal;
use uuid::Uuid;

/// `POST /api/spools/{id}/checked`: the spool was seen. A weight is
/// optional, as the weight endpoint takes it: the scale's reading with the
/// spool on it, or the net grams left. Not both.
#[derive(Debug, Default, Clone, serde::Deserialize, utoipa::ToSchema)]
pub struct CheckSpool {
    /// The scale's reading, spool and all, in grams: logged as a weigh-in.
    /// The spool needs its empty weight (`tare_weight_g`).
    pub gross_reading_g: Option<Decimal>,
    /// The grams of filament left (net), as "Set what's left" takes them:
    /// logged as a correction when it differs.
    pub remaining_g: Option<Decimal>,
    /// Whether the weight may use the spool up, as the weight endpoint takes
    /// it. `false` asks first: a scale reading at or under the empty spool's
    /// weight, or 0 g left, is refused with the code `would_empty` and
    /// changes nothing, the check included. Left out, it's taken as given.
    #[serde(default)]
    pub allow_empty: Option<bool>,
}

#[derive(sqlx::FromRow)]
struct Left {
    #[sqlx(try_from = "Dec")]
    remaining_weight_g: Decimal,
}

/// Sets when the spool was last checked to now, logging the weight given
/// with it, all in one transaction. Returns the spool and the weight event,
/// if one was logged.
pub async fn check_spool(
    pool: &Db,
    me: Uuid,
    spool_id: Uuid,
    input: CheckSpool,
) -> AppResult<(SpoolView, Option<WeightEvent>)> {
    if input.gross_reading_g.is_some() && input.remaining_g.is_some() {
        return Err(AppError::BadRequest(
            "Send the scale's reading or what's left, not both.".into(),
        ));
    }
    if input.remaining_g.is_some_and(|g| g < Decimal::ZERO) {
        return Err(AppError::BadRequest(
            "What's left can't be less than 0 g.".into(),
        ));
    }
    let mut tx = pool.begin().await?;
    lock(&mut tx, spool_id).await?;
    require_edit_in(&mut tx, me, spool_id).await?;
    let adjustment = |kind, delta_g, gross_reading_g| WeightAdjustment {
        kind,
        delta_g,
        gross_reading_g,
        print_name: None,
        note: Some("Stocktake".into()),
        undoes: None,
        allow_empty: input.allow_empty,
        measured: Default::default(),
    };
    let event = match (input.gross_reading_g, input.remaining_g) {
        (Some(gross), _) => Some(
            adjust_weight_in(
                &mut tx,
                spool_id,
                adjustment(WeightEventKind::WeighIn, None, Some(gross)),
            )
            .await?,
        ),
        (None, Some(left)) => {
            let current: Left = tx
                .one(q("SELECT remaining_weight_g FROM spools WHERE id = $1").bind(spool_id))
                .await?;
            let left = left.round_dp(2);
            // A correction never asks by itself: 0 g left would use it up.
            if left.is_zero()
                && input.allow_empty == Some(false)
                && current.remaining_weight_g > Decimal::ZERO
            {
                return Err(super::weight::would_empty(
                    "0 g left would mark the spool used up.".into(),
                    current.remaining_weight_g,
                ));
            }
            let delta = left - current.remaining_weight_g;
            if delta.is_zero() {
                None
            } else {
                Some(
                    adjust_weight_in(
                        &mut tx,
                        spool_id,
                        adjustment(WeightEventKind::Correction, Some(delta), None),
                    )
                    .await?,
                )
            }
        }
        (None, None) => None,
    };
    if let Some(e) = &event {
        // No print explains it, as with any weigh-in or correction.
        crate::repo::snapshots::other_use(&mut tx, e).await?;
    }
    tx.run(
        q("UPDATE spools SET last_checked_at = $2 WHERE id = $1")
            .bind(spool_id)
            .bind(now()),
    )
    .await?;
    tx.commit().await?;
    Ok((get_spool(pool, me, spool_id).await?, event))
}
