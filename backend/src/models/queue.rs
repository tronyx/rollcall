use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// A model waiting in the print queue, with how many copies are wanted and
/// how many are done.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct QueueEntry {
    pub id: Uuid,
    pub model_id: Uuid,
    pub model_name: String,
    /// `/api/models/{id}/thumbnail`, or None without one.
    pub thumbnail_url: Option<String>,
    /// The plate of its 3MF to print, or None for all of them.
    pub plate: Option<i32>,
    pub copies: i32,
    /// Copies done: the ones counted by hand, then prints of the model
    /// finished since it was queued. At most `copies`.
    pub done: i32,
    /// Copies you counted by hand, for ones printed before or elsewhere.
    pub done_by_hand: i32,
    pub printer_id: Option<Uuid>,
    pub printer_name: Option<String>,
    pub position: i32,
    pub note: Option<String>,
    pub created_at: DateTime<Utc>,
    /// The slicer's estimate for one copy, in seconds, if its 3MF says.
    pub seconds_each: Option<i64>,
    /// The filament the copies still to print take, from its sliced 3MF.
    /// Empty when the 3MF wasn't sliced or there is none.
    pub needs: Vec<QueueNeed>,
    /// Whether your spools have enough for the copies still to print, after
    /// the entries above it take theirs. None when that isn't known: no
    /// sliced 3MF, or nothing left to print.
    pub covered: Option<bool>,
}

/// One filament an entry still needs.
#[derive(Debug, Clone, PartialEq, Serialize, utoipa::ToSchema)]
pub struct QueueNeed {
    pub filament_type: Option<String>,
    pub color_hex: Option<String>,
    /// For all the copies still to print.
    pub grams: Decimal,
    /// On spools of this material and color family, after the entries
    /// above take theirs.
    pub in_stock_g: Decimal,
    /// How much more it takes than that; zero when there's enough.
    pub short_g: Decimal,
}

/// `POST /api/queue`: a model to print, added at the bottom.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct NewQueueEntry {
    pub model_id: Uuid,
    #[serde(default)]
    pub plate: Option<i32>,
    /// 1 to 1000; 1 when not given.
    #[serde(default)]
    pub copies: Option<i32>,
    #[serde(default)]
    pub printer_id: Option<Uuid>,
    #[serde(default)]
    pub note: Option<String>,
}

/// `PUT /api/queue/{id}`: everything but the model and its place.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct UpdateQueueEntry {
    #[serde(default)]
    pub plate: Option<i32>,
    pub copies: i32,
    #[serde(default)]
    pub printer_id: Option<Uuid>,
    #[serde(default)]
    pub note: Option<String>,
    #[serde(default)]
    pub done_by_hand: i32,
}

/// `PUT /api/queue/order`: every entry's id, top first.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct QueueOrder {
    pub ids: Vec<Uuid>,
}
