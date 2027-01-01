use super::{OrderStatus, PrintFailureReason, PrintOutcome, PrintSlotStatus};
use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use uuid::Uuid;

/// A print logged from the slicer or a connected printer, with the filament slots it used.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct Print {
    pub id: Uuid,
    pub name: String,
    pub slicer: Option<String>,
    pub printer_preset: Option<String>,
    /// When the record was made: the slice uploaded, or the print logged.
    pub created_at: DateTime<Utc>,
    /// When it started printing, if a connected printer was seen running it.
    pub started_at: Option<DateTime<Utc>>,
    /// When it finished, or was marked printed. None while it waits to be
    /// printed. Prints are listed, and counted into months, by this.
    pub finished_at: Option<DateTime<Utc>>,
    /// Sliced but not printed yet: it takes no filament until a connected
    /// printer reports it or it's marked printed, and goes after 7 days.
    pub awaiting_print: bool,
    /// The connected printer that reported it; None for a slicer upload.
    pub printer_id: Option<Uuid>,
    pub printer_name: Option<String>,
    /// The project it was for, if any.
    pub project_id: Option<Uuid>,
    pub project_name: Option<String>,
    /// The model from the library it printed, if any.
    pub model_id: Option<Uuid>,
    pub model_name: Option<String>,
    pub outcome: PrintOutcome,
    /// Why it failed, if that was said. Always None for a success.
    pub failure_reason: Option<PrintFailureReason>,
    /// A short note on how it failed.
    pub failure_note: Option<String>,
    /// How long it ran (or the slicer's estimate), in seconds.
    pub duration_s: Option<i32>,
    /// What that time cost in electricity, in `power_currency`; None
    /// without a time, the printer's watts, or a rate in Settings.
    pub power_cost: Option<Decimal>,
    pub power_currency: Option<String>,
    /// The energy it took, in Wh, at the watts its printer drew when it
    /// was logged. None without a time or the printer's watts.
    pub power_wh: Option<Decimal>,
    /// How many photos it has of how it came out.
    pub photo_count: i64,
    /// How many pieces it made, as you set it. An order's share of the
    /// print is its linked pieces out of these; None charges the order the
    /// whole print.
    pub pieces: Option<i32>,
    /// The objects on its plate that Rollcall found (the print's 3MF,
    /// Klipper's objects, a library model's one sliced plate), less any
    /// skipped: a suggestion for `pieces`, which it doesn't set.
    pub objects: Option<i32>,
    /// How many objects were skipped while it printed.
    pub objects_skipped: i32,
    /// With objects skipped, the grams it used less than sliced, if known:
    /// for Bambu Lab an estimate of what the skipped objects didn't use
    /// (see `skipped_at`), for Klipper what the whole print really used
    /// less than the slicer said.
    pub skipped_grams: Option<Decimal>,
    /// The percent the first object was skipped at, when the printer said
    /// (Bambu Lab). `skipped_grams` is then an estimate from it.
    pub skipped_at: Option<i32>,
    pub slots: Vec<PrintSlot>,
    /// Two or more of its slots use spools of one filament from different
    /// lots, so their color may differ. Only spools with a lot number count.
    pub mixed_lots: bool,
    /// Each filament that does, with its lots. Empty when `mixed_lots` is false.
    pub mixed_lot_filaments: Vec<MixedLot>,
    /// The order items it counts toward, whatever the order's status. Only
    /// your own orders are listed.
    pub orders: Vec<PrintOrder>,
}

/// A filament a print uses from spools of different lots.
#[derive(Debug, Clone, PartialEq, Serialize, utoipa::ToSchema)]
pub struct MixedLot {
    pub filament_id: Uuid,
    /// Like "Bambu Lab PLA Basic · Black".
    pub name: String,
    /// The lot numbers, trimmed, in slot order; one of each.
    pub lots: Vec<String>,
}

/// An order item a print counts toward.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct PrintOrder {
    pub order_id: Uuid,
    /// The order's number, as in #12.
    pub number: i32,
    pub status: OrderStatus,
    pub item_id: Uuid,
    pub description: String,
}

/// `PUT /api/prints/{id}`: what it was for and how it went.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct UpdatePrint {
    pub project_id: Option<Uuid>,
    pub outcome: PrintOutcome,
    /// Why it failed. Left out, it stays; null clears it. Ignored, and
    /// cleared, when `outcome` is a success.
    #[serde(default, deserialize_with = "present")]
    pub failure_reason: Option<Option<PrintFailureReason>>,
    /// A note on how it failed, at most 500 characters. Left out, it
    /// stays; null or blank clears it. Cleared with a success too.
    #[serde(default, deserialize_with = "present")]
    pub failure_note: Option<Option<String>>,
    /// How long it ran. Left out, it stays; null clears it.
    #[serde(default, deserialize_with = "present")]
    pub duration_s: Option<Option<i32>>,
    /// How many pieces it made, 1 to 100000. Left out, it stays; null
    /// clears it.
    #[serde(default, deserialize_with = "present")]
    pub pieces: Option<Option<i32>>,
}

/// A field that was sent, even as null, as `Some`.
pub(crate) fn present<'de, D, T>(d: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(d).map(Some)
}

/// A group of prints, to see what one thing took and cost.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct Project {
    pub id: Uuid,
    pub name: String,
    pub notes: Option<String>,
    pub archived: bool,
    pub created_at: DateTime<Utc>,
    pub print_count: i64,
    pub failed_count: i64,
    /// Filament taken from spools for its prints.
    pub grams: Decimal,
    /// What that filament cost, by currency; spools without a price add nothing.
    pub costs: BTreeMap<String, Decimal>,
    /// Hours its prints ran, of those with a known time.
    pub hours: Decimal,
    /// What they cost in electricity, in `power_currency`.
    pub power_cost: Option<Decimal>,
    pub power_currency: Option<String>,
}

/// `POST /api/projects` and `PUT /api/projects/{id}`.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct NewProject {
    pub name: String,
    pub notes: Option<String>,
    #[serde(default)]
    pub archived: bool,
}

/// One filament a print used, and the spool it was taken from.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct PrintSlot {
    #[serde(skip)]
    pub print_id: Uuid,
    pub slot: i16,
    /// None for a print a printer reported whose file couldn't be read,
    /// until you enter it.
    pub grams: Option<Decimal>,
    pub profile_name: Option<String>,
    pub filament_type: Option<String>,
    pub color_hex: Option<String>,
    pub status: PrintSlotStatus,
    pub spool_id: Option<Uuid>,
    pub weight_event_id: Option<i64>,
    /// For a print a printer reported without its grams: the printer's
    /// slot this filament came from (see `Tray::slot`), and what a person
    /// calls it, like "AMS 2 · slot 3".
    pub printer_slot: Option<i16>,
    pub printer_slot_label: Option<String>,
    /// The grams the printer's own count suggests while `grams` isn't
    /// known: the percent an AMS says the spool lost over the print. An
    /// estimate to show and confirm; nothing is taken off a spool by it.
    pub estimated_grams: Option<Decimal>,
    /// For the part of a filament that a second spool gave after the first
    /// ran out partway: the slot it was split from. Its grams and that
    /// slot's add up to what the filament used. The parts of one filament
    /// are listed together, in the order they were printed.
    pub split_from: Option<i16>,
    /// For a waiting filament whose spool the printer showed running out:
    /// the percent of the print it was at. An estimate to confirm with
    /// `POST /api/prints/{id}/slots/{slot}/split`, or to turn down with
    /// `DELETE /api/prints/{id}/slots/{slot}/ran-out`; nothing is taken off
    /// a spool by it. `spool_id` is then the spool that finished the print,
    /// when that is known.
    pub ran_out_at: Option<i16>,
    /// The percent the spool put in then ran out at too, when it did. After
    /// the split it is on the new part, which can be split again there.
    pub ran_out_again_at: Option<i16>,
    /// With `ran_out_at`, the spool that ran out, when that is known.
    pub ran_out_spool_id: Option<Uuid>,
    /// The Rollcall filament this slicer preset is known to be, if any.
    pub profile_filament_id: Option<Uuid>,
    /// The spool, for showing it without another request. None once the
    /// spool is deleted: `used` still says what it was.
    pub spool: Option<PrintSpool>,
    /// The filament it was taken from, while that filament exists.
    pub filament_id: Option<Uuid>,
    /// What the filament was when it was taken, kept as it was then: it
    /// stays after the spool and the filament are deleted or renamed.
    pub used: Option<UsedFilament>,
    /// What the slot's grams cost when they were taken, in `currency`, at
    /// the spool's price then. None for a spool without a price.
    pub cost: Option<Decimal>,
    pub currency: Option<String>,
}

/// What a slot's filament was when it was taken from its spool.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct UsedFilament {
    pub brand_name: String,
    pub material_code: String,
    pub color_name: String,
    pub color_hex: Option<String>,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct PrintSpool {
    pub label_code: Option<String>,
    /// The spool's filament now.
    pub filament_id: Uuid,
    pub lot_number: Option<String>,
    pub brand_name: String,
    pub material_code: String,
    pub product_name: Option<String>,
    pub color_name: String,
    pub color_hex: Option<String>,
    pub remaining_weight_g: Decimal,
    /// What the slot's grams cost when they were taken; `None` without a
    /// price. The same as the slot's own `cost`.
    pub cost: Option<Decimal>,
    pub currency: String,
}

/// `GET /api/prints`.
#[derive(Debug, Clone, Default, Deserialize, utoipa::IntoParams)]
pub struct PrintFilter {
    /// Only prints with a slot that still needs a spool.
    #[serde(default)]
    pub pending: bool,
    /// Only the prints of this project.
    pub project_id: Option<Uuid>,
    /// Only the prints of this model.
    pub model_id: Option<Uuid>,
    /// Only prints done on one of these printers; comma-separated ids.
    /// With `no_printer`, a print on any of them or on none matches.
    #[serde(default, deserialize_with = "super::spool::comma_list")]
    #[param(value_type = Option<String>)]
    pub printer_id: Vec<Uuid>,
    /// Only prints with no printer: logged by hand, from a G-code file, or
    /// on a printer since removed.
    #[serde(default)]
    pub no_printer: bool,
    /// How many to return: 50 unless given, at most 500. For the ones
    /// after those, send the answer's `X-Next-Cursor` back as `cursor`.
    pub limit: Option<i64>,
}

/// `PUT /api/prints/{id}/slots/{slot}`: take it from a spool, or skip it.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct AssignSlot {
    pub spool_id: Option<Uuid>,
    #[serde(default)]
    pub skip: bool,
    /// Remember the slot's slicer preset as this spool's filament, so the
    /// next print with it is logged by itself. Defaults to true.
    pub remember: Option<bool>,
    /// The grams it used, for a slot that doesn't have them yet (or to
    /// correct a pending one). Alone, it only sets them.
    pub grams: Option<Decimal>,
    /// `false`: refuse, with the code `would_empty`, when the spool holds
    /// less than the slot's grams. Left out or `true`: take what's there.
    #[serde(default)]
    pub allow_empty: Option<bool>,
}

/// `POST /api/prints/{id}/slots/{slot}/split`: a spool ran out partway and
/// another finished the print. What the filament took is given back, then
/// each spool gives its own part.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct SplitSlot {
    /// The spool that ran out. Left out, the one the filament was taken
    /// from; needed for a filament that waits for its spool.
    pub ran_out_spool_id: Option<Uuid>,
    /// The spool that finished the print.
    pub finished_spool_id: Uuid,
    /// The grams the spool that finished it gave: more than 0 and less than
    /// the filament's grams. The one that ran out gave the rest.
    pub finished_grams: Decimal,
    /// The grams the filament used in all, for one that doesn't have them
    /// yet.
    pub grams: Option<Decimal>,
    /// Whether the spool that ran out is empty now: what Rollcall still had
    /// on it goes, as a correction and not as filament the print used. Of an
    /// entry of several spools, only the one in use. Defaults to true.
    pub emptied: Option<bool>,
    /// For a filament that waits for its spool: remember its slicer preset
    /// as the filament of the spool that ran out. Defaults to true.
    pub remember: Option<bool>,
}

/// `POST /api/prints/by-hand`: a print logged without a slicer's file, of
/// one filament or several.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct ByHandPrint {
    pub name: Option<String>,
    pub filaments: Vec<ByHandFilament>,
    /// As for `POST /api/spools/{id}/weight`: `false` refuses, with the code
    /// `would_empty` and the `spool_id` it is about, when a spool holds less
    /// than its grams.
    #[serde(default)]
    pub allow_empty: Option<bool>,
}

/// One filament of a print logged by hand: the spool and the grams it gave.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct ByHandFilament {
    pub spool_id: Uuid,
    pub grams: Decimal,
}

/// `PUT /api/slicer-profiles`: this slicer preset is this filament.
#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct SlicerProfile {
    pub name: String,
    /// The color, as `#RRGGBB`, this preset is the filament in; empty for
    /// any color. Set when you pick a spool for a print; a preset exported
    /// from Rollcall is for any color.
    #[serde(default)]
    pub color_hex: String,
    pub filament_id: Uuid,
}

/// Filament a project is planned to need, against what's in stock.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct PlannedFilament {
    pub filament_id: Uuid,
    /// Planned grams.
    pub grams: Decimal,
    pub brand_name: String,
    pub material_code: String,
    pub product_name: Option<String>,
    pub color_name: String,
    pub color_hex: Option<String>,
    /// Taken from its spools by the project's prints so far.
    pub used_g: Decimal,
    /// Left on your spools of it that aren't used up.
    pub in_stock_g: Decimal,
    /// Grams more than you have for what's still to print; zero when you have enough.
    pub short_g: Decimal,
}

/// One line of `PUT /api/projects/{id}/filaments`.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct PlanFilament {
    pub filament_id: Uuid,
    pub grams: Decimal,
}
