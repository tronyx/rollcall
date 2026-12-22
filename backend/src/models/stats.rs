use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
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
    /// Of `spools_in_stock`, the ones that are someone else's, in a
    /// location shared with you. The rest are yours.
    pub shared_spools_in_stock: i64,
    /// Of `remaining_kg`, what is on those spools.
    #[sqlx(try_from = "crate::db::Dec")]
    pub shared_remaining_kg: Decimal,
    /// What the filament left on your own spools in stock is worth, from
    /// what you paid: one amount per currency, largest first. Spools
    /// without a price aren't in it.
    #[sqlx(skip)]
    pub value_left: Vec<ValueLeft>,
    /// Your spools in stock without a price, so not in `value_left`.
    #[sqlx(skip)]
    pub unpriced_spools: i64,
}

/// An amount of money in one currency.
#[derive(Debug, Clone, Default, Serialize, utoipa::ToSchema)]
pub struct ValueLeft {
    pub currency: String,
    pub amount: Decimal,
}

/// `GET /api/stats/usage`: what your prints took from your spools, and what
/// left them some other way (`other_grams`: weigh-ins, quick deducts, "set
/// remaining", a scale). The two are kept apart, so nothing counts twice.
/// Every amount is as it was when the filament was taken: a spool deleted,
/// or a price changed, since then changes nothing here.
#[derive(Debug, Clone, Default, Serialize, utoipa::ToSchema)]
pub struct UsageStats {
    pub totals: UsageTotals,
    /// One per month from the first in range to now, oldest first.
    pub months: Vec<UsageMonth>,
    /// Most grams first.
    pub by_material: Vec<UsageGroup>,
    pub by_brand: Vec<UsageGroup>,
    pub by_printer: Vec<UsageGroup>,
    pub top_projects: Vec<UsageGroup>,
    /// Why the failed prints failed: most prints first. A reason of null
    /// is the failed prints nobody gave a reason for.
    pub failure_reasons: Vec<FailureReasonCount>,
    /// Fun records over the same prints. Failed prints never hold one.
    pub records: UsageRecords,
}

/// The records of the range: each is null when there is nothing to show.
/// Only prints that succeeded count. A tie goes to the more recent print.
#[derive(Debug, Clone, Default, Serialize, utoipa::ToSchema)]
pub struct UsageRecords {
    /// The model with the most prints; prints with no model don't count.
    pub most_printed_model: Option<ModelRecord>,
    /// The filament with the most grams printed.
    pub favorite_filament: Option<FilamentRecord>,
    /// The print that ran longest, of those with a known time.
    pub longest_print: Option<PrintRecord>,
    /// The print that ran shortest, of those with a known time.
    pub shortest_print: Option<PrintRecord>,
    /// The print that took the most filament.
    pub most_filament: Option<PrintRecord>,
    /// The print that took the least filament.
    pub least_filament: Option<PrintRecord>,
}

/// A model and how many times it was printed.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct ModelRecord {
    pub id: Uuid,
    pub name: String,
    pub prints: i64,
}

/// A filament, named like "Prusament PLA Blend · Jet Black", with what it
/// printed. The name is the filament's own, or as it was when the filament
/// was taken if it is gone.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct FilamentRecord {
    /// None when the filament is gone.
    pub filament_id: Option<Uuid>,
    pub name: String,
    pub color_hex: Option<String>,
    /// Grams of it the prints took.
    pub grams: Decimal,
    /// How many prints used it.
    pub prints: i64,
}

/// One print that holds a record.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct PrintRecord {
    pub id: Uuid,
    pub name: String,
    /// None when the print has no model, or the model was deleted.
    pub model_id: Option<Uuid>,
    pub printer_name: Option<String>,
    /// Seconds it ran, when known.
    pub duration_s: Option<i32>,
    /// Grams all its slots took.
    pub grams: Decimal,
}

/// How many failed prints had one reason, and the filament they took.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct FailureReasonCount {
    pub reason: Option<crate::models::PrintFailureReason>,
    pub prints: i64,
    pub grams: Decimal,
}

#[derive(Debug, Clone, Default, Serialize, utoipa::ToSchema)]
pub struct UsageTotals {
    pub prints: i64,
    pub failed_prints: i64,
    pub grams: Decimal,
    /// Grams that went into failed prints.
    pub failed_grams: Decimal,
    pub costs: BTreeMap<String, Decimal>,
    pub failed_costs: BTreeMap<String, Decimal>,
    /// Grams that left spools other than by a logged print. For each spool
    /// and month it is what its weigh-ins, quick deducts and corrections
    /// took, less what they put back, and never less than nothing.
    pub other_grams: Decimal,
    pub other_costs: BTreeMap<String, Decimal>,
    /// Prints with a slot that still needs a spool picked: their grams
    /// aren't counted until one is.
    pub pending_prints: i64,
    /// Hours printed, of the prints with a known time.
    pub hours: Decimal,
    /// What those hours cost in electricity, in `power_currency`; None
    /// without a rate in Settings or watts on the printers.
    pub power_cost: Option<Decimal>,
    pub power_currency: Option<String>,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct UsageMonth {
    /// "2026-11".
    pub month: String,
    pub prints: i64,
    pub grams: Decimal,
    pub failed_grams: Decimal,
    pub costs: BTreeMap<String, Decimal>,
    /// Used other than by a logged print: see `UsageTotals::other_grams`.
    pub other_grams: Decimal,
    pub other_costs: BTreeMap<String, Decimal>,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct UsageGroup {
    pub id: Option<Uuid>,
    pub name: String,
    pub prints: i64,
    /// Of `prints`, the ones that failed: a printer's success rate is the
    /// rest of them.
    pub failed_prints: i64,
    /// Grams its prints took.
    pub grams: Decimal,
    pub costs: BTreeMap<String, Decimal>,
    /// Used other than by a logged print; always 0 for printers and projects.
    pub other_grams: Decimal,
    pub other_costs: BTreeMap<String, Decimal>,
    /// kWh its prints used, failed ones too. Only on printers, and null for
    /// a printer without watts.
    pub power_kwh: Option<Decimal>,
    /// What that cost in electricity, with its currency; null when unknown.
    pub power_cost: Option<Decimal>,
    pub power_currency: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize, utoipa::IntoParams)]
pub struct UsageQuery {
    /// How many months back, this one included. Default 12, at most 120.
    pub months: Option<u32>,
    /// The minutes your clock is ahead of UTC (behind is negative), so a
    /// month starts at your midnight: `-300` for UTC-5, `60` for UTC+1.
    /// A browser's is `-new Date().getTimezoneOffset()`. Default 0, UTC.
    pub tz: Option<i32>,
}
