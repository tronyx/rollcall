use super::FieldKind;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// A field an account adds to its spools.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct CustomField {
    pub id: Uuid,
    pub name: String,
    pub kind: FieldKind,
    /// The choices, for kind `choice`.
    pub choices: Vec<String>,
    pub sort_order: i32,
}

/// `POST /api/custom-fields` and `PUT /api/custom-fields/:id`. The kind
/// can't change once a field exists.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct SaveCustomField {
    pub name: String,
    pub kind: Option<FieldKind>,
    #[serde(default)]
    pub choices: Vec<String>,
    #[serde(default)]
    pub sort_order: i32,
}

/// One of the owner's fields on a spool, with the spool's value.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct CustomValue {
    pub field_id: Uuid,
    pub name: String,
    pub kind: FieldKind,
    pub choices: Vec<String>,
    pub value: Option<String>,
}
