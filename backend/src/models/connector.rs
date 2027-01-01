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
    /// The account the slices it sends are logged under, which an admin
    /// chooses. None: it may send none. Only an admin sees another account
    /// here.
    pub slices_owner_id: Option<Uuid>,
}

/// A Rollcall Connector to add.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct NewConnector {
    /// What to call it, like where it runs: 200 characters at most.
    pub name: String,
}

/// What to change about a Rollcall Connector. What is left out stays.
#[derive(Debug, Clone, Default, Deserialize, utoipa::ToSchema)]
pub struct UpdateConnector {
    pub name: Option<String>,
    /// The account to log the slices it sends under, or `null` to take none
    /// from it. Not a view-only account.
    #[serde(default, deserialize_with = "said")]
    #[schema(value_type = Option<Uuid>)]
    pub slices_owner_id: Option<Option<Uuid>>,
}

/// A field that was sent, `null` included: left out, it is None.
fn said<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Option<Uuid>>, D::Error> {
    Option::<Uuid>::deserialize(d).map(Some)
}

/// A slice the slicer script handed to a Rollcall Connector.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct ConnectorSlice {
    /// Made by the script, and the same each time this slice is sent: one
    /// Rollcall has already is logged once.
    pub id: Uuid,
    /// The file name the slicer saves; the extension is dropped.
    pub name: String,
    /// When it was sliced. Counted as now when it's in the future, and as 24
    /// hours ago when it's longer ago.
    pub sliced_at: DateTime<Utc>,
    /// The G-code's comment lines that say what the print uses: at most 64 KB.
    pub gcode: String,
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
