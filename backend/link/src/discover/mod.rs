//! Finding printers on the local network: what a printer announces about
//! itself, and what answers on a printer's port.
//!
//! This module stands alone (no routes, database or app state), so another
//! program can use it as it is.

pub mod mdns;
pub mod scan;
pub mod ssdp;

use crate::ConnectionKind;
use std::{net::IpAddr, time::Duration};

/// No home has this many printers: past it, something is flooding the network.
pub const MAX_FOUND: usize = 256;
/// The longest name, model or serial number kept, in characters.
pub const MAX_TEXT: usize = 64;

/// How long announcements and mDNS answers are waited for.
pub const LISTEN: Duration = Duration::from_secs(6);
/// The longest a scan of a range runs.
pub const SCAN_LIMIT: Duration = Duration::from_secs(20);

/// A printer found on the network.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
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
/// though Rollcall's `net::is_private_ip` calls them private. IPv4 only: the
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

/// Text a device sent, made safe to show: no control characters, none
/// that turn the direction of the text around it or that can't be seen,
/// and not longer than a name is. `None` when nothing is left.
pub fn clean(text: &str) -> Option<String> {
    let text = clean_to(text, MAX_TEXT);
    (!text.is_empty()).then_some(text)
}

/// [`clean`] with the limit as a parameter, and an empty text when nothing
/// is left: the one definition of which characters are taken out, for what
/// a printer announces and for what comes through a connector's tunnel
/// ([`crate::tunnel::frame`]).
pub fn clean_to(text: &str, limit: usize) -> String {
    // Marks and overrides for the direction of text, and characters of no
    // width: a name with them can show as another, or reorder what is
    // shown beside it. The joiners that scripts and emoji need stay.
    let hidden = |c: &char| {
        matches!(c,
            '\u{00AD}' | '\u{061C}' | '\u{180E}' | '\u{200B}' | '\u{200E}' | '\u{200F}'
            | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{206F}' | '\u{FEFF}'
            | '\u{FFF9}'..='\u{FFFB}')
    };
    let text: String = text
        .chars()
        .filter(|c| !c.is_control() && !hidden(c))
        .take(limit)
        .collect();
    text.trim().to_string()
}

/// Merges duplicates: the same kind at the same host; keeps the first non-empty name/model/serial.
///
/// The order is the order things were first found in.
///
/// One Bambu Lab serial number at two addresses stays two entries. Nothing
/// heard or asked on the network proves which device is the printer, so a
/// device that copies a printer's serial number must not be able to take
/// the printer's place in the list: both are shown, and the person picks
/// the address they know.
pub fn merge(found: Vec<Found>) -> Vec<Found> {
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
    // One address is one printer of a kind, even when two serial numbers
    // are claimed for it: the first heard stays, the other is dropped. The
    // form can only be filled in for one of them, and listing both would
    // let a made-up announcement add entries without end. The cost: an
    // announcement that names another printer's address, heard first, hides
    // that printer's own serial number from the list.
    a.kind == b.kind && a.host == b.host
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
    fn hidden_characters_are_dropped_and_joiners_kept() {
        let hidden = [
            '\u{00AD}', '\u{061C}', '\u{180E}', '\u{200B}', '\u{200E}', '\u{200F}',
        ]
        .into_iter()
        .chain('\u{202A}'..='\u{202E}')
        .chain('\u{2060}'..='\u{206F}')
        .chain(['\u{FEFF}'])
        .chain('\u{FFF9}'..='\u{FFFB}');
        for c in hidden {
            let text = format!("a{c}b");
            assert_eq!(clean_to(&text, 8), "ab", "U+{:04X}", c as u32);
            assert_eq!(clean(&text).as_deref(), Some("ab"), "U+{:04X}", c as u32);
        }
        // The joiners that scripts and emoji need stay.
        for c in ['\u{200C}', '\u{200D}'] {
            let text = format!("a{c}b");
            assert_eq!(clean_to(&text, 8), text, "U+{:04X}", c as u32);
            assert_eq!(clean(&text), Some(text), "U+{:04X}", c as u32);
        }
        // Control characters go, the limit counts characters, and nothing
        // left is none.
        assert_eq!(clean_to("a\u{7}b\ncdef ", 4), "abcd");
        assert_eq!(clean("\u{200B} \u{FEFF}"), None);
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

        // One serial at two addresses stays two entries: a device that
        // copies a printer's serial number doesn't hide the printer.
        let twice = vec![
            bambu("192.168.1.50", Some("01P00A123456789"), None),
            bambu("192.168.1.51", Some("01P00A123456789"), None),
        ];
        assert_eq!(merge(twice.clone()), twice);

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
        // the third joins the first by address, and the second stays.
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
            vec![
                bambu("192.168.1.50", Some("01P00A123456789"), None),
                bambu(
                    "192.168.1.51",
                    Some("01P00A123456789"),
                    Some("Workshop P1P"),
                ),
            ]
        );

        // Two Bambu Lab printers stay two.
        let two = vec![
            bambu("192.168.1.50", Some("01P00A123456789"), None),
            bambu("192.168.1.51", Some("01S00C987654321"), None),
        ];
        assert_eq!(merge(two.clone()), two);
    }
}
