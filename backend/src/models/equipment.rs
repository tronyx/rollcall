use super::{AcquisitionKind, EquipmentCategory};
use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// A piece of equipment or an accessory, with its brand and printer names.
#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct Equipment {
    pub id: Uuid,
    pub category: EquipmentCategory,
    pub kind: Option<String>,
    pub name: String,
    pub brand_id: Option<Uuid>,
    pub brand_name: Option<String>,
    pub printer_id: Option<Uuid>,
    pub printer_name: Option<String>,
    pub model: Option<String>,
    pub quantity: i32,
    /// How many to keep: fewer than this and it's running low. Null keeps
    /// no minimum.
    pub keep_at_least: Option<i32>,
    /// Not retired, with a minimum, and fewer than it.
    #[sqlx(skip)]
    pub running_low: bool,
    pub retired: bool,
    pub acquisition: AcquisitionKind,
    pub acquired_on: Option<NaiveDate>,
    pub acquired_from: Option<String>,
    #[sqlx(try_from = "crate::db::OptDec")]
    pub price: Option<Decimal>,
    pub currency: String,
    pub discounted: bool,
    pub discount_note: Option<String>,
    pub notes: Option<String>,
    /// A nozzle's (or hotend's) diameter.
    #[sqlx(try_from = "crate::db::OptDec")]
    pub nozzle_diameter_mm: Option<Decimal>,
    /// A build plate's surface, like "Textured PEI".
    pub plate_surface: Option<String>,
    /// A nozzle's material: hardened (true) or not (false); null when it
    /// isn't a nozzle or isn't said. Installed on a printer, a nozzle that
    /// says sets the printer's Hardened nozzle and nozzle size.
    pub nozzle_hardened: Option<bool>,
    /// With a `printer_id`: on that printer now (true), or kept for it as a
    /// spare or an alternative (false). Always false without a printer.
    pub installed: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    /// The first photo, for the card: `/api/photos/{id}/file`.
    #[sqlx(skip)]
    pub photo_url: Option<String>,
    /// The first photo, which `photo_url` points at.
    #[serde(skip)]
    pub photo_id: Option<Uuid>,
}

/// `POST /api/equipment` and `PUT /api/equipment/{id}`. The brand is given by
/// name and created if it's new, like a filament's.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct SaveEquipment {
    pub category: EquipmentCategory,
    pub kind: Option<String>,
    pub name: String,
    pub brand_name: Option<String>,
    pub printer_id: Option<Uuid>,
    pub model: Option<String>,
    #[serde(default = "one")]
    pub quantity: i32,
    /// At least 1. Fewer than this and it's running low; leave out for no
    /// minimum.
    #[serde(default)]
    pub keep_at_least: Option<i32>,
    #[serde(default)]
    pub retired: bool,
    #[serde(default)]
    pub acquisition: AcquisitionKind,
    pub acquired_on: Option<NaiveDate>,
    pub acquired_from: Option<String>,
    pub price: Option<Decimal>,
    /// Defaults to the instance's default currency.
    pub currency: Option<String>,
    #[serde(default)]
    pub discounted: bool,
    pub discount_note: Option<String>,
    pub notes: Option<String>,
    #[serde(default)]
    pub nozzle_diameter_mm: Option<Decimal>,
    #[serde(default)]
    pub plate_surface: Option<String>,
    /// For a nozzle: hardened or not. Leave out for anything else.
    #[serde(default)]
    pub nozzle_hardened: Option<bool>,
    /// On the printer now, rather than a spare for it. Needs `printer_id`.
    #[serde(default)]
    pub installed: bool,
}

fn one() -> i32 {
    1
}

impl Equipment {
    /// Not retired, with a minimum, and fewer than it.
    pub fn is_running_low(&self) -> bool {
        !self.retired && self.keep_at_least.is_some_and(|k| self.quantity < k)
    }
}

/// Query-string filters for `GET /api/equipment`.
#[derive(Debug, Clone, Default, Deserialize, utoipa::IntoParams)]
pub struct EquipmentFilter {
    #[param(inline)]
    pub category: Option<EquipmentCategory>,
    pub brand_id: Option<Uuid>,
    /// A printer's id, or `none` for items not tied to a printer.
    pub printer: Option<String>,
    /// Free text over name, kind, model, brand and notes.
    pub q: Option<String>,
    /// Include retired items. Off by default.
    #[serde(default)]
    pub include_retired: bool,
}
