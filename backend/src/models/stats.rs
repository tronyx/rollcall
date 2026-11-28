use rust_decimal::Decimal;
use serde::Serialize;

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct InventoryStats {
    pub spools_in_stock: i64,
    pub spools_sealed: i64,
    pub spools_active: i64,
    pub spools_drying: i64,
    pub spools_empty: i64,
    #[sqlx(try_from = "crate::db::Dec")]
    pub remaining_kg: Decimal,
    pub low_stock_count: i64,
    #[sqlx(try_from = "crate::db::Dec")]
    pub low_stock_threshold_g: Decimal,
}
