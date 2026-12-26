use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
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

/// A helper to add.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct NewHelper {
    /// What to call it, like where it runs: 200 characters at most.
    pub name: String,
}

/// A helper's new name.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct RenameHelper {
    pub name: String,
}

/// A helper that was just added, with the pairing code to enter in it.
/// The code is only ever returned here, and nothing prints it.
#[derive(Serialize, utoipa::ToSchema)]
pub struct PairingCode {
    /// The helper that waits for this code.
    pub id: Uuid,
    /// The code, like `7KQ2-MX9P-4TRD`. It works once.
    pub code: String,
    /// When the code stops working.
    pub expires_at: DateTime<Utc>,
}

/// What removing a helper turned off.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct RemovedHelper {
    /// The printers whose connections went through the helper. Each is
    /// turned off, and left without a helper.
    pub disabled: Vec<Uuid>,
}

/// What a helper sends to trade its pairing code for its key.
#[derive(Deserialize, utoipa::ToSchema)]
pub struct PairHelper {
    /// The pairing code as it was typed: any case, with or without its
    /// dashes.
    pub code: String,
    /// What the helper calls itself. Rollcall keeps the name the helper
    /// was added with.
    #[serde(default)]
    #[schema(nullable = false)]
    pub name: Option<String>,
    /// What the helper runs on, like `linux-x86_64`.
    pub platform: String,
    /// The helper's own version.
    pub version: String,
}

/// A paired helper's key. It is only ever returned here.
#[derive(Serialize, utoipa::ToSchema)]
pub struct PairedHelper {
    /// The key the helper connects with from now on: `rch_` and 64 more
    /// characters.
    pub key: String,
    pub helper_id: Uuid,
}
