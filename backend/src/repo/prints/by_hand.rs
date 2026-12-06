//! Prints logged by hand, from a spool's card or page.

use super::{MAX_SLOTS, Taking, get, log_slot};
use crate::{
    db::{Db, new_id, now, q},
    error::{AppError, AppResult},
    models::{ByHandPrint, Measured, Print, WeightAdjustment, WeightEventKind},
    repo::spools,
};
use rust_decimal::Decimal;
use uuid::Uuid;

/// Prints logged by hand, from a spool's card or page, rather than from
/// a slicer or printer. Undoing one removes it.
pub(super) const BY_HAND: &str = "by-hand:";

/// Logs a print by hand: a print of one filament, taken from `spool_id`,
/// so it shows on the prints page with the others.
pub async fn log_by_hand(
    pool: &Db,
    me: Uuid,
    spool_id: Uuid,
    body: &WeightAdjustment,
) -> AppResult<spools::WeightChange> {
    let grams = match body.delta_g {
        Some(d) if d < Decimal::ZERO => -d,
        _ => {
            return Err(AppError::BadRequest(
                "a print needs a negative delta_g".into(),
            ));
        }
    };
    spools::require_edit(pool, me, spool_id).await?;
    let spool = spools::get_spool(pool, me, spool_id).await?;
    let name = body
        .print_name
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .unwrap_or("Untitled print");
    let id = new_id();
    let mut tx = pool.begin().await?;
    tx.run(
        q(r#"
        INSERT INTO prints (id, name, fingerprint, owner_id, created_at, finished_at)
        VALUES ($1, $2, $3, $4, $5, $5)
        "#)
        .bind(id)
        .bind(name)
        .bind(format!("{BY_HAND}{id}"))
        .bind(me)
        .bind(now()),
    )
    .await?;
    tx.run(
        q(r#"
        INSERT INTO print_slots (print_id, slot, grams, filament_type, color_hex)
        VALUES ($1, 1, $2, $3, $4)
        "#)
        .bind(id)
        .bind(grams)
        .bind(&spool.material_code)
        .bind(&spool.color_hex),
    )
    .await?;
    tx.commit().await?;
    let taking = Taking {
        note: body.note.as_deref().unwrap_or("Logged by hand"),
        measured: Measured::ByHand,
        allow_empty: body.allow_empty,
    };
    match log_slot(pool, me, id, 1, spool_id, taking).await {
        Ok(change) => Ok(change),
        Err(e) => {
            pool.run(q("DELETE FROM prints WHERE id = $1").bind(id))
                .await?;
            Err(e)
        }
    }
}

/// Logs a print of several filaments by hand, each taken from its own
/// spool, as one print. All or nothing: the print, its filaments and every
/// spool's weight change in one transaction, so a spool that can't give
/// (gone, view only, or one that would be used up when the request asks
/// first) leaves all of them as they were.
pub async fn log_several_by_hand(pool: &Db, me: Uuid, body: &ByHandPrint) -> AppResult<Print> {
    if body.filaments.is_empty() || body.filaments.len() > MAX_SLOTS as usize {
        return Err(AppError::BadRequest(format!(
            "A print has between 1 and {MAX_SLOTS} filaments."
        )));
    }
    let mut seen = std::collections::HashSet::new();
    let mut rows = Vec::with_capacity(body.filaments.len());
    for f in &body.filaments {
        // Weights are kept to 0.01 g.
        let grams = f.grams.round_dp(2);
        if grams <= Decimal::ZERO {
            return Err(AppError::BadRequest(
                "Each filament needs the grams it used, more than 0.".into(),
            ));
        }
        if !seen.insert(f.spool_id) {
            return Err(AppError::BadRequest(
                "Pick each spool once; add its grams together.".into(),
            ));
        }
        spools::require_edit(pool, me, f.spool_id).await?;
        let spool = spools::get_spool(pool, me, f.spool_id).await?;
        rows.push((f.spool_id, grams, spool.material_code, spool.color_hex));
    }
    let name: String = body
        .name
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .unwrap_or("Untitled print")
        .chars()
        .take(200)
        .collect();

    let id = new_id();
    let mut tx = pool.begin().await?;
    // Every spool's row first, in one order whatever order they were given
    // in, then the slots: see `spools::lock`.
    let mut order: Vec<Uuid> = rows.iter().map(|r| r.0).collect();
    order.sort();
    for spool_id in order {
        spools::lock(&mut tx, spool_id).await?;
    }
    tx.run(
        q(r#"
        INSERT INTO prints (id, name, fingerprint, owner_id, created_at)
        VALUES ($1, $2, $3, $4, $5)
        "#)
        .bind(id)
        .bind(&name)
        .bind(format!("{BY_HAND}{id}"))
        .bind(me)
        .bind(now()),
    )
    .await?;
    for (i, (spool_id, grams, material, color)) in rows.into_iter().enumerate() {
        let slot = (i + 1) as i16;
        tx.run(
            q(r#"
            INSERT INTO print_slots (print_id, slot, grams, filament_type, color_hex, status, spool_id)
            VALUES ($1, $2, $3, $4, $5, 'logged', $6)
            "#)
            .bind(id)
            .bind(slot)
            .bind(grams)
            .bind(material)
            .bind(color)
            .bind(spool_id),
        )
        .await?;
        let event = spools::adjust_weight_in(
            &mut tx,
            spool_id,
            WeightAdjustment {
                kind: WeightEventKind::Print,
                delta_g: Some(-grams),
                gross_reading_g: None,
                print_name: Some(name.clone()),
                note: Some("Logged by hand".into()),
                undoes: None,
                allow_empty: body.allow_empty,
                measured: Measured::ByHand,
            },
        )
        .await
        .map_err(|e| which_spool(e, spool_id))?;
        crate::repo::snapshots::slot_taken(&mut tx, id, slot, spool_id, grams, event.id).await?;
    }
    tx.commit().await?;
    get(pool, me, id).await
}

/// Says which spool a refusal is about, for a print of several.
fn which_spool(e: AppError, spool_id: Uuid) -> AppError {
    match e {
        AppError::Ask {
            code,
            message,
            mut data,
        } => {
            if let Some(d) = data.as_object_mut() {
                d.insert("spool_id".into(), serde_json::json!(spool_id));
            }
            AppError::Ask {
                code,
                message,
                data,
            }
        }
        other => other,
    }
}
