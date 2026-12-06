//! What `/metrics` counts in the database, across every account.

use crate::{
    db::{Db, Dec, q},
    error::AppResult,
};
use rust_decimal::Decimal;
use uuid::Uuid;

/// The spool entries of one status and material.
#[derive(Debug, sqlx::FromRow)]
pub struct SpoolGroup {
    pub status: String,
    pub material: String,
    pub spools: i64,
    #[sqlx(try_from = "Dec")]
    pub grams: Decimal,
    pub low: i64,
}

pub async fn spools(pool: &Db) -> AppResult<Vec<SpoolGroup>> {
    Ok(pool
        .all(q(r#"
        SELECT s.status AS status, m.code AS material, count(*) AS spools,
               coalesce(sum(s.remaining_weight_g), 0) AS grams,
               count(CASE WHEN s.status NOT IN ('empty', 'archived')
                           AND s.remaining_weight_g < st.low_stock_threshold_g
                          THEN 1 END) AS low
        FROM spools s
        JOIN filaments f ON f.id = s.filament_id
        JOIN materials m ON m.id = f.material_id
        LEFT JOIN user_settings st ON st.user_id = s.owner_id
        GROUP BY s.status, m.code
        ORDER BY s.status, m.code
        "#))
        .await?)
}

/// The prints that took filament, by how they went.
#[derive(Debug, sqlx::FromRow)]
pub struct PrintGroup {
    pub outcome: String,
    pub prints: i64,
    #[sqlx(try_from = "Dec")]
    pub grams: Decimal,
}

pub async fn prints(pool: &Db) -> AppResult<Vec<PrintGroup>> {
    Ok(pool
        .all(q(r#"
        SELECT p.outcome AS outcome, count(DISTINCT p.id) AS prints,
               coalesce(sum(ps.grams), 0) AS grams
        FROM prints p
        LEFT JOIN print_slots ps ON ps.print_id = p.id AND ps.status = 'logged'
        WHERE NOT p.awaiting_print
        GROUP BY p.outcome
        ORDER BY p.outcome
        "#))
        .await?)
}

/// Prints with a slot that waits for a spool or its grams.
pub async fn prints_waiting(pool: &Db) -> AppResult<i64> {
    Ok(pool
        .scalar(q(r#"
        SELECT count(*) FROM prints p
        WHERE NOT p.awaiting_print
          AND EXISTS (SELECT 1 FROM print_slots ps
                      WHERE ps.print_id = p.id AND ps.status = 'pending')
        "#))
        .await?)
}

pub async fn accounts(pool: &Db) -> AppResult<i64> {
    Ok(pool.scalar(q("SELECT count(*) FROM users")).await?)
}

/// Every printer with a connection: id, name, kind, and whether it's on.
pub async fn printers(pool: &Db) -> AppResult<Vec<(Uuid, String, String, bool)>> {
    Ok(pool
        .all(q(r#"
        SELECT c.printer_id, p.name, c.kind, c.enabled
        FROM printer_connections c
        JOIN printers p ON p.id = c.printer_id
        ORDER BY p.name, c.printer_id
        "#))
        .await?)
}
