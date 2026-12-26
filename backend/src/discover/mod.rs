//! Finding printers on the local network: what a printer announces about
//! itself, and what answers on a printer's port.
//!
//! This module stands alone (no routes, database or app state), so another
//! program can use it as it is.

pub mod ssdp;

use crate::models::ConnectionKind;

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
