use super::{Access, LocationKind, ShareAccess};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct Brand {
    pub id: Uuid,
    pub name: String,
    pub website: Option<String>,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct Material {
    pub id: Uuid,
    pub code: String,
    pub display_name: String,
    pub family: String,
    #[sqlx(try_from = "crate::db::OptDec")]
    pub density_g_cm3: Option<Decimal>,
    pub default_drying_temp_c: Option<i16>,
    pub default_drying_time_min: Option<i32>,
    pub is_abrasive: bool,
    pub default_nozzle_temp_min_c: Option<i16>,
    pub default_nozzle_temp_max_c: Option<i16>,
    pub default_bed_temp_min_c: Option<i16>,
    pub default_bed_temp_max_c: Option<i16>,
    /// Days an opened spool stays dry enough; `None`: no drying reminder.
    pub dry_after_days: Option<i32>,
    /// How many filaments, of every account, are of this material. One in
    /// use can't be removed.
    pub filament_count: i64,
}

/// `PUT /api/materials/{id}` (admins): its name, and the defaults new
/// filaments start from. `code` and `family` change only when sent.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct MaterialDefaults {
    #[serde(default)]
    pub code: Option<String>,
    #[serde(default)]
    pub family: Option<String>,
    pub display_name: String,
    pub density_g_cm3: Option<Decimal>,
    pub default_drying_temp_c: Option<i16>,
    pub default_drying_time_min: Option<i32>,
    #[serde(default)]
    pub is_abrasive: bool,
    pub default_nozzle_temp_min_c: Option<i16>,
    pub default_nozzle_temp_max_c: Option<i16>,
    pub default_bed_temp_min_c: Option<i16>,
    pub default_bed_temp_max_c: Option<i16>,
    pub dry_after_days: Option<i32>,
}

/// `POST /api/materials` (admins): a material by its code, like `PCTG`.
/// What is left out is worked out from the code: its family, whether it is
/// abrasive, and the defaults of the material its family is named after.
#[derive(Debug, Clone, Default, Deserialize, utoipa::ToSchema)]
pub struct NewMaterial {
    pub code: String,
    #[serde(default)]
    pub display_name: Option<String>,
    #[serde(default)]
    pub family: Option<String>,
    #[serde(default)]
    pub density_g_cm3: Option<Decimal>,
    #[serde(default)]
    pub default_drying_temp_c: Option<i16>,
    #[serde(default)]
    pub default_drying_time_min: Option<i32>,
    #[serde(default)]
    pub is_abrasive: Option<bool>,
    #[serde(default)]
    pub default_nozzle_temp_min_c: Option<i16>,
    #[serde(default)]
    pub default_nozzle_temp_max_c: Option<i16>,
    #[serde(default)]
    pub default_bed_temp_min_c: Option<i16>,
    #[serde(default)]
    pub default_bed_temp_max_c: Option<i16>,
    #[serde(default)]
    pub dry_after_days: Option<i32>,
}

/// A reusable spool a refill goes on, and what it weighs empty.
#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct ReusableSpool {
    pub id: Uuid,
    pub name: String,
    #[sqlx(try_from = "crate::db::Dec")]
    pub weight_g: Decimal,
}

/// `POST /api/reusable-spools` and `PUT /api/reusable-spools/{id}` (admins).
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct NewReusableSpool {
    pub name: String,
    pub weight_g: Decimal,
}

/// An empty spool weight from the built-in spoolz list (public domain, from
/// github.com/jtrmal/spoolz), offered as a suggestion for regular spools.
#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct KnownSpool {
    pub name: String,
    pub weight_g: Decimal,
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct Location {
    pub id: Uuid,
    pub name: String,
    pub kind: LocationKind,
    pub description: Option<String>,
    pub sort_order: i32,
    /// `owner` for your own locations, else what its owner shared with you.
    pub access: Access,
    /// The owner's username, for a location shared with you.
    pub owner_username: Option<String>,
    /// How many accounts you shared it with (your own locations only).
    pub share_count: i64,
    /// The location this one sits in, such as the shelf a dry box is on.
    pub parent_id: Option<Uuid>,
    /// How many spools fit, if you said.
    pub capacity: Option<i32>,
    /// Spools in it now (not counting the locations inside it), each roll
    /// counted, leaving out empty and archived ones and those loaded in a
    /// printer slot.
    #[sqlx(skip)]
    pub spools_here: u32,
    /// Spools whose location this is (not counting the locations inside it)
    /// that are loaded in a slot of their owner's printers now, each roll
    /// counted. `spools_here` leaves them out.
    #[sqlx(skip)]
    pub spools_in_printers: u32,
    /// Whether this is your Shelf, where new spools and spools out of a
    /// printer go. It can't be deleted or put inside another location.
    #[sqlx(skip)]
    pub is_shelf: bool,
}

/// An account a location is shared with.
#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct LocationShare {
    pub user_id: Uuid,
    pub username: String,
    pub access: ShareAccess,
}

/// `PUT /api/locations/{id}/shares`: share with an account by username.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct ShareLocation {
    pub username: String,
    pub access: ShareAccess,
}

#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct NewLocation {
    pub name: String,
    #[serde(default = "default_location_kind")]
    pub kind: LocationKind,
    pub description: Option<String>,
    #[serde(default)]
    pub sort_order: i32,
    #[serde(default)]
    pub parent_id: Option<Uuid>,
    #[serde(default)]
    pub capacity: Option<i32>,
}

/// `POST /api/locations/batch`: `count` locations named "{name} {n}",
/// numbered from `start` (1 by default), each one alike otherwise.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct NewLocations {
    #[serde(flatten)]
    pub location: NewLocation,
    pub count: i32,
    pub start: Option<i32>,
}

/// `PUT /api/locations/order`: your locations in the order to show them.
/// Usually the ones that share a parent, after one was dragged.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct LocationOrder {
    pub ids: Vec<Uuid>,
}

fn default_location_kind() -> LocationKind {
    LocationKind::Other
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct Printer {
    pub id: Uuid,
    pub name: String,
    pub model: Option<String>,
    #[sqlx(try_from = "crate::db::Dec")]
    pub nozzle_diameter_mm: Decimal,
    pub is_default: bool,
    pub notes: Option<String>,
    /// Hardened steel (or similar) nozzle, fit for abrasive filament.
    pub hardened_nozzle: bool,
    /// What it draws while printing, in watts, for the power a print costs.
    pub power_w: Option<i32>,
    /// The nozzles of the tools after the first, on a printer with more
    /// than one (IDEX, a tool changer). `nozzle_diameter_mm` is tool 0's.
    #[sqlx(skip)]
    pub extra_nozzles: Vec<ToolNozzle>,
    /// How many filament slots it has (an AMS's 4), for loading spools by
    /// hand when Rollcall isn't connected to it. None: one for each tool.
    pub filament_slots: Option<i32>,
    /// How big a print it takes, in mm: width, depth and height. None when
    /// not set.
    pub build_x_mm: Option<i32>,
    pub build_y_mm: Option<i32>,
    pub build_z_mm: Option<i32>,
    /// The spools loaded in its slots, by slot.
    #[sqlx(skip)]
    pub loaded: Vec<LoadedSpool>,
    /// Your own picture of it, at `/api/photos/{id}/file`. None: the app
    /// shows a drawing of its model.
    #[sqlx(skip)]
    pub photo_url: Option<String>,
}

/// A spool in one of a printer's slots, with what to call it.
#[derive(Debug, Clone, PartialEq, Serialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct LoadedSpool {
    pub slot: i16,
    pub spool_id: Uuid,
    /// Brand, material and color, such as "Bambu Lab PLA Jade White".
    pub name: String,
    pub color_hex: Option<String>,
}

/// The nozzle on one of a printer's tools.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct ToolNozzle {
    /// The tool's index: T1 is 1. Tool 0 is the printer's own nozzle.
    pub tool: i16,
    #[sqlx(try_from = "crate::db::Dec")]
    pub diameter_mm: Decimal,
}

/// `POST /api/printers` and `PUT /api/printers/{id}`.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct NewPrinter {
    pub name: String,
    pub model: Option<String>,
    #[serde(default = "default_nozzle")]
    pub nozzle_diameter_mm: Decimal,
    /// Making one printer the default clears it on the others.
    #[serde(default)]
    pub is_default: bool,
    pub notes: Option<String>,
    #[serde(default)]
    pub hardened_nozzle: bool,
    #[serde(default)]
    pub power_w: Option<i32>,
    /// The nozzles of tools 1 and up. Left out, they stay as they are; a
    /// list, even an empty one, replaces them.
    #[serde(default)]
    pub extra_nozzles: Option<Vec<ToolNozzle>>,
    /// How many filament slots it has, 1 to 32; left out, one for each tool.
    #[serde(default)]
    pub filament_slots: Option<i32>,
    /// Its build volume in mm: all three, or none.
    #[serde(default)]
    pub build_x_mm: Option<i32>,
    #[serde(default)]
    pub build_y_mm: Option<i32>,
    #[serde(default)]
    pub build_z_mm: Option<i32>,
}

fn default_nozzle() -> Decimal {
    Decimal::new(40, 2)
}

/// Your own settings.
#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct AppSettings {
    #[sqlx(try_from = "crate::db::Dec")]
    pub low_stock_threshold_g: Decimal,
    pub default_currency: String,
    /// What a kWh costs, in `default_currency`; None leaves power out of costs.
    #[sqlx(try_from = "crate::db::OptDec")]
    #[serde(default)]
    pub electricity_rate: Option<Decimal>,
    /// A spool's humidity reading over this, in percent, is told through
    /// your notifications; None tells none.
    #[sqlx(try_from = "crate::db::OptDec")]
    #[serde(default)]
    pub humidity_alert_pct: Option<Decimal>,
    /// The grams the two quick-deduct buttons take (10 and 50 to start
    /// with). Always set in an answer; left out of an update, they stay.
    #[sqlx(try_from = "crate::db::OptDec")]
    #[serde(default)]
    pub quick_deduct_1_g: Option<Decimal>,
    #[sqlx(try_from = "crate::db::OptDec")]
    #[serde(default)]
    pub quick_deduct_2_g: Option<Decimal>,
    /// Whether a filament's page offers to share it with the Rollcall
    /// filament database (on to start with). Always set in an answer; left
    /// out of an update, it stays.
    #[serde(default)]
    pub share_filaments: Option<bool>,
    /// After how many months a spool not checked in a stocktake or by
    /// weighing is flagged: 3, 6 (to start with) or 12, or null for never.
    /// Left out of an update, it stays.
    #[serde(default, deserialize_with = "super::print::present")]
    #[sqlx(try_from = "Option<i32>")]
    #[schema(value_type = Option<i32>)]
    pub stocktake_flag_months: Option<Option<i32>>,
}
