use super::{spool_access, spools};
use crate::{
    db::{Db, Dec, q},
    error::AppResult,
    models::InventoryStats,
};
use rust_decimal::{Decimal, RoundingStrategy};
use uuid::Uuid;

/// Totals over the spools you can see: yours and those in locations shared
/// with you. Each spool is low by its owner's threshold.
pub async fn inventory_stats(pool: &Db, me: Uuid) -> AppResult<InventoryStats> {
    let sql = format!(
        r#"
        WITH v AS (
            SELECT s.status, s.remaining_weight_g,
                   (s.status NOT IN ('empty', 'archived')
                    AND s.remaining_weight_g < st.low_stock_threshold_g) AS is_low_stock
            FROM spools s
            JOIN user_settings st ON st.user_id = s.owner_id
            WHERE {} IS NOT NULL
        )
        SELECT
            count(CASE WHEN status NOT IN ('empty', 'archived') THEN 1 END) AS spools_in_stock,
            count(CASE WHEN status = 'sealed' THEN 1 END)                   AS spools_sealed,
            count(CASE WHEN status = 'active' THEN 1 END)                   AS spools_active,
            count(CASE WHEN status = 'drying' THEN 1 END)                   AS spools_drying,
            count(CASE WHEN status = 'empty' THEN 1 END)                    AS spools_empty,
            -- In grams here; converted below, where the rounding is exact on every backend.
            coalesce(sum(CASE WHEN status NOT IN ('empty', 'archived')
                              THEN remaining_weight_g END), 0)      AS remaining_kg,
            count(CASE WHEN is_low_stock THEN 1 END)                        AS low_stock_count,
            (SELECT low_stock_threshold_g FROM user_settings WHERE user_id = $1)
                                                                            AS low_stock_threshold_g
        FROM v
        "#,
        spool_access("s.owner_id", "s.location_id", "$1")
    );
    let mut stats: InventoryStats = pool.one(q(sql).bind(me)).await?;

    // An entry with several spools counts each one left; the ones besides
    // the spool in use are still sealed.
    let several = format!(
        r#"
        SELECT s.remaining_weight_g, s.initial_weight_g, s.spool_count
        FROM spools s
        WHERE {} IS NOT NULL
          AND s.spool_count > 1
          AND s.status NOT IN ('empty', 'archived')
        "#,
        spool_access("s.owner_id", "s.location_id", "$1")
    );
    let rows: Vec<Several> = pool.all(q(several).bind(me)).await?;
    for r in rows {
        let per = spools::per_spool(r.initial_weight_g, r.spool_count);
        let extra = i64::from(
            spools::spools_left(r.remaining_weight_g, per, r.spool_count).saturating_sub(1),
        );
        stats.spools_in_stock += extra;
        stats.spools_sealed += extra;
    }
    stats.remaining_kg = (stats.remaining_kg / Decimal::ONE_THOUSAND)
        .round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero);
    Ok(stats)
}

#[derive(sqlx::FromRow)]
struct Several {
    #[sqlx(try_from = "Dec")]
    remaining_weight_g: Decimal,
    #[sqlx(try_from = "Dec")]
    initial_weight_g: Decimal,
    #[sqlx(try_from = "i32")]
    spool_count: u32,
}
