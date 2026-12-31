use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// A Rollcall Connector: a small program on someone's own network that connects
/// out to Rollcall, so Rollcall can reach the printers there through it. It
/// belongs to the whole Rollcall, not to one account. Its key is never sent
/// back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, utoipa::ToSchema)]
pub struct Connector {
    pub id: Uuid,
    pub name: String,
    /// What the Rollcall Connector runs on, as it said the last time it
    /// connected. None until it has connected.
    pub platform: Option<String>,
    /// The Rollcall Connector's own version, as it said the last time it
    /// connected.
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

/// A Rollcall Connector to add.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct NewConnector {
    /// What to call it, like where it runs: 200 characters at most.
    pub name: String,
}

/// A Rollcall Connector's new name.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct RenameConnector {
    pub name: String,
}

/// A Rollcall Connector that was just added, with the pairing code to enter in
/// it. The code is only ever returned here, and nothing prints it.
#[derive(Serialize, utoipa::ToSchema)]
pub struct PairingCode {
    /// The Rollcall Connector that waits for this code.
    pub id: Uuid,
    /// The code, like `7KQ2-MX9P-4TRD`. It works once.
    pub code: String,
    /// When the code stops working.
    pub expires_at: DateTime<Utc>,
}

/// What removing a Rollcall Connector turned off.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct RemovedConnector {
    /// The printers whose connections went through the Rollcall Connector. Each
    /// is turned off, and left without a Rollcall Connector.
    pub disabled: Vec<Uuid>,
}

/// What a Rollcall Connector sends to trade its pairing code for its key.
#[derive(Deserialize, utoipa::ToSchema)]
pub struct PairConnector {
    /// The pairing code as it was typed: any case, with or without its
    /// dashes.
    pub code: String,
    /// What the Rollcall Connector calls itself. Rollcall keeps the name it
    /// was added with.
    #[serde(default)]
    #[schema(nullable = false)]
    pub name: Option<String>,
    /// What the Rollcall Connector runs on, like `linux-x86_64`.
    pub platform: String,
    /// The Rollcall Connector's own version.
    pub version: String,
}

/// A paired Rollcall Connector's key. It is only ever returned here.
#[derive(Serialize, utoipa::ToSchema)]
pub struct PairedConnector {
    /// The key the Rollcall Connector connects with from now on: `rch_` and 64
    /// more characters.
    pub key: String,
    pub connector_id: Uuid,
}
