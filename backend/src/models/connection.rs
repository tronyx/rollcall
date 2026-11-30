use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// How Rollcall reaches a printer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ConnectionKind {
    /// Bambu Lab, over the printer's local MQTT broker and FTPS.
    Bambu,
    /// Klipper, over Moonraker's HTTP API.
    Moonraker,
    /// Prusa, over PrusaLink's HTTP API.
    PrusaLink,
}

impl ConnectionKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Bambu => "bambu",
            Self::Moonraker => "moonraker",
            Self::PrusaLink => "prusalink",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "bambu" => Some(Self::Bambu),
            "moonraker" => Some(Self::Moonraker),
            "prusalink" => Some(Self::PrusaLink),
            _ => None,
        }
    }
}

/// Whether Rollcall is connected to the printer right now.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum LinkState {
    #[default]
    Off,
    Connecting,
    Online,
    Offline,
}

/// One of the printer's filament slots, as the printer reports it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Tray {
    pub slot: i16,
    /// "AMS 1 slot 2", "AMS HT 1", "External spool" or "Tool T1".
    pub label: String,
    pub filament_type: Option<String>,
    /// `#RRGGBB`.
    pub color_hex: Option<String>,
    /// The printer's name for the filament, like "PLA Basic".
    pub name: Option<String>,
    /// The RFID tag the printer read on the spool (a Bambu Lab spool's
    /// tray UUID), when there is one.
    pub tag: Option<String>,
}

/// What the printer is doing, as last heard.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Live {
    pub state: LinkState,
    /// Why it's offline, in plain words.
    pub message: Option<String>,
    /// The printer's own state, like `RUNNING` or `FINISH`.
    pub print_state: Option<String>,
    /// The print it's on or last ran.
    pub job: Option<String>,
    /// Percent done, while printing.
    pub progress: Option<u8>,
    pub trays: Vec<Tray>,
    pub last_seen_at: Option<chrono::DateTime<chrono::Utc>>,
}

/// `GET /api/printer-connections`. The secret is never sent back.
#[derive(Debug, Clone, Serialize)]
pub struct PrinterConnection {
    pub printer_id: Uuid,
    pub kind: ConnectionKind,
    pub host: String,
    pub serial: Option<String>,
    pub username: Option<String>,
    pub has_secret: bool,
    pub enabled: bool,
    pub live: Live,
    /// The spool in each of the printer's slots.
    pub slots: Vec<PrinterSlot>,
}

/// `PUT /api/printers/{id}/connection`.
#[derive(Debug, Clone, Deserialize)]
pub struct SaveConnection {
    pub kind: ConnectionKind,
    pub host: String,
    pub serial: Option<String>,
    pub username: Option<String>,
    /// The access code, password or API key. Leave it out to keep the one
    /// saved before.
    pub secret: Option<String>,
    #[serde(default = "yes")]
    pub enabled: bool,
}

fn yes() -> bool {
    true
}

/// The spool in one of a printer's slots.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, sqlx::FromRow)]
pub struct PrinterSlot {
    pub slot: i16,
    pub spool_id: Uuid,
}

/// `PUT /api/printers/{id}/slots/{slot}`: `null` empties the slot.
#[derive(Debug, Clone, Deserialize)]
pub struct SetSlot {
    pub spool_id: Option<Uuid>,
}
