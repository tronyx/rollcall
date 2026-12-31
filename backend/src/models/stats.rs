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
    /// The same spools and weight by material, in the order of its code.
    /// A material with nothing in stock isn't in it.
    #[sqlx(skip)]
    pub by_material: Vec<MaterialStock>,
    /// What the filament left on your own spools in stock is worth, from
    /// what you paid: one amount per currency, largest first. Spools
    /// without a price aren't in it. Where there are exchange rates, spools
    /// priced in other currencies are added into your default currency,
    /// which then comes first; a currency with no rate stays apart.
    #[sqlx(skip)]
    pub value_left: Vec<ValueLeft>,
    /// How many spools priced in another currency were added into your
    /// default currency's amount.
    #[sqlx(skip)]
    pub value_converted: i64,
    /// The day of the oldest exchange rate used for them; null when none
    /// were converted.
    #[sqlx(skip)]
    #[schema(value_type = Option<String>, format = Date)]
    pub value_rates_date: Option<chrono::NaiveDate>,
    /// Your spools in stock without a price, so not in `value_left`.
    #[sqlx(skip)]
    pub unpriced_spools: i64,
}

/// The spools in stock of one material, and what is left on them.
#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct MaterialStock {
    /// The material's code, such as `PLA+`.
    pub material: String,
    /// Spools in stock, each roll of an entry counted.
    pub spools: i64,
    #[sqlx(try_from = "crate::db::Dec")]
    pub remaining_g: Decimal,
    /// Of `spools`, the ones that are someone else's, in a location shared
    /// with you.
    pub shared_spools: i64,
    /// Of `remaining_g`, what is on those spools.
    #[sqlx(try_from = "crate::db::Dec")]
    pub shared_remaining_g: Decimal,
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
    /// The cost totals added up in your default currency, where there are
    /// exchange rates. Null when nothing is in another currency, or no
    /// other currency has a rate.
    pub home: Option<HomeCosts>,
}

/// Cost totals added up in one currency. Each is by currency: your default
/// one, and any currency with no exchange rate, which stays apart.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct HomeCosts {
    /// Your default currency.
    pub currency: String,
    /// Filament: what prints took and other use, as `costs` and
    /// `other_costs` together.
    pub filament: BTreeMap<String, Decimal>,
    /// As `failed_costs`.
    pub failed: BTreeMap<String, Decimal>,
    /// As `other_costs`.
    pub other: BTreeMap<String, Decimal>,
    /// Filament and electricity together.
    pub total: BTreeMap<String, Decimal>,
    /// The currencies converted into `currency`, A to Z.
    pub converted: Vec<String>,
    /// The day of the oldest exchange rate used.
    #[schema(value_type = String, format = Date)]
    pub rates_date: chrono::NaiveDate,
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

/// `GET /api/stats/slicer-accuracy`: how far the slicer's grams were from
/// what the scale saw. Each pair is two weigh-ins of one of your spools
/// with only prints between them: the slicer said the prints' grams, the
/// scale saw the drop between the two readings. A pair with a quick
/// deduct, a correction or a refill between, or a print undone since, is
/// left out, as is one the slicer put under 20 g. A weigh-in taken while
/// one of the spool's prints ran is passed over, and one right after
/// another replaces it.
#[derive(Debug, Clone, Default, Serialize, utoipa::ToSchema)]
pub struct SlicerAccuracy {
    /// One per filament and printer, the largest difference first.
    pub rows: Vec<SlicerAccuracyRow>,
    /// Over every pair.
    pub total: SlicerAccuracyTotal,
    /// Pairs left out as bad readings: the scale saw under half or over
    /// twice what the slicer said, the empty spool's weight changed between
    /// the two weigh-ins, or a reading was at or under the empty spool.
    pub skipped: i64,
}

/// The pairs of one filament on one printer.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct SlicerAccuracyRow {
    pub filament_id: Uuid,
    /// Like "Bambu Lab PLA Basic · Black".
    pub name: String,
    pub color_hex: Option<String>,
    /// Null when a pair's prints came from more than one printer, or from
    /// none (logged by hand).
    pub printer_id: Option<Uuid>,
    pub printer_name: Option<String>,
    pub pairs: i64,
    /// The weigh-ins the pairs were made from. Pairs in a row share one.
    pub weigh_ins: i64,
    /// Grams the slicer said.
    pub slicer_g: Decimal,
    /// Grams the scale saw.
    pub scale_g: Decimal,
    /// How far the scale was from the slicer, weighted by grams: `+6` when
    /// the scale saw 6% more than the slicer said.
    pub percent: Decimal,
}

/// Every pair together.
#[derive(Debug, Clone, Default, Serialize, utoipa::ToSchema)]
pub struct SlicerAccuracyTotal {
    pub pairs: i64,
    pub weigh_ins: i64,
    pub slicer_g: Decimal,
    pub scale_g: Decimal,
    /// Null when there are no pairs.
    pub percent: Option<Decimal>,
}
