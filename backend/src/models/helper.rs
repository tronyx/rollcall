use chrono::{DateTime, Utc};
use serde::Serialize;
use uuid::Uuid;

/// A helper: a small program on someone's own network that connects out to
/// Rollcall, so Rollcall can reach the printers there through it. It
/// belongs to the whole Rollcall, not to one account. Its key is never
/// sent back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, utoipa::ToSchema)]
pub struct Helper {
    pub id: Uuid,
    pub name: String,
    /// What the helper runs on, as it said the last time it connected.
    /// None until it has connected.
    pub platform: Option<String>,
    /// The helper's own version, as it said the last time it connected.
    pub version: Option<String>,
    /// The version of the tunnel's protocol it spoke the last time it
    /// connected.
    pub protocol: Option<i32>,
    pub created_at: DateTime<Utc>,
    /// When it last connected or was heard from. None: never.
    pub last_seen_at: Option<DateTime<Utc>>,
    /// False while it waits for its pairing code to be entered.
    pub paired: bool,
    /// Whether it is connected right now.
    pub connected: bool,
}
