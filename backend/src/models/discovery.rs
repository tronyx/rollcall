use super::{ConnectionConnector, ConnectionKind};
use serde::{Deserialize, Serialize};

/// A printer found, to fill in a connection with: on the network Rollcall
/// is on, or on a Rollcall Connector's list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, utoipa::ToSchema)]
pub struct FoundPrinter {
    pub kind: ConnectionKind,
    /// What goes in the connection's address: an IP address, with the port when
    /// it isn't the one this kind of printer usually has. With a `connector`, an
    /// address on the Rollcall Connector's network, which may be a name.
    pub host: String,
    /// What the printer calls itself, when it says.
    pub name: Option<String>,
    /// The serial number, for a Bambu Lab printer that announced it.
    pub serial: Option<String>,
    pub model: Option<String>,
    /// One of your printers already has a connection to it: one at this
    /// address that goes the same way (through this `connector`, or from
    /// Rollcall itself), or for a Bambu Lab printer one with this serial
    /// number.
    pub set_up: bool,
    /// The Rollcall Connector whose list the printer is on: a connection to it
    /// goes through that Rollcall Connector (`connector_id` when saving). None
    /// for a printer Rollcall found on its own network.
    pub connector: Option<ConnectionConnector>,
}

/// What a search for printers found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, utoipa::ToSchema)]
pub struct DiscoveryResult {
    pub printers: Vec<FoundPrinter>,
    /// What to know about the search, each a sentence to show: a port that
    /// couldn't be listened on, or a scan that ran out of time.
    pub notes: Vec<String>,
}

/// The addresses to scan for printers.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct ScanRange {
    /// A network of 256 addresses or fewer (`192.168.1.0/24`), a first and
    /// last address in one such network (`192.168.1.20-192.168.1.40`), or
    /// one address. Local network addresses only: 10.x.x.x, 172.16-31.x.x
    /// and 192.168.x.x.
    pub range: String,
}
