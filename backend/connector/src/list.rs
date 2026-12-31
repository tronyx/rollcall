//! The connector's list of printers, and what it lets Rollcall connect to.
//!
//! An entry is there only because the customer approved it in the connector's
//! page. Each one is an address on the customer's own network and the
//! ports that may be connected to at it. [`Gate`] answers for every
//! connection Rollcall asks for; anything not on the list is refused.

use chrono::{DateTime, Utc};
use rollcall_link::ConnectionKind;
use rollcall_link::addr;
use rollcall_link::discover::{self, Found};
use rollcall_link::tunnel::frame::{ListEntry, RefusalCode};
use serde::{Deserialize, Serialize};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use uuid::Uuid;

/// A Bambu Lab printer's MQTT port.
const BAMBU_MQTT: u16 = 8883;
/// A Bambu Lab printer's FTPS control port.
const BAMBU_FTPS: u16 = 990;
/// The lowest port a Bambu Lab printer picks for FTPS data.
const FIRST_DATA_PORT: u16 = 1024;

/// A printer on the connector's approved list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub id: Uuid,
    pub kind: ConnectionKind,
    pub host: IpAddr,
    /// The ports that may be connected to at `host`.
    pub ports: Vec<u16>,
    #[serde(default)]
    pub name: Option<String>,
    /// Bambu Lab only.
    #[serde(default)]
    pub serial: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
}

/// A printer discovery found that isn't on the list as it is: the customer
/// can approve it or not.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Suggestion {
    /// How the page names it: discovery adds and drops suggestions while
    /// the page is open, so a place in the list would name another one.
    #[serde(default = "Uuid::new_v4")]
    pub id: Uuid,
    pub found: Found,
    /// The entry this would move: a printer already on the list, now at
    /// another address.
    #[serde(default)]
    pub moves: Option<Uuid>,
    /// Who told of it: where an announcement came from, which isn't always
    /// the address it names. None when that isn't known (mDNS).
    #[serde(default)]
    pub source: Option<IpAddr>,
    /// How it was found. None for one kept before the connector wrote this
    /// down.
    #[serde(default)]
    pub via: Option<Via>,
    /// When it was last found (to the hour): one not found for a day is
    /// dropped.
    #[serde(default = "Utc::now")]
    pub seen: DateTime<Utc>,
}

/// How discovery found a suggestion, which says how far its address can
/// be trusted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Via {
    /// A Bambu Lab announcement. Its sender is known, and can be another
    /// device than the address it names.
    Ssdp,
    /// An mDNS answer. Its sender isn't known: any device on the network
    /// can name any address.
    Mdns,
    /// A scan the customer started: the connector connected to the address
    /// itself.
    Scan,
}

/// Why an entry can't be added.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ListError {
    #[error(
        "Only addresses on your own network can be added: 10.x, 172.16-31.x, 192.168.x, 169.254.x, or IPv6 fc00::/7."
    )]
    NotPrivate,
    #[error("A port is a number from 1 to 65535.")]
    Port,
}

/// Whether `ip` is an address on a network of the customer's own: RFC 1918
/// IPv4, IPv4 link-local (169.254.0.0/16) and IPv6 unique local
/// (fc00::/7). Nothing else: not this machine, not carrier NAT, and not an
/// IPv4 address written as IPv6. Not IPv6 link-local (fe80::/10) either:
/// such an address can't be connected to without the interface it is on,
/// and neither the list nor the tunnel carries one. Nor a cloud server's
/// instance metadata address (169.254.169.254, fd00:ec2::254), which
/// hands out the server's own credentials to whoever asks and is never a
/// printer.
pub fn is_private(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            (ip.is_private() || ip.is_link_local()) && ip != Ipv4Addr::new(169, 254, 169, 254)
        }
        IpAddr::V6(ip) => {
            ip.segments()[0] & 0xfe00 == 0xfc00
                && ip != Ipv6Addr::new(0xfd00, 0xec2, 0, 0, 0, 0, 0, 0x254)
        }
    }
}

impl Entry {
    /// An entry the customer typed: one address, one port. A Bambu Lab
    /// printer gets its own two ports instead of the one typed.
    pub fn by_hand(
        kind: ConnectionKind,
        host: &str,
        port: u16,
        name: Option<String>,
    ) -> Result<Entry, ListError> {
        let host = host
            .trim()
            .parse::<IpAddr>()
            .ok()
            .filter(|ip| is_private(*ip))
            .ok_or(ListError::NotPrivate)?;
        let ports = match kind {
            // Always these two, whatever was typed: a Bambu Lab printer's
            // ports don't change, and it needs both.
            ConnectionKind::Bambu => vec![BAMBU_MQTT, BAMBU_FTPS],
            _ if port == 0 => return Err(ListError::Port),
            _ => vec![port],
        };
        Ok(Entry {
            id: Uuid::new_v4(),
            kind,
            host,
            ports,
            name: name.as_deref().and_then(discover::clean),
            serial: None,
            model: None,
        })
    }

    /// The entry for a printer discovery found, or none when what was found
    /// isn't an address on the customer's own network.
    pub fn from_found(found: &Found) -> Option<Entry> {
        // Discovery writes an address, or address:port when the port isn't
        // the kind's own. An IPv6 address with a port must be in brackets
        // ([fd12::5]:80): without them the port reads as part of the
        // address.
        let (host, port) = match found.host.parse::<IpAddr>() {
            Ok(ip) => (ip, None),
            Err(_) => {
                let at = found.host.parse::<SocketAddr>().ok()?;
                (at.ip(), Some(at.port()))
            }
        };
        if !is_private(host) {
            return None;
        }
        let ports = match found.kind {
            ConnectionKind::Bambu => vec![BAMBU_MQTT, BAMBU_FTPS],
            kind => vec![port.or(discover::default_port(kind)).filter(|p| *p != 0)?],
        };
        Some(Entry {
            id: Uuid::new_v4(),
            kind: found.kind,
            host,
            ports,
            // What a device said about itself, and what a state file
            // holds: shown in the connector's page, so made safe to show.
            name: found.name.as_deref().and_then(discover::clean),
            serial: found.serial.as_deref().and_then(discover::clean),
            model: found.model.as_deref().and_then(discover::clean),
        })
    }
}

/// The list as the tunnel sends it: only what [`Gate`] lets through and
/// Rollcall would keep ([`addr::usable`]), so the two sides hold the same
/// list.
pub fn to_wire(entries: &[Entry]) -> Vec<ListEntry> {
    wire(entries, is_private)
}

/// Tests only: [`to_wire`] for a connector whose gate lets this machine's own
/// addresses through ([`Gate::allow_loopback_for_tests`]).
#[cfg(any(test, feature = "test-plain"))]
pub fn to_wire_with_loopback_for_tests(entries: &[Entry]) -> Vec<ListEntry> {
    wire(entries, |ip| is_private(ip) || ip.is_loopback())
}

fn wire(entries: &[Entry], in_reach: impl Fn(IpAddr) -> bool) -> Vec<ListEntry> {
    let all: Vec<ListEntry> = entries
        .iter()
        // What the gate refuses isn't offered.
        .filter(|entry| in_reach(entry.host))
        .map(|entry| ListEntry {
            kind: entry.kind.as_str().to_owned(),
            // An address in text is bare and in lower case.
            host: entry.host.to_string(),
            name: entry.name.clone(),
            serial: entry.serial.clone(),
            model: entry.model.clone(),
            ports: entry.ports.clone(),
        })
        .collect();
    addr::usable(&all)
}

/// What Rollcall may connect to through this connector.
#[derive(Debug, Clone, Default)]
pub struct Gate {
    entries: Vec<Entry>,
    /// Tests only: this machine's own addresses count as the customer's
    /// network.
    #[cfg(any(test, feature = "test-plain"))]
    loopback: bool,
}

impl Gate {
    pub fn new(entries: Vec<Entry>) -> Gate {
        Gate {
            entries,
            #[cfg(any(test, feature = "test-plain"))]
            loopback: false,
        }
    }

    /// Tests only: lets entries at this machine's own addresses (127.x,
    /// ::1) through, where a test's pretend printer listens.
    #[cfg(any(test, feature = "test-plain"))]
    pub fn allow_loopback_for_tests(mut self) -> Gate {
        self.loopback = true;
        self
    }

    /// Whether `ip` is an address an entry may have.
    fn in_reach(&self, ip: IpAddr) -> bool {
        #[cfg(any(test, feature = "test-plain"))]
        if self.loopback && ip.is_loopback() {
            return true;
        }
        is_private(ip)
    }

    /// The address to connect to for `host` and `port`, or why not.
    ///
    /// Allowed: a port an entry at that address names. Also any port from
    /// 1024 up at a Bambu Lab entry's address that names port 990, while
    /// `open_control` says this tunnel has a port-990 connection open to
    /// it: FTPS sends a file on a port the printer picks. `host` must be
    /// an address; how it is written (upper or lower case) doesn't matter.
    pub fn allows(
        &self,
        host: &str,
        port: u16,
        open_control: &dyn Fn(IpAddr) -> bool,
    ) -> Result<IpAddr, RefusalCode> {
        // Parsing takes either case, and one address written two ways is
        // one address.
        let ip = host.parse::<IpAddr>().map_err(|_| RefusalCode::NotListed)?;
        // An entry that isn't on the customer's own network (a state file
        // changed by hand) is as good as not there.
        if !self.in_reach(ip) {
            return Err(RefusalCode::NotListed);
        }
        let mut at = self.entries.iter().filter(|entry| entry.host == ip);
        if at.clone().any(|entry| entry.ports.contains(&port)) {
            return Ok(ip);
        }
        let ftps = port >= FIRST_DATA_PORT
            && at.any(|entry| {
                entry.kind == ConnectionKind::Bambu && entry.ports.contains(&BAMBU_FTPS)
            });
        if ftps && open_control(ip) {
            return Ok(ip);
        }
        Err(RefusalCode::NotListed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(kind: ConnectionKind, host: &str) -> Found {
        Found {
            kind,
            host: host.into(),
            name: Some("Printer".into()),
            serial: None,
            model: None,
        }
    }

    fn entry(kind: ConnectionKind, host: &str, ports: &[u16]) -> Entry {
        Entry {
            id: Uuid::new_v4(),
            kind,
            host: host.parse().unwrap(),
            ports: ports.to_vec(),
            name: None,
            serial: None,
            model: None,
        }
    }

    fn ip(text: &str) -> IpAddr {
        text.parse().unwrap()
    }

    #[test]
    fn by_hand_refuses_public_and_loopback() {
        for bad in [
            "8.8.8.8",
            "127.0.0.1",
            "::1",
            "100.64.0.1",
            "172.32.0.1",
            "0.0.0.0",
            "::ffff:192.168.1.50",
            "fec0::1",
            "fe80::1",
            "voron.local",
            "192.168.1.50:7125",
            "",
        ] {
            assert_eq!(
                Entry::by_hand(ConnectionKind::Moonraker, bad, 7125, None),
                Err(ListError::NotPrivate),
                "{bad}"
            );
        }
        for ok in [
            "192.168.1.50",
            "10.0.0.5",
            "172.16.0.1",
            "172.31.255.254",
            "169.254.10.20",
            "fd12::5",
            "FD12::5",
            " 192.168.1.50 ",
        ] {
            let entry = Entry::by_hand(ConnectionKind::Moonraker, ok, 7125, Some("Voron".into()))
                .unwrap_or_else(|e| panic!("{ok}: {e}"));
            assert_eq!(entry.host, ip(ok.trim()), "{ok}");
            assert_eq!(entry.ports, vec![7125]);
            assert_eq!(entry.name.as_deref(), Some("Voron"));
        }
        assert_eq!(
            Entry::by_hand(ConnectionKind::Moonraker, "192.168.1.50", 0, None),
            Err(ListError::Port)
        );
        assert_eq!(
            ListError::NotPrivate.to_string(),
            "Only addresses on your own network can be added: 10.x, 172.16-31.x, 192.168.x, 169.254.x, or IPv6 fc00::/7."
        );
    }

    #[test]
    fn private_ranges_end_where_they_should() {
        for yes in [
            "10.0.0.0",
            "10.255.255.255",
            "172.16.0.0",
            "172.31.255.255",
            "192.168.0.0",
            "192.168.255.255",
            "169.254.0.0",
            "169.254.255.255",
            "fc00::",
            "fdff:ffff:ffff:ffff:ffff:ffff:ffff:ffff",
        ] {
            assert!(is_private(ip(yes)), "{yes}");
        }
        for no in [
            "9.255.255.255",
            "11.0.0.0",
            "172.15.255.255",
            "172.32.0.0",
            "192.167.255.255",
            "192.169.0.0",
            "169.253.255.255",
            "169.255.0.0",
            // Cloud instance metadata, in IPv4 link-local and IPv6 unique
            // local: never a printer.
            "169.254.169.254",
            "fd00:ec2::254",
            "0.0.0.0",
            "255.255.255.255",
            "224.0.0.251",
            "239.255.255.250",
            "100.64.0.1",
            "127.0.0.1",
            "::",
            "::1",
            "::ffff:192.168.1.1",
            "::ffff:8.8.8.8",
            "::192.168.1.1",
            "64:ff9b::c0a8:101",
            "2002:c0a8:101::1",
            "fbff:ffff::1",
            "fe00::1",
            "fe80::1",
            "febf::1",
            "fec0::1",
            "ff02::1",
        ] {
            assert!(!is_private(ip(no)), "{no}");
        }
    }

    #[test]
    fn by_hand_gives_bambu_both_its_ports() {
        // A Bambu Lab printer's ports are always the same two, whatever
        // was typed: one alone would leave status or transfers refused.
        for typed in [8883, 990, 1234, 0] {
            let entry = Entry::by_hand(ConnectionKind::Bambu, "192.168.1.9", typed, None).unwrap();
            assert_eq!(entry.ports, vec![8883, 990], "{typed}");
            assert_eq!(entry.kind, ConnectionKind::Bambu);
        }
        assert_eq!(
            Entry::by_hand(ConnectionKind::Bambu, "8.8.8.8", 8883, None),
            Err(ListError::NotPrivate)
        );
    }

    #[test]
    fn from_found_cleans_what_a_device_said() {
        let heard = Found {
            kind: ConnectionKind::Bambu,
            host: "192.168.1.9".into(),
            name: Some(" Work\u{7}shop\u{202E} ".into()),
            serial: Some("01P00A\u{200B}123456789".into()),
            model: Some("\u{FEFF} ".into()),
        };
        let entry = Entry::from_found(&heard).unwrap();
        assert_eq!(entry.name.as_deref(), Some("Workshop"));
        assert_eq!(entry.serial.as_deref(), Some("01P00A123456789"));
        assert_eq!(entry.model, None);
    }

    #[test]
    fn from_found_splits_port_and_gives_bambu_its_ports() {
        let moonraker =
            Entry::from_found(&found(ConnectionKind::Moonraker, "192.168.1.9:8080")).unwrap();
        assert_eq!(moonraker.host, ip("192.168.1.9"));
        assert_eq!(moonraker.ports, vec![8080]);
        assert_eq!(moonraker.kind, ConnectionKind::Moonraker);
        assert_eq!(moonraker.name.as_deref(), Some("Printer"));

        let mut heard = found(ConnectionKind::Bambu, "192.168.1.9");
        heard.serial = Some("01P00A123456789".into());
        heard.model = Some("P1P".into());
        let bambu = Entry::from_found(&heard).unwrap();
        assert_eq!(bambu.host, ip("192.168.1.9"));
        assert_eq!(bambu.ports, vec![8883, 990]);
        assert_eq!(bambu.serial.as_deref(), Some("01P00A123456789"));
        assert_eq!(bambu.model.as_deref(), Some("P1P"));

        // No port named: the kind's own.
        for (kind, port) in [
            (ConnectionKind::Moonraker, 7125),
            (ConnectionKind::OctoPrint, 80),
            (ConnectionKind::PrusaLink, 80),
        ] {
            let entry = Entry::from_found(&found(kind, "192.168.1.9")).unwrap();
            assert_eq!(entry.ports, vec![port]);
        }
        // Not an address on the customer's own network, or not an address.
        for bad in [
            "8.8.8.8",
            "8.8.8.8:80",
            "fe80::1",
            "[fe80::1]:80",
            "voron.local",
            "192.168.1.9:0",
            "",
        ] {
            assert_eq!(
                Entry::from_found(&found(ConnectionKind::OctoPrint, bad)),
                None,
                "{bad}"
            );
        }
    }

    #[test]
    fn gate_refuses_unlisted_port_and_address() {
        let gate = Gate::new(vec![entry(
            ConnectionKind::Moonraker,
            "192.168.1.9",
            &[7125],
        )]);
        let never = |_: IpAddr| false;
        assert_eq!(
            gate.allows("192.168.1.9", 7125, &never),
            Ok(ip("192.168.1.9"))
        );
        for (host, port) in [
            ("192.168.1.9", 80),
            ("192.168.1.9", 22),
            ("192.168.1.10", 7125),
            ("127.0.0.1", 7125),
            ("voron.local", 7125),
            ("192.168.1.9:7125", 7125),
            ("", 7125),
        ] {
            let refused = gate.allows(host, port, &never).unwrap_err();
            assert_eq!(refused, RefusalCode::NotListed, "{host}:{port}");
            assert_eq!(refused.byte(), 1);
        }
        assert_eq!(
            Gate::default().allows("192.168.1.9", 7125, &never),
            Err(RefusalCode::NotListed)
        );
        // A listed IPv4 address written as IPv6 isn't that entry.
        assert_eq!(
            gate.allows("::ffff:192.168.1.9", 7125, &never),
            Err(RefusalCode::NotListed)
        );
        // Listed, but not an address on the customer's own network.
        for host in ["fe80::1", "8.8.8.8", "127.0.0.1"] {
            let gate = Gate::new(vec![entry(ConnectionKind::OctoPrint, host, &[80])]);
            assert_eq!(
                gate.allows(host, 80, &never),
                Err(RefusalCode::NotListed),
                "{host}"
            );
        }
    }

    #[test]
    fn gate_matches_host_case_insensitively() {
        let gate = Gate::new(vec![entry(ConnectionKind::PrusaLink, "fd12::5", &[80])]);
        let never = |_: IpAddr| false;
        assert_eq!(gate.allows("FD12::5", 80, &never), Ok(ip("fd12::5")));
        assert_eq!(gate.allows("fd12::5", 80, &never), Ok(ip("fd12::5")));
        assert_eq!(
            gate.allows("fd12:0:0:0:0:0:0:5", 80, &never),
            Ok(ip("fd12::5"))
        );
    }

    #[test]
    fn gate_allows_ftps_data_only_while_control_open() {
        let gate = Gate::new(vec![
            entry(ConnectionKind::Bambu, "192.168.1.9", &[8883, 990]),
            entry(ConnectionKind::Moonraker, "192.168.1.20", &[7125]),
            // A Bambu Lab printer listed without its FTPS port.
            entry(ConnectionKind::Bambu, "192.168.1.30", &[8883]),
        ]);
        let closed = |_: IpAddr| false;
        let open = |_: IpAddr| true;
        let open_to_9 = |at: IpAddr| at == ip("192.168.1.9");

        assert_eq!(
            gate.allows("192.168.1.9", 50000, &closed),
            Err(RefusalCode::NotListed)
        );
        assert_eq!(
            gate.allows("192.168.1.9", 50000, &open_to_9),
            Ok(ip("192.168.1.9"))
        );
        assert_eq!(
            gate.allows("192.168.1.9", 1024, &open_to_9),
            Ok(ip("192.168.1.9"))
        );
        assert_eq!(
            gate.allows("192.168.1.9", 1023, &open),
            Err(RefusalCode::NotListed)
        );
        // The listed ports need no open control connection.
        assert_eq!(
            gate.allows("192.168.1.9", 990, &closed),
            Ok(ip("192.168.1.9"))
        );
        // Not a Bambu Lab entry, or one without port 990.
        assert_eq!(
            gate.allows("192.168.1.20", 50000, &open),
            Err(RefusalCode::NotListed)
        );
        assert_eq!(
            gate.allows("192.168.1.30", 50000, &open),
            Err(RefusalCode::NotListed)
        );
        // An address not on the list at all.
        assert_eq!(
            gate.allows("192.168.1.99", 50000, &open),
            Err(RefusalCode::NotListed)
        );
    }

    #[test]
    fn to_wire_drops_what_server_would_drop() {
        let mut bambu = entry(ConnectionKind::Bambu, "192.168.1.9", &[8883, 990]);
        bambu.name = Some("Workshop P1P".into());
        bambu.serial = Some("01P00A123456789".into());
        bambu.model = Some("P1P".into());
        let mut twin = bambu.clone();
        twin.id = Uuid::new_v4();
        let list = [
            bambu,
            entry(ConnectionKind::Moonraker, "192.168.1.20", &[]),
            entry(ConnectionKind::Moonraker, "192.168.1.21", &[0]),
            entry(ConnectionKind::OctoPrint, "FD12::5", &[0, 80, 5000, 80]),
            // The same printer twice, under another id.
            twin,
            // What the gate refuses anyway (a state file changed by hand).
            entry(ConnectionKind::OctoPrint, "8.8.8.8", &[80]),
            entry(ConnectionKind::OctoPrint, "fe80::1", &[80]),
            entry(ConnectionKind::OctoPrint, "127.0.0.1", &[80]),
        ];
        let wire = to_wire(&list);
        assert_eq!(
            wire,
            vec![
                ListEntry {
                    kind: "bambu".into(),
                    host: "192.168.1.9".into(),
                    name: Some("Workshop P1P".into()),
                    serial: Some("01P00A123456789".into()),
                    model: Some("P1P".into()),
                    ports: vec![8883, 990],
                },
                ListEntry {
                    kind: "octoprint".into(),
                    host: "fd12::5".into(),
                    name: None,
                    serial: None,
                    model: None,
                    ports: vec![80, 5000],
                },
            ]
        );
        // What is sent is what Rollcall keeps of it.
        assert_eq!(addr::usable(&wire), wire);
        assert!(wire.iter().all(|entry| addr::is_address(&entry.host)));
        assert!(to_wire(&[]).is_empty());
    }
}
