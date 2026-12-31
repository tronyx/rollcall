//! Which entries of a connector's list can be used, and what an address is:
//! one definition for Rollcall, which keeps only these, and for the connector,
//! which then lists nothing Rollcall would leave out.

use crate::ConnectionKind;
use crate::tunnel::frame::{ListEntry, MAX_HOST};
use std::collections::HashSet;
use std::net::IpAddr;

/// The entries of a connector's list that Rollcall can use, in the connector's
/// order: a kind of printer Rollcall knows, an address that is one, and at least
/// one port. The rest are left out, and so is an entry that is there twice. Host
/// names are kept in lower case, and a port once. The tunnel already cleaned
/// every text and cut it to its limit; what a kind or an address is, it left to
/// this.
pub fn usable(entries: &[ListEntry]) -> Vec<ListEntry> {
    let mut list: Vec<ListEntry> = Vec::new();
    for entry in entries {
        let mut entry = entry.clone();
        let mut seen = HashSet::new();
        entry.ports.retain(|port| *port != 0 && seen.insert(*port));
        // A host name is the same in any case.
        entry.host.make_ascii_lowercase();
        let ok = ConnectionKind::parse(&entry.kind).is_some()
            && is_address(&entry.host)
            && !entry.ports.is_empty();
        if ok && !list.contains(&entry) {
            list.push(entry);
        }
    }
    list
}

/// Whether `host` is written like an address a printer can have: an IPv4
/// or IPv6 address, or a host name of letters, digits and hyphens in
/// parts between dots. Nothing else: no port, no path, no user, no
/// spaces, and no letters outside ASCII, which can look like others.
pub fn is_address(host: &str) -> bool {
    if host.parse::<IpAddr>().is_ok() {
        return true;
    }
    let label = |part: &str| {
        (1..=63).contains(&part.len())
            && part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            && !part.starts_with('-')
            && !part.ends_with('-')
    };
    host.len() <= MAX_HOST && host.split('.').all(label)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(kind: &str, host: &str, ports: &[u16]) -> ListEntry {
        ListEntry {
            kind: kind.into(),
            host: host.into(),
            name: None,
            serial: None,
            model: None,
            ports: ports.to_vec(),
        }
    }

    #[test]
    fn an_address_is_an_ip_or_a_host_name() {
        for ok in [
            "192.168.1.50",
            "fd00::1",
            "::1",
            "voron.local",
            "printer",
            "x1c-01.lan",
            "3dprinter.example.com",
            &format!("{}.local", "a".repeat(63)),
        ] {
            assert!(is_address(ok), "{ok}");
        }
        for bad in [
            "",
            ".",
            "voron.local.",
            ".local",
            "a..b",
            "two words",
            "voron.local:7125",
            "[fd00::1]",
            "fd00::1%eth0",
            "user@voron.local",
            "voron.local/path",
            "http://voron.local",
            "-voron.local",
            "voron-.local",
            "under_score.local",
            "bücher.local",
            "vоron.local",
            "voron.local?x=1",
            "voron.local#x",
            "a\\b",
            &format!("{}.local", "a".repeat(64)),
            &["a"; 128].join("."),
        ] {
            assert!(!is_address(bad), "{bad}");
        }
    }

    #[test]
    fn only_usable_entries_are_kept() {
        let good = entry("bambu", "192.168.1.50", &[8883, 990]);
        let list = [
            good.clone(),
            entry("teapot", "192.168.1.51", &[80]),
            entry("", "192.168.1.51", &[80]),
            entry("BAMBU", "192.168.1.51", &[8883]),
            entry("moonraker", "not an address", &[7125]),
            entry("moonraker", "192.168.1.52", &[]),
            entry("moonraker", "192.168.1.52", &[0]),
            entry("octoprint", "OctoPi.Local", &[0, 80, 5000, 80]),
            entry("octoprint", "octopi.local", &[80, 5000]),
            entry("prusalink", "FD00::1", &[80]),
            good.clone(),
        ];
        assert_eq!(
            usable(&list),
            vec![
                good,
                entry("octoprint", "octopi.local", &[80, 5000]),
                entry("prusalink", "fd00::1", &[80]),
            ]
        );
        assert!(usable(&[]).is_empty());
    }
}
