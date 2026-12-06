use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// A label design an account saved. The web interface owns the design's
/// shape; the server checks only that it's a small JSON object.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct LabelTemplate {
    pub id: Uuid,
    pub name: String,
    pub design: serde_json::Value,
    pub updated_at: DateTime<Utc>,
}

/// `POST /api/label-templates` and `PUT /api/label-templates/:id`.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct SaveLabelTemplate {
    pub name: String,
    pub design: serde_json::Value,
}
