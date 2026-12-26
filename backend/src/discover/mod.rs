//! Finding printers on the local network: what a printer announces about
//! itself, and what answers on a printer's port.
//!
//! This module stands alone (no routes, database or app state), so another
//! program can use it as it is.

pub mod mdns;
pub mod ssdp;

use crate::models::ConnectionKind;
use std::net::IpAddr;

/// No home has this many printers: past it, something is flooding the network.
const MAX_FOUND: usize = 256;
/// The longest name, model or serial number kept, in characters.
const MAX_TEXT: usize = 64;

/// A printer found on the network.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Found {
    pub kind: ConnectionKind,
    /// What goes in the form's address field: an IP, or ip:port when not the kind's default port.
    pub host: String,
    pub name: Option<String>,
    /// Bambu Lab only.
    pub serial: Option<String>,
    pub model: Option<String>,
}

/// What one search found, and anything the person should know about it
/// (a port that couldn't be listened on, for one).
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct Report {
    pub found: Vec<Found>,
    pub notes: Vec<String>,
}

/// An address a printer on a home or office network has: 10.0.0.0/8,
/// 172.16.0.0/12 or 192.168.0.0/16 (RFC 1918), and nothing else. Every
/// address an announcement or an mDNS answer names must pass. So must the
/// sender of a Bambu Lab announcement ([`ssdp`]); the sender of an mDNS
/// answer ([`mdns`]) isn't checked, because the mDNS library doesn't say
/// who sent what it heard.
///
/// This is a list of what is believed, not of what is refused, so this
/// machine (loopback), link-local addresses (169.254.169.254 is a cloud's
/// metadata service), carrier NAT and the reserved ranges are all out,
/// though [`crate::net::is_private_ip`] calls them private. IPv4 only: the
/// address goes in a form as it is, and an IPv6 link-local one means
/// nothing without the interface it was heard on.
pub fn is_lan_host(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => ip.is_private(),
        IpAddr::V6(_) => false,
    }
}

/// The port a connection of this kind uses when the address names none.
/// `None` for Bambu Lab, whose address never names a port.
pub fn default_port(kind: ConnectionKind) -> Option<u16> {
    match kind {
        ConnectionKind::Moonraker => Some(7125),
        ConnectionKind::OctoPrint | ConnectionKind::PrusaLink => Some(80),
        ConnectionKind::Bambu => None,
    }
}

/// Text a device sent, made safe to show: no control characters, and not
/// longer than a name is.
fn clean(text: &str) -> Option<String> {
    let text: String = text
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_TEXT)
        .collect();
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_string())
}

/// Merges duplicates: same kind and host, or same Bambu serial; keeps the first non-empty name/model/serial.
///
/// The order is the order things were first found in.
pub fn merge(found: Vec<Found>) -> Vec<Found> {
    let mut out = merge_once(found);
    // A merge can make two earlier entries the same printer (one learns
    // its serial from a later entry at its address, and another already
    // had that serial), so go again until nothing more joins.
    loop {
        let before = out.len();
        out = merge_once(out);
        if out.len() == before {
            return out;
        }
    }
}

fn merge_once(found: Vec<Found>) -> Vec<Found> {
    let mut out: Vec<Found> = Vec::with_capacity(found.len());
    for mut next in found {
        for field in [&mut next.name, &mut next.serial, &mut next.model] {
            if field.as_deref().is_some_and(|s| s.trim().is_empty()) {
                *field = None;
            }
        }
        match out.iter_mut().find(|have| same_printer(have, &next)) {
            Some(have) => {
                have.name = have.name.take().or(next.name);
                have.serial = have.serial.take().or(next.serial);
                have.model = have.model.take().or(next.model);
            }
            None => out.push(next),
        }
    }
    out
}

fn same_printer(a: &Found, b: &Found) -> bool {
    if a.kind != b.kind {
        return false;
    }
    // One address is one printer of a kind, even when two serial numbers
    // are claimed for it: the first heard stays, the other is dropped. The
    // form can only be filled in for one of them, and listing both would
    // let a made-up announcement add entries without end. The cost: an
    // announcement that names another printer's address, heard first, hides
    // that printer's own serial number from the list.
    a.host == b.host
        || (a.kind == ConnectionKind::Bambu && a.serial.is_some() && a.serial == b.serial)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bambu(host: &str, serial: Option<&str>, name: Option<&str>) -> Found {
        Found {
            kind: ConnectionKind::Bambu,
            host: host.into(),
            name: name.map(Into::into),
            serial: serial.map(Into::into),
            model: None,
        }
    }

    #[test]
    fn only_home_network_addresses_are_believed() {
        for lan in ["10.0.0.5", "172.16.0.1", "172.31.255.254", "192.168.1.50"] {
            assert!(is_lan_host(lan.parse().unwrap()), "{lan}");
        }
        for other in [
            "127.0.0.1",
            "0.0.0.0",
            "0.1.2.3",
            "8.8.8.8",
            "172.32.0.1",
            "169.254.169.254",
            "169.254.10.20",
            "100.64.0.1",
            "192.0.2.1",
            "198.18.0.1",
            "240.0.0.1",
            "239.255.255.250",
            "255.255.255.255",
            "::1",
            "fe80::1",
            "fd00::50",
            "::ffff:192.168.1.50",
        ] {
            assert!(!is_lan_host(other.parse().unwrap()), "{other}");
        }
    }

    #[test]
    fn merge_drops_repeats() {
        // The same printer heard twice, the name only the second time.
        let merged = merge(vec![
            bambu("192.168.1.50", Some("01P00A123456789"), None),
            bambu(
                "192.168.1.50",
                Some("01P00A123456789"),
                Some("Workshop P1P"),
            ),
        ]);
        assert_eq!(
            merged,
            vec![bambu(
                "192.168.1.50",
                Some("01P00A123456789"),
                Some("Workshop P1P")
            )]
        );

        // One serial at two addresses is one printer: the first address stays.
        let merged = merge(vec![
            bambu("192.168.1.50", Some("01P00A123456789"), None),
            bambu("192.168.1.51", Some("01P00A123456789"), None),
        ]);
        assert_eq!(
            merged,
            vec![bambu("192.168.1.50", Some("01P00A123456789"), None)]
        );

        // Same kind and host, the serial known only from one of them.
        let merged = merge(vec![
            bambu("192.168.1.50", None, Some("")),
            bambu(
                "192.168.1.50",
                Some("01P00A123456789"),
                Some("Workshop P1P"),
            ),
        ]);
        assert_eq!(
            merged,
            vec![bambu(
                "192.168.1.50",
                Some("01P00A123456789"),
                Some("Workshop P1P")
            )]
        );

        // Two kinds at one address are two things to offer.
        let klipper = Found {
            kind: ConnectionKind::Moonraker,
            host: "192.168.1.50".into(),
            name: None,
            serial: None,
            model: None,
        };
        let both = vec![bambu("192.168.1.50", None, None), klipper];
        assert_eq!(merge(both.clone()), both);

        // Found by a scan (no serial), then announced from two addresses:
        // the third joins the first by address, and so the second by serial.
        let merged = merge(vec![
            bambu("192.168.1.50", None, None),
            bambu(
                "192.168.1.51",
                Some("01P00A123456789"),
                Some("Workshop P1P"),
            ),
            bambu("192.168.1.50", Some("01P00A123456789"), None),
        ]);
        assert_eq!(
            merged,
            vec![bambu(
                "192.168.1.50",
                Some("01P00A123456789"),
                Some("Workshop P1P")
            )]
        );

        // Two Bambu Lab printers stay two.
        let two = vec![
            bambu("192.168.1.50", Some("01P00A123456789"), None),
            bambu("192.168.1.51", Some("01S00C987654321"), None),
        ];
        assert_eq!(merge(two.clone()), two);
    }
}
