use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// One hygrometer reading: for a spool, or for a location (a dry box, an
/// AMS, a shelf) and so for the spools kept there. One of `spool_id` and
/// `location_id` is set.
#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct HumidityReading {
    pub id: Uuid,
    pub spool_id: Option<Uuid>,
    pub location_id: Option<Uuid>,
    /// The location's name, for a reading that belongs to one.
    pub location_name: Option<String>,
    pub measured_at: DateTime<Utc>,
    #[sqlx(try_from = "crate::db::Dec")]
    pub humidity_pct: Decimal,
    #[sqlx(try_from = "crate::db::OptDec")]
    pub temperature_c: Option<Decimal>,
    pub note: Option<String>,
}

/// `POST /api/spools/{id}/humidity` and `POST /api/locations/{id}/humidity`.
/// `measured_at` defaults to now.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct NewHumidityReading {
    pub measured_at: Option<DateTime<Utc>>,
    pub humidity_pct: Decimal,
    pub temperature_c: Option<Decimal>,
    pub note: Option<String>,
}

/// How humid a location is: `GET /api/locations/humidity`.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct LocationHumidity {
    pub location_id: Uuid,
    /// The newest reading.
    pub humidity_pct: Decimal,
    pub temperature_c: Option<Decimal>,
    pub measured_at: DateTime<Utc>,
    /// The last readings' humidity, oldest first, for a trend line.
    pub trend: Vec<Decimal>,
}
