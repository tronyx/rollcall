use super::{
    AcquisitionKind, ExtraColors, Finish, LocationKind, MultiColor, NewFilament, SpoolStatus,
    WeightEventKind,
};
use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// One spool as shown in the inventory list: spool fields plus the joined
/// filament, brand, material and location names needed for cards and filters.
#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct SpoolView {
    pub id: Uuid,
    pub label_code: Option<String>,
    pub status: SpoolStatus,
    #[sqlx(try_from = "crate::db::Dec")]
    pub initial_weight_g: Decimal,
    #[sqlx(try_from = "crate::db::Dec")]
    pub remaining_weight_g: Decimal,
    #[sqlx(try_from = "crate::db::OptDec")]
    pub tare_weight_g: Option<Decimal>,
    /// A refill: filament without a spool of its own.
    pub is_refill: bool,
    /// Starred, to find it quickly.
    pub favorite: bool,
    /// How many spools this entry tracks. `initial_weight_g` and
    /// `remaining_weight_g` are totals across all of them.
    #[sqlx(try_from = "i32")]
    pub spool_count: u32,
    /// One spool's net weight: `initial_weight_g / spool_count`. Computed.
    #[sqlx(skip)]
    pub spool_weight_g: Decimal,
    /// Spools not used up yet, counting a started one. Computed after loading.
    #[sqlx(skip)]
    pub spools_left: u32,
    /// Computed after loading (`repo::spools`).
    #[sqlx(skip)]
    pub remaining_pct: Decimal,
    pub is_low_stock: bool,
    #[sqlx(try_from = "crate::db::OptDec")]
    pub purchase_price: Option<Decimal>,
    pub currency: String,
    pub purchase_date: Option<NaiveDate>,
    pub vendor: Option<String>,
    pub acquisition: AcquisitionKind,
    pub discounted: bool,
    pub discount_note: Option<String>,
    pub lot_number: Option<String>,
    /// The RFID tag a printer reads on the spool, linked by itself the
    /// first time it's in a slot (a Bambu Lab spool's tray UUID).
    pub printer_tag: Option<String>,
    /// The serial numbers (UIDs) of the NFC tags on it, in upper-case hex
    /// with no separators, oldest first. Computed.
    #[sqlx(skip)]
    pub tag_uids: Vec<String>,
    pub opened_at: Option<DateTime<Utc>>,
    pub last_dried_at: Option<DateTime<Utc>>,
    pub emptied_at: Option<DateTime<Utc>>,
    /// When it was last seen where Rollcall says it is: confirmed in a
    /// stocktake, or weighed. `None`: never.
    pub last_checked_at: Option<DateTime<Utc>>,
    pub notes: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,

    pub filament_id: Uuid,
    pub product_name: Option<String>,
    pub color_name: String,
    pub color_hex: Option<String>,
    pub color_hex_secondary: Option<String>,
    /// Every color of the filament in order, the two above included. Computed.
    #[sqlx(skip)]
    pub color_hexes: Vec<String>,
    #[serde(skip)]
    #[sqlx(try_from = "Option<String>")]
    pub extra_color_hexes: ExtraColors,
    /// How several colors are carried; `None` when unknown or one color.
    pub multi_color: Option<MultiColor>,
    /// How the filament looks printed; `None` when unknown.
    pub finish: Option<Finish>,
    /// HueForge transmission distance (mm), which says how see-through it is.
    #[sqlx(try_from = "crate::db::OptDec")]
    pub td_value: Option<Decimal>,
    #[sqlx(try_from = "crate::db::Dec")]
    pub diameter_mm: Decimal,
    pub image_url: Option<String>,
    pub brand_id: Uuid,
    pub brand_name: String,
    pub material_id: Uuid,
    pub material_code: String,
    pub location_id: Option<Uuid>,
    pub location_name: Option<String>,
    pub location_kind: Option<LocationKind>,
    /// What you may do with it: `owner`, or `edit` / `view` in a shared location.
    pub access: String,
    /// The owner's username, when the spool isn't yours.
    pub owner_username: Option<String>,
    #[serde(skip)]
    pub owner_id: Uuid,
    /// The owner's custom fields, each with this spool's value or null.
    #[sqlx(skip)]
    pub custom: Vec<super::CustomValue>,
    /// Abrasive filament: the filament's own flag, else its material's.
    pub is_abrasive: bool,
    /// Days its material stays dry once open.
    #[serde(skip)]
    pub dry_after_days: Option<i32>,
    /// The filament's density, else its material's.
    #[serde(skip)]
    #[sqlx(try_from = "crate::db::OptDec")]
    pub density_g_cm3: Option<Decimal>,
    /// When an open spool is due for drying: its material's days after it
    /// was last dried or opened. `None` for sealed or used-up spools, and
    /// materials without a drying reminder. Computed.
    #[sqlx(skip)]
    pub dry_by: Option<DateTime<Utc>>,
    /// `dry_by` has passed. Computed.
    #[sqlx(skip)]
    pub needs_drying: bool,
    /// Metres of filament left, from the density and diameter. Computed.
    #[sqlx(skip)]
    pub remaining_length_m: Option<Decimal>,
    /// The printer slots it's in. Filament only comes off a spool that's
    /// in one; one in none is on the shelf. Computed.
    #[sqlx(skip)]
    pub in_printers: Vec<SpoolInPrinter>,
}

/// A printer slot a spool is in.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct SpoolInPrinter {
    pub printer_id: Uuid,
    pub printer_name: String,
    pub slot: i16,
}

/// Query-string filters for `GET /api/spools`. Material, brand, location,
/// printer, status and finish each take one value or several separated by
/// commas (`status=active,drying`), and a spool matches when it has any of
/// them.
#[derive(Debug, Clone, Default, Deserialize, utoipa::IntoParams)]
pub struct SpoolFilter {
    /// Free text: every word must be in the brand, material, color, product,
    /// label code, lot number, notes, location or the name of a printer the
    /// spool is loaded in, in any order.
    pub q: Option<String>,
    /// Material codes, e.g. `PETG`. Each matches the exact code.
    #[serde(default, deserialize_with = "comma_list")]
    #[param(value_type = Option<String>)]
    pub material: Vec<String>,
    /// Material codes or families (`PLA` also finds `PLA-SILK`), comma-separated.
    #[serde(default, deserialize_with = "comma_list")]
    #[param(value_type = Option<String>)]
    pub material_family: Vec<String>,
    /// Brand ids, comma-separated.
    #[serde(default, deserialize_with = "comma_list")]
    #[param(value_type = Option<String>)]
    pub brand_id: Vec<Uuid>,
    /// Only spools of this filament.
    pub filament_id: Option<Uuid>,
    /// In these locations, or in a location inside one of them, and in no
    /// printer slot; comma-separated ids. With `printer_id` or
    /// `no_location`, a spool in any of the places matches.
    #[serde(default, deserialize_with = "comma_list")]
    #[param(value_type = Option<String>)]
    pub location_id: Vec<Uuid>,
    /// In no location and no printer slot.
    #[serde(default)]
    pub no_location: bool,
    /// Loaded in a slot of one of these printers; comma-separated ids.
    #[serde(default, deserialize_with = "comma_list")]
    #[param(value_type = Option<String>)]
    pub printer_id: Vec<Uuid>,
    /// `sealed`, `active`, `drying`, `empty` or `archived`, comma-separated.
    /// Naming `empty` or `archived` shows those without `include_empty`.
    #[serde(default, deserialize_with = "comma_list")]
    #[param(value_type = Option<String>)]
    pub status: Vec<SpoolStatus>,
    /// Substring match on color name.
    pub color: Option<String>,
    #[serde(default)]
    pub low_stock: bool,
    /// Include empty and archived spools. Off by default.
    #[serde(default)]
    pub include_empty: bool,
    /// Only starred spools.
    #[serde(default)]
    pub favorite: bool,
    /// Only your own spools without a price, which the Value counts leave
    /// out: no purchase price, or no starting weight to share it over.
    #[serde(default)]
    pub no_price: bool,
    /// Only spools not checked (in a stocktake or by weighing) within your
    /// `stocktake_flag_months`, counting one never checked from when it was
    /// added. With that setting off, none.
    #[serde(default)]
    pub not_checked: bool,
    /// Only filaments with one of these finishes, e.g. `silk,matte`.
    #[serde(default, deserialize_with = "comma_list")]
    #[param(value_type = Option<String>)]
    pub finish: Vec<Finish>,
    /// Custom field filters, from `field.<id>=value` in the query string.
    #[serde(skip)]
    pub fields: Vec<(Uuid, String)>,
}

/// A query value of one or more items separated by commas; blanks are skipped.
pub(super) fn comma_list<'de, D, T>(d: D) -> Result<Vec<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: std::str::FromStr,
    T::Err: std::fmt::Display,
{
    let raw = Option::<String>::deserialize(d)?.unwrap_or_default();
    raw.split(',')
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(|v| v.parse::<T>().map_err(serde::de::Error::custom))
        .collect()
}

/// `POST /api/spools`. Give either `filament_id` (existing product) or
/// `filament` (inline new product, e.g. from the URL parser).
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct CreateSpool {
    pub filament_id: Option<Uuid>,
    pub filament: Option<NewFilament>,
    pub label_code: Option<String>,
    pub location_id: Option<Uuid>,
    #[serde(default = "default_status")]
    pub status: SpoolStatus,
    /// Net weight when full, across all `spool_count` spools.
    pub initial_weight_g: Decimal,
    /// What's left across all the spools. Defaults to `initial_weight_g`.
    pub remaining_weight_g: Option<Decimal>,
    pub tare_weight_g: Option<Decimal>,
    /// A refill: filament without a spool of its own.
    #[serde(default)]
    pub is_refill: bool,
    /// How many spools of it you have (1 to 999).
    #[serde(default = "one")]
    pub spool_count: u32,
    pub purchase_price: Option<Decimal>,
    pub currency: Option<String>,
    pub purchase_date: Option<NaiveDate>,
    pub vendor: Option<String>,
    /// Bought (the default), a gift, or another way.
    #[serde(default)]
    pub acquisition: AcquisitionKind,
    #[serde(default)]
    pub discounted: bool,
    /// What the discount was. Ignored unless `discounted`.
    pub discount_note: Option<String>,
    pub lot_number: Option<String>,
    pub notes: Option<String>,
    /// Box barcodes to link to the spool's filament once it's saved (the
    /// code you scanned, or a catalog size's codes), unless you've linked
    /// a code to another filament already. A code that isn't one is
    /// skipped. Nothing is linked for a spool saved for another owner.
    #[serde(default)]
    pub barcodes: Vec<String>,
}

fn one() -> u32 {
    1
}

pub const MAX_SPOOL_COUNT: u32 = 999;

fn default_status() -> SpoolStatus {
    SpoolStatus::Sealed
}

/// `PUT /api/spools/:id`. Replaces the editable fields. Remaining weight is
/// changed only through the weight endpoint so every change is logged.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct UpdateSpool {
    pub filament_id: Uuid,
    pub label_code: Option<String>,
    pub location_id: Option<Uuid>,
    pub status: SpoolStatus,
    pub initial_weight_g: Decimal,
    pub tare_weight_g: Option<Decimal>,
    /// A refill: filament without a spool of its own.
    #[serde(default)]
    pub is_refill: bool,
    /// Changing it adds or takes off whole spools of filament, logged as a
    /// correction.
    #[serde(default = "one")]
    pub spool_count: u32,
    pub purchase_price: Option<Decimal>,
    pub currency: String,
    pub purchase_date: Option<NaiveDate>,
    pub vendor: Option<String>,
    /// Bought (the default), a gift, or another way.
    #[serde(default)]
    pub acquisition: AcquisitionKind,
    #[serde(default)]
    pub discounted: bool,
    /// What the discount was. Ignored unless `discounted`.
    pub discount_note: Option<String>,
    pub lot_number: Option<String>,
    pub last_dried_at: Option<DateTime<Utc>>,
    pub notes: Option<String>,
}

/// `POST /api/spools/:id/weight`.
///
/// * `print`, `quick_adjust`, `correction`: send `delta_g` (negative = used).
/// * `weigh_in`: send `gross_reading_g` (scale reading incl. spool); the spool
///   must have a tare weight.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct WeightAdjustment {
    pub kind: WeightEventKind,
    pub delta_g: Option<Decimal>,
    pub gross_reading_g: Option<Decimal>,
    pub print_name: Option<String>,
    pub note: Option<String>,
    /// For a `correction` that undoes an event: that event's id. Undoing a
    /// print's event puts the print back too.
    #[serde(default)]
    pub undoes: Option<i64>,
    /// Whether this may use the spool up. Left out (a script, a scale, an
    /// older app), a deduction of more than is left takes what's there, as
    /// it always has. `false` asks first: such a deduction, or a weigh-in
    /// at or under the empty spool's weight, is refused with the code
    /// `would_empty` and changes nothing. `true` says the person was asked
    /// and meant it.
    #[serde(default)]
    pub allow_empty: Option<bool>,
    /// Who measured it; never read from a request, so what a person sends
    /// is always checked as typed.
    #[serde(skip)]
    pub measured: Measured,
}

/// Where a deduction's grams come from.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Measured {
    /// Typed by a person (or sent for one): an amount the spool could never
    /// have held is a slip of the finger, and is refused.
    #[default]
    ByHand,
    /// Read from a slicer's file or reported by a printer: a long print can
    /// outlast its spool, so it takes what's there.
    BySlicer,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct WeightEvent {
    pub id: i64,
    pub spool_id: Uuid,
    pub kind: WeightEventKind,
    #[sqlx(try_from = "crate::db::Dec")]
    pub delta_g: Decimal,
    #[sqlx(try_from = "crate::db::Dec")]
    pub weight_after_g: Decimal,
    #[sqlx(try_from = "crate::db::OptDec")]
    pub gross_reading_g: Option<Decimal>,
    pub print_name: Option<String>,
    pub note: Option<String>,
    pub created_at: DateTime<Utc>,
}

/// `POST /api/spools/{id}/move`: puts a spool in a location (or none) and,
/// in the same step, says what happens to the spools already there.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct MoveSpool {
    pub location_id: Option<Uuid>,
    /// What the spools already in `location_id` do. `leave` by default.
    #[serde(default)]
    pub occupants: Occupants,
    /// With `occupants: "move"`: where they go; left out, to no location.
    #[serde(default)]
    pub occupants_to: Option<Uuid>,
}

/// What happens to the spools in a location another spool moves into.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum Occupants {
    /// They stay, beside the one moving in.
    #[default]
    Leave,
    /// They go where the one moving in came from.
    Swap,
    /// They go to `occupants_to`.
    Move,
}

/// What a move did: the spool where it is now, and the spools that made
/// room for it, where they are now.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct MovedSpools {
    pub spool: SpoolView,
    pub moved_out: Vec<SpoolView>,
}

/// `POST /api/spools/batch`: one change to several spools.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct SpoolBatch {
    pub ids: Vec<Uuid>,
    #[serde(flatten)]
    pub action: BatchAction,
}

#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
#[schema(as = BatchChange)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum BatchAction {
    /// To a location, or none.
    Move {
        location_id: Option<Uuid>,
    },
    Status {
        status: SpoolStatus,
    },
    Favorite {
        favorite: bool,
    },
    Delete,
}

/// What a batch did: how many spools changed, and why any didn't.
#[derive(Debug, Clone, Default, Serialize, utoipa::ToSchema)]
pub struct BatchResult {
    pub changed: usize,
    pub failed: Vec<BatchFailure>,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct BatchFailure {
    pub id: Uuid,
    pub error: String,
}
