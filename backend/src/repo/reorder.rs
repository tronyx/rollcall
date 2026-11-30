//! Reorder alerts: keep at least so many spools of a filament.

use super::spools;
use crate::{
    db::{Db, q},
    error::{AppError, AppResult},
    models::{SpoolFilter, SpoolStatus},
};
use serde::Serialize;
use std::collections::HashMap;
use uuid::Uuid;

/// The most spools a minimum can ask for.
const MAX_BELOW: i32 = 1000;

/// A filament with fewer spools left than you keep.
#[derive(Debug, Clone, Serialize)]
pub struct Reorder {
    pub filament_id: Uuid,
    /// "Bambu Lab PLA Black".
    pub name: String,
    pub color_hex: Option<String>,
    /// Spools not used up yet, counting a started one.
    pub spools_left: u32,
    /// Keep at least this many.
    pub reorder_below: i32,
    /// One of its spools, for opening its page; None when none are left.
    pub spool_id: Option<Uuid>,
}

#[derive(sqlx::FromRow)]
struct Row {
    id: Uuid,
    reorder_below: i32,
    brand_name: String,
    material_code: String,
    color_name: String,
    color_hex: Option<String>,
}

/// Your filaments with fewer spools left than you keep, fewest first.
pub async fn list(pool: &Db, me: Uuid) -> AppResult<Vec<Reorder>> {
    let rows: Vec<Row> = pool
        .all(
            q(r#"
        SELECT f.id, f.reorder_below, b.name AS brand_name, m.code AS material_code,
               f.color_name, f.color_hex
        FROM filaments f
        JOIN brands b ON b.id = f.brand_id
        JOIN materials m ON m.id = f.material_id
        WHERE f.owner_id = $1 AND f.reorder_below IS NOT NULL
        "#)
            .bind(me),
        )
        .await?;
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let filter = SpoolFilter {
        include_empty: true,
        ..SpoolFilter::default()
    };
    let mut left: HashMap<Uuid, u32> = HashMap::new();
    let mut any: HashMap<Uuid, (bool, Uuid)> = HashMap::new();
    for s in spools::list_spools(pool, me, &filter).await? {
        if s.owner_id != me {
            continue;
        }
        let open = !matches!(s.status, SpoolStatus::Empty | SpoolStatus::Archived);
        if open {
            *left.entry(s.filament_id).or_default() += s.spools_left;
        }
        // Link to one still in stock if there is one.
        let e = any.entry(s.filament_id).or_insert((open, s.id));
        if open && !e.0 {
            *e = (true, s.id);
        }
    }
    let mut out: Vec<Reorder> = rows
        .into_iter()
        .filter_map(|r| {
            let n = left.get(&r.id).copied().unwrap_or(0);
            (i64::from(n) < i64::from(r.reorder_below)).then(|| Reorder {
                filament_id: r.id,
                name: format!("{} {} {}", r.brand_name, r.material_code, r.color_name),
                color_hex: r.color_hex,
                spools_left: n,
                reorder_below: r.reorder_below,
                spool_id: any.get(&r.id).map(|(_, id)| *id),
            })
        })
        .collect();
    out.sort_by(|a, b| a.spools_left.cmp(&b.spools_left).then(a.name.cmp(&b.name)));
    Ok(out)
}

/// Sets how many spools of your filament to keep; None turns it off.
pub async fn set(pool: &Db, me: Uuid, filament_id: Uuid, below: Option<i32>) -> AppResult<()> {
    if let Some(n) = below
        && !(1..=MAX_BELOW).contains(&n)
    {
        return Err(AppError::BadRequest(format!(
            "keep between 1 and {MAX_BELOW} spools, or none"
        )));
    }
    let mine: bool = pool
        .scalar(
            q("SELECT EXISTS (SELECT 1 FROM filaments WHERE id = $1 AND owner_id = $2)")
                .bind(filament_id)
                .bind(me),
        )
        .await?;
    if !mine {
        return Err(AppError::NotFound("filament"));
    }
    pool.run(
        q("UPDATE filaments SET reorder_below = $2 WHERE id = $1")
            .bind(filament_id)
            .bind(below),
    )
    .await?;
    Ok(())
}
