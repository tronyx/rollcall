use serde::{Deserialize, Serialize};

/// How Rollcall reaches a printer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "lowercase")]
pub enum ConnectionKind {
    /// Bambu Lab, over the printer's local MQTT broker and FTPS.
    Bambu,
    /// Klipper, over Moonraker's HTTP API.
    Moonraker,
    /// Prusa, over PrusaLink's HTTP API.
    PrusaLink,
    /// Any printer run by OctoPrint, over its HTTP API.
    OctoPrint,
}

impl ConnectionKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Bambu => "bambu",
            Self::Moonraker => "moonraker",
            Self::PrusaLink => "prusalink",
            Self::OctoPrint => "octoprint",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "bambu" => Some(Self::Bambu),
            "moonraker" => Some(Self::Moonraker),
            "prusalink" => Some(Self::PrusaLink),
            "octoprint" => Some(Self::OctoPrint),
            _ => None,
        }
    }
}
