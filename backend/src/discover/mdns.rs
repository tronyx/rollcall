//! Klipper (through Moonraker), OctoPrint and PrusaLink printers answer
//! when asked over mDNS who offers their service on the local network.

use super::{Found, MAX_FOUND, clean, default_port, is_lan_host, merge};
use crate::models::ConnectionKind;
use futures_util::StreamExt;
use mdns_sd::{ServiceDaemon, ServiceEvent};
use std::net::{IpAddr, Ipv4Addr};
use std::time::Duration;

/// The mDNS service type each kind of printer announces, as its own source
/// has it:
///
/// - Klipper: Moonraker's `zeroconf` component registers
///   `_moonraker._tcp.local.` (`ZC_SERVICE_TYPE`) on Moonraker's own port,
///   7125 unless changed. It only does so when `[zeroconf]` is in
///   `moonraker.conf`, so many Klipper printers are silent here; the range
///   scan still finds them.
///   <https://github.com/Arksine/moonraker/blob/master/moonraker/components/zeroconf.py>
/// - OctoPrint: its bundled Discovery plugin registers `_octoprint._tcp`
///   (made `_octoprint._tcp.local.`) on OctoPrint's public port. It also
///   registers `_http._tcp`, which every web server on the network may, so
///   that one isn't asked for.
///   <https://github.com/OctoPrint/OctoPrint/blob/master/src/octoprint/plugins/discovery/__init__.py>
/// - PrusaLink in the printer's own firmware (MK4, MK3.5, XL, MINI, CORE
///   One): `prusalink_service` is `_prusalink` over TCP on port 80.
///   <https://github.com/prusa3d/Prusa-Firmware-Buddy/blob/master/lib/WUI/mdns/mdns.c>
///
/// Bambu Lab printers don't use mDNS: see [`super::ssdp`].
pub const SERVICES: &[(&str, ConnectionKind)] = &[
    ("_moonraker._tcp.local.", ConnectionKind::Moonraker),
    ("_octoprint._tcp.local.", ConnectionKind::OctoPrint),
    ("_prusalink._tcp.local.", ConnectionKind::PrusaLink),
];

/// One answer as a printer to offer: an instance called `instance` of
/// `service_type` (one of [`SERVICES`]), at `addrs` on `port`.
///
/// `None` for a service Rollcall doesn't connect to, and for one with no
/// address on the local network ([`is_lan_host`]): an answer can name any
/// address at all, and the form is only filled in with one a printer at
/// home has. Of several, the lowest, so the same answer always gives the
/// same address. Who sent the answer isn't checked, as it is for Bambu Lab
/// announcements: the mDNS library doesn't say.
pub fn to_found(service_type: &str, instance: &str, addrs: &[IpAddr], port: u16) -> Option<Found> {
    let (_, kind) = SERVICES
        .iter()
        .find(|(known, _)| known.eq_ignore_ascii_case(service_type))?;
    if port == 0 {
        return None;
    }
    let ip: Ipv4Addr = addrs
        .iter()
        .filter(|ip| is_lan_host(**ip))
        .filter_map(|ip| match ip {
            IpAddr::V4(ip) => Some(*ip),
            IpAddr::V6(_) => None,
        })
        .min()?;
    let host = if Some(port) == default_port(*kind) {
        ip.to_string()
    } else {
        format!("{ip}:{port}")
    };
    Some(Found {
        kind: *kind,
        host,
        name: clean(instance),
        serial: None,
        model: None,
    })
}

/// The mDNS daemon (a thread of its own), shut down when browsing ends,
/// however it ends: the request that asked may be dropped part-way.
struct Daemon(ServiceDaemon);

impl Drop for Daemon {
    fn drop(&mut self) {
        // Shutting down is a command put in the daemon's queue. A full
        // queue is tried once more; if it is still full, the thread and
        // its sockets on port 5353 stay until Rollcall stops (waiting
        // here would hold up everything else). Already gone is as good
        // as shut down.
        if matches!(self.0.shutdown(), Err(mdns_sd::Error::Again)) {
            let _ = self.0.shutdown();
        }
    }
}

/// Puts one answer, from the instance with this full name, in the list.
/// A later answer from the same instance replaces the earlier one, unless
/// it has nothing to offer. An instance with nothing to offer yet isn't
/// listed, so it can't crowd printers out; past [`MAX_FOUND`] instances,
/// new ones are dropped.
fn keep(heard: &mut Vec<(String, Option<Found>)>, fullname: &str, found: Option<Found>) {
    match heard.iter().position(|(name, _)| name == fullname) {
        Some(at) => heard[at].1 = found.or(heard[at].1.take()),
        None if found.is_some() && heard.len() < MAX_FOUND => {
            heard.push((fullname.to_string(), found));
        }
        None => {}
    }
}

/// Asks the local network for every kind of printer in [`SERVICES`], and
/// lists those that answer within `wait`, each once.
///
/// `Err` with the reason when mDNS can't be used at all on this machine.
pub async fn browse(wait: Duration) -> Result<Vec<Found>, String> {
    let daemon = Daemon(ServiceDaemon::new().map_err(|why| format!("Couldn't use mDNS: {why}"))?);
    let mut answers = Vec::with_capacity(SERVICES.len());
    for (service, _) in SERVICES {
        let events = daemon
            .0
            .browse(service)
            .map_err(|why| format!("Couldn't ask for {service} over mDNS: {why}"))?;
        answers.push(events.into_stream());
    }
    let mut answers = futures_util::stream::select_all(answers);

    // By full name: a printer's answer comes again as more of its
    // addresses are learned (and once for each interface it was heard
    // on), and the last says the most.
    let mut heard: Vec<(String, Option<Found>)> = Vec::new();
    let deadline = tokio::time::Instant::now() + wait;
    loop {
        let event = tokio::select! {
            _ = tokio::time::sleep_until(deadline) => break,
            event = answers.next() => event,
        };
        let resolved = match event {
            Some(ServiceEvent::ServiceResolved(resolved)) => resolved,
            Some(_) => continue,
            // The daemon stopped by itself: what was heard is all there is.
            None => break,
        };
        let addrs: Vec<IpAddr> = resolved
            .addresses
            .iter()
            .map(|ip| ip.to_ip_addr())
            .collect();
        let found = to_found(
            &resolved.ty_domain,
            &mdns_sd::instance_name_unescaped(&resolved.fullname),
            &addrs,
            resolved.port,
        );
        keep(&mut heard, &resolved.fullname, found);
    }
    drop(daemon);
    Ok(merge(
        heard.into_iter().filter_map(|(_, found)| found).collect(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ips(addrs: &[&str]) -> Vec<IpAddr> {
        addrs.iter().map(|a| a.parse().unwrap()).collect()
    }

    fn usual_port(kind: ConnectionKind) -> u16 {
        match kind {
            ConnectionKind::Moonraker => 7125,
            ConnectionKind::OctoPrint | ConnectionKind::PrusaLink => 80,
            ConnectionKind::Bambu => unreachable!("Bambu Lab printers don't use mDNS"),
        }
    }

    #[test]
    fn to_found_maps_each_service() {
        let kinds: Vec<_> = SERVICES.iter().map(|(_, kind)| *kind).collect();
        assert_eq!(
            kinds,
            [
                ConnectionKind::Moonraker,
                ConnectionKind::OctoPrint,
                ConnectionKind::PrusaLink
            ]
        );

        let lan = ips(&["192.168.1.60"]);
        for (service, kind) in SERVICES {
            assert!(service.ends_with("._tcp.local."), "{service}");
            let found = to_found(service, "voron", &lan, usual_port(*kind));
            assert_eq!(
                found,
                Some(Found {
                    kind: *kind,
                    host: "192.168.1.60".into(),
                    name: Some("voron".into()),
                    serial: None,
                    model: None,
                }),
                "{service}"
            );
        }

        // Not the kind's own port: the address names it.
        let host = |service, port| to_found(service, "voron", &lan, port).map(|f| f.host);
        assert_eq!(
            host("_octoprint._tcp.local.", 8080).as_deref(),
            Some("192.168.1.60:8080")
        );
        assert_eq!(
            host("_moonraker._tcp.local.", 80).as_deref(),
            Some("192.168.1.60:80")
        );
        assert_eq!(
            host("_prusalink._tcp.local.", 7125).as_deref(),
            Some("192.168.1.60:7125")
        );
        // The type as another device may spell it.
        assert_eq!(
            host("_OctoPrint._TCP.local.", 80).as_deref(),
            Some("192.168.1.60")
        );
    }

    #[test]
    fn to_found_ignores_what_is_not_a_printer_on_the_lan() {
        let found = |service, addrs: &[&str], port| to_found(service, "voron", &ips(addrs), port);

        // Nowhere on the local network to reach it.
        for addrs in [
            &[][..],
            &["fe80::1"],
            &["8.8.8.8"],
            &["127.0.0.1"],
            &["169.254.10.20"],
            &["169.254.169.254"],
            &["100.64.0.1"],
            &["fd00::50"],
            &["::ffff:192.168.1.60"],
            &["fe80::1", "8.8.8.8", "::1"],
        ] {
            assert_eq!(
                found("_octoprint._tcp.local.", addrs, 80),
                None,
                "{addrs:?}"
            );
        }

        // A service Rollcall doesn't connect to, and no port at all.
        let lan = &["192.168.1.60"];
        assert_eq!(found("_http._tcp.local.", lan, 80), None);
        assert_eq!(found("_octoprint._udp.local.", lan, 80), None);
        assert_eq!(found("", lan, 80), None);
        assert_eq!(found("_octoprint._tcp.local.", lan, 0), None);
    }

    #[test]
    fn to_found_prefers_a_private_ipv4_address() {
        let host = |addrs: &[&str]| {
            to_found("_moonraker._tcp.local.", "voron", &ips(addrs), 7125).map(|f| f.host)
        };
        assert_eq!(
            host(&["fe80::1", "192.168.1.60"]).as_deref(),
            Some("192.168.1.60")
        );
        assert_eq!(
            host(&["2001:db8::1", "8.8.8.8", "10.0.0.7", "fd00::50"]).as_deref(),
            Some("10.0.0.7")
        );
        // Two of them (Wi-Fi and a cable): the same one whatever the order.
        assert_eq!(
            host(&["192.168.1.60", "10.0.0.7"]).as_deref(),
            Some("10.0.0.7")
        );
        assert_eq!(
            host(&["10.0.0.7", "192.168.1.60"]).as_deref(),
            Some("10.0.0.7")
        );
    }

    #[test]
    fn to_found_cleans_the_name() {
        let name = |instance: &str| {
            to_found(
                "_octoprint._tcp.local.",
                instance,
                &ips(&["192.168.1.60"]),
                80,
            )
            .expect("still a printer")
            .name
        };
        assert_eq!(
            name("OctoPrint instance \"Ender\"").as_deref(),
            Some("OctoPrint instance \"Ender\"")
        );
        assert_eq!(name("  Ender\u{7}\r\n ").as_deref(), Some("Ender"));
        assert_eq!(name(""), None);
        assert_eq!(name(" \t"), None);
        assert_eq!(name(&"x".repeat(500)).map(|n| n.len()), Some(64));
    }

    #[test]
    fn keep_lists_an_instance_heard_again_once() {
        let service = "_moonraker._tcp.local.";
        let answer = |addrs: &[&str]| to_found(service, "Moonraker @ voron", &ips(addrs), 7125);
        let full = "Moonraker @ voron._moonraker._tcp.local.";
        let mut heard = Vec::new();

        // First with no address to use, then one, then both of its
        // interfaces, then again with none.
        keep(&mut heard, full, answer(&["fe80::1"]));
        keep(&mut heard, full, answer(&["192.168.1.60"]));
        keep(&mut heard, full, answer(&["192.168.1.60", "10.0.0.7"]));
        keep(&mut heard, full, answer(&["fe80::1"]));
        assert_eq!(heard.len(), 1);
        assert_eq!(heard[0].1, answer(&["10.0.0.7"]));
        assert!(heard[0].1.is_some());

        // Another instance is another printer.
        let other = "Moonraker @ ender._moonraker._tcp.local.";
        keep(&mut heard, other, answer(&["192.168.1.61"]));
        assert_eq!(heard.len(), 2);

        // Made-up instances without end don't make a list without end.
        for n in 0..MAX_FOUND * 2 {
            keep(
                &mut heard,
                &format!("{n}.{service}"),
                answer(&["192.168.1.62"]),
            );
        }
        assert_eq!(heard.len(), MAX_FOUND);

        // Instances with no address to use take no place in the list.
        let mut heard = Vec::new();
        for n in 0..MAX_FOUND {
            keep(&mut heard, &format!("{n}.{service}"), answer(&["8.8.8.8"]));
        }
        assert!(heard.is_empty());
        keep(&mut heard, full, answer(&["192.168.1.60"]));
        assert_eq!(heard.len(), 1);
    }

    #[tokio::test]
    async fn browse_answers_when_nothing_does() {
        // Whatever this machine's network is (none at all, or mDNS port
        // 5353 not to be had), browsing ends in time, with a list or a
        // reason.
        let wait = Duration::from_millis(200);
        let started = std::time::Instant::now();
        match browse(wait).await {
            Ok(found) => assert!(found.len() <= MAX_FOUND),
            Err(why) => assert!(!why.is_empty()),
        }
        assert!(started.elapsed() < Duration::from_secs(5));
    }
}
