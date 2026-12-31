use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub use rollcall_link::ConnectionKind;

/// Whether Rollcall is connected to the printer right now.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum LinkState {
    #[default]
    Off,
    Connecting,
    Online,
    Offline,
}

/// One of the printer's filament slots, as the printer reports it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, utoipa::ToSchema)]
pub struct Tray {
    /// The slot's number, as `PUT /api/printers/{id}/slots/{slot}` takes
    /// it. On a Bambu Lab printer it is `unit * 4 + position` for the AMS
    /// units, 128 and up for an AMS HT, and 254 and 255 for external spools;
    /// on the others it is the tool's index.
    pub slot: i16,
    /// "AMS 1 · slot 2", "AMS HT 1", "External spool" or "Tool T1".
    pub label: String,
    /// The AMS unit the slot is in, from 0, where the printer reports
    /// units. None for an external spool and for a tool.
    pub unit: Option<i16>,
    /// The slot's place in its unit, from 0.
    pub position: Option<i16>,
    /// How much filament the AMS says is left on the spool, in percent,
    /// when it knows (a spool with a Bambu Lab tag, or one it measured).
    pub remain_pct: Option<u8>,
    pub filament_type: Option<String>,
    /// `#RRGGBB`.
    pub color_hex: Option<String>,
    /// The printer's name for the filament, like "PLA Basic".
    pub name: Option<String>,
    /// The RFID tag the printer read on the spool (a Bambu Lab spool's
    /// tray UUID), when there is one.
    pub tag: Option<String>,
}

/// One AMS unit and the air in it, as the printer reports it.
#[derive(Debug, Clone, PartialEq, Serialize, utoipa::ToSchema)]
pub struct AmsUnit {
    /// The unit's number, from 0; 128 and up for an AMS HT.
    pub unit: i16,
    /// "AMS 1" or "AMS HT 1".
    pub label: String,
    /// Relative humidity in percent, when the unit measures it.
    pub humidity_pct: Option<u8>,
    /// The humidity as Bambu Studio and Bambu Handy show it: 1 (dry) to
    /// 5 (wet).
    pub humidity_level: Option<u8>,
    pub temperature_c: Option<rust_decimal::Decimal>,
}

/// Something the printer says is wrong with it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, utoipa::ToSchema)]
#[schema(as = PrinterFault)]
pub struct Fault {
    /// The printer's own code, like `HMS_0700_2000_0002_0001` or `0700_8006`.
    pub code: String,
    /// What is known about it, in plain words.
    pub text: String,
}

/// A heater's temperature and where it is set to.
#[derive(Debug, Clone, Default, PartialEq, Serialize, utoipa::ToSchema)]
pub struct Heater {
    pub current_c: rust_decimal::Decimal,
    /// None while the heater is off.
    pub target_c: Option<rust_decimal::Decimal>,
}

impl Heater {
    /// Rounds to one decimal place. A target of zero or less means off.
    pub fn new(current: f64, target: Option<f64>) -> Heater {
        use rust_decimal::prelude::FromPrimitive;
        let round = |v: f64| rust_decimal::Decimal::from_f64(v).map(|d| d.round_dp(1));
        Heater {
            current_c: round(current).unwrap_or_default(),
            target_c: target.filter(|t| *t > 0.0).and_then(round),
        }
    }
}

/// What a printer reports about itself while it runs. Every part is
/// optional: a printer fills in what it knows.
#[derive(Debug, Clone, Default, PartialEq, Serialize, utoipa::ToSchema)]
#[schema(as = PrinterTelemetry)]
pub struct Telemetry {
    /// The nozzle heaters, one for each tool.
    pub nozzles: Vec<Heater>,
    /// The tool that is printing, counted from 0.
    pub active_tool: Option<i16>,
    /// The heated bed.
    pub bed: Option<Heater>,
    /// The chamber, where the printer measures it.
    pub chamber: Option<Heater>,
    /// The layer it is on, and how many the print has.
    pub layer: Option<i32>,
    pub layers: Option<i32>,
    /// Seconds since the print started.
    pub elapsed_s: Option<i64>,
    /// Seconds the printer says are left.
    pub remaining_s: Option<i64>,
    /// The speed setting, like `Sport`, as the printer words it.
    pub speed: Option<String>,
    /// The slot it is printing from.
    pub active_slot: Option<i16>,
}

impl Telemetry {
    /// Forgets the print's progress and keeps the temperatures.
    pub fn clear_job(&mut self) {
        self.layer = None;
        self.layers = None;
        self.elapsed_s = None;
        self.remaining_s = None;
        self.active_slot = None;
    }
}

/// What the printer is doing, as last heard.
#[derive(Debug, Clone, Default, Serialize, utoipa::ToSchema)]
#[schema(as = PrinterLive)]
pub struct Live {
    pub state: LinkState,
    /// Why it's offline, in plain words.
    pub message: Option<String>,
    /// The printer's own state, like `RUNNING` or `FINISH`.
    pub print_state: Option<String>,
    /// A print is under way, even while it's paused, waiting on the person
    /// or being cancelled.
    pub busy: bool,
    /// The print is under way but stopped: paused, pausing, or waiting on
    /// the person.
    pub paused: bool,
    /// The print it's on or last ran.
    pub job: Option<String>,
    /// Percent done, while printing.
    pub progress: Option<u8>,
    pub trays: Vec<Tray>,
    /// The printer's AMS units, where it has them.
    pub ams: Vec<AmsUnit>,
    /// What the printer reports as wrong right now. Each is told once
    /// through the `printer_error` notification.
    pub faults: Vec<Fault>,
    /// Temperatures and the print's progress, where the printer reports them.
    pub telemetry: Telemetry,
    pub last_seen_at: Option<chrono::DateTime<chrono::Utc>>,
}

/// The Rollcall Connector a printer's connection goes through.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, utoipa::ToSchema)]
pub struct ConnectionConnector {
    pub id: Uuid,
    /// The Rollcall Connector's name in Rollcall.
    pub name: String,
}

/// `GET /api/printer-connections`. The secret is never sent back.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct PrinterConnection {
    pub printer_id: Uuid,
    pub kind: ConnectionKind,
    /// The printer's address. With a `connector`, it is an address on the
    /// Rollcall Connector's network, as its list has it.
    pub host: String,
    /// The Rollcall Connector the connection goes through, which connects to
    /// the printer on its own network. None: Rollcall connects to the printer
    /// itself.
    pub connector: Option<ConnectionConnector>,
    /// The Rollcall Connector this connection went through was removed, and
    /// nobody has chosen since how the printer is reached now. The connection is
    /// off, and a save turns it on again only when it names a Rollcall Connector
    /// or says `direct: true`.
    pub connector_removed: bool,
    /// While its Rollcall Connector was removed: whether the connection was on
    /// before. The form uses it to tick Connected.
    pub enabled_before_removal: bool,
    pub serial: Option<String>,
    pub username: Option<String>,
    pub has_secret: bool,
    pub enabled: bool,
    pub live: Live,
    /// The spool in each of the printer's slots.
    pub slots: Vec<PrinterSlot>,
    /// The certificate Rollcall trusts for a Bambu Lab printer: the SHA-256
    /// of its public key, as 64 hex digits. It is learned the first time
    /// the printer connects. None before that, and for other printers.
    pub certificate: Option<String>,
    /// A certificate the printer showed that isn't the trusted one, in the
    /// same form, so the connection was refused. Trust it with
    /// `POST /api/printers/{id}/connection/trust-certificate`. None when the
    /// printer shows the trusted one, and for other printers.
    pub new_certificate: Option<String>,
}

/// `POST /api/printers/{id}/connection/trust-certificate`.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct TrustCertificate {
    /// The connection's `new_certificate`, as it was read. It is trusted
    /// only if the printer hasn't shown yet another one since.
    pub certificate: String,
}

/// `PUT /api/printers/{id}/connection`.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct SaveConnection {
    pub kind: ConnectionKind,
    /// The printer's address. With a `connector_id`, an address on the
    /// Rollcall Connector's network, as its list has it: Rollcall doesn't
    /// check it against where this account may connect, and never connects
    /// to it itself.
    pub host: String,
    /// How the printer is reached, which every save says: the Rollcall Connector
    /// to connect through (`GET /api/connectors`), or `null` for Rollcall to
    /// connect to the printer itself, also when the connection went through a
    /// Rollcall Connector before. A save that leaves it out is refused, so that
    /// one written before there were Rollcall Connectors can't take one away
    /// without meaning to.
    #[serde(default, deserialize_with = "said")]
    #[schema(value_type = Option<Uuid>, required = true)]
    pub connector_id: Option<Option<Uuid>>,
    /// True, with `connector_id: null`: Rollcall connecting to the printer
    /// itself is what was chosen. Needed only to turn on a connection whose
    /// Rollcall Connector was removed (`connector_removed`), where
    /// `connector_id: null` alone would be what the connection was left with,
    /// not a choice. Anywhere else it changes nothing. Refused together with a
    /// Rollcall Connector.
    #[serde(default)]
    pub direct: bool,
    pub serial: Option<String>,
    pub username: Option<String>,
    /// The access code, password or API key. Leave it out to keep the one saved
    /// before. That one is kept only while the kind and the address stay the
    /// same and the connection stays with a Rollcall Connector, or stays without
    /// one.
    pub secret: Option<String>,
    #[serde(default = "yes")]
    pub enabled: bool,
}

fn yes() -> bool {
    true
}

/// A field that was sent, `null` included: left out, it is None.
fn said<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Option<Uuid>>, D::Error> {
    Option::<Uuid>::deserialize(d).map(Some)
}

/// The spool in one of a printer's slots.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct PrinterSlot {
    pub slot: i16,
    pub spool_id: Uuid,
}

/// `PUT /api/printers/{id}/slots/{slot}`: `null` empties the slot.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct SetSlot {
    pub spool_id: Option<Uuid>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal::Decimal;

    #[test]
    fn heater_rounds_and_drops_zero_target() {
        let h = Heater::new(219.96, Some(220.0));
        assert_eq!(h.current_c, Decimal::new(2200, 1));
        assert_eq!(h.target_c, Some(Decimal::new(2200, 1)));
        assert_eq!(Heater::new(24.3, Some(0.0)).target_c, None);
    }

    #[test]
    fn clear_job_keeps_temperatures() {
        let mut t = Telemetry {
            bed: Some(Heater::new(60.0, Some(60.0))),
            layer: Some(3),
            layers: Some(10),
            elapsed_s: Some(5),
            remaining_s: Some(6),
            active_slot: Some(1),
            ..Default::default()
        };
        t.clear_job();
        assert!(t.bed.is_some());
        assert_eq!(t.layer, None);
        assert_eq!(t.layers, None);
        assert_eq!(t.elapsed_s, None);
        assert_eq!(t.remaining_s, None);
        assert_eq!(t.active_slot, None);
    }

    #[test]
    fn live_serializes_telemetry_always() {
        let v = serde_json::to_value(Live::default()).unwrap();
        assert_eq!(v["telemetry"]["nozzles"], serde_json::json!([]));
    }
}
