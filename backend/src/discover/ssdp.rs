//! Bambu Lab printers announce themselves on the local network about every
//! five seconds: an SSDP `NOTIFY` datagram, broadcast to UDP port 2021 (and
//! on some firmware sent to the SSDP multicast group on port 1990).

use super::{Found, Report, merge};
use crate::models::ConnectionKind;
use socket2::{Domain, Protocol, Socket, Type};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4};
use std::time::Duration;
use tokio::net::UdpSocket;

/// The port Bambu Lab printers broadcast their announcements to.
const PORT: u16 = 2021;
/// The port of the announcements sent to the multicast group.
const MULTICAST_PORT: u16 = 1990;
const MULTICAST_GROUP: Ipv4Addr = Ipv4Addr::new(239, 255, 255, 250);
/// What a Bambu Lab printer calls itself in `NT`.
const BAMBU_NT: &str = "urn:bambulab-com:device:3dprinter:1";
/// An announcement is a few hundred bytes. A longer datagram is cut here
/// (and then fails to parse or is read without its tail) or, on Windows,
/// is a failed read, which the listener skips.
const MAX_DATAGRAM: usize = 2048;
/// No home has this many printers: past it, something is flooding the port.
const MAX_FOUND: usize = 256;
/// The longest name, model or serial number kept, in characters.
const MAX_TEXT: usize = 64;

/// Reads one datagram as a Bambu Lab printer's announcement, sent from
/// `from`. `None` for anything else heard on the port.
pub fn parse_notify(datagram: &[u8], from: IpAddr) -> Option<Found> {
    let text = std::str::from_utf8(datagram).ok()?;
    let mut lines = text.lines();
    let method = lines.next()?.split_whitespace().next()?;
    if !method.eq_ignore_ascii_case("NOTIFY") {
        return None;
    }

    let (mut nt, mut usn, mut model, mut name, mut location) = (None, None, None, None, None);
    for line in lines {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let slot = match key.trim().to_ascii_lowercase().as_str() {
            "nt" => &mut nt,
            "usn" => &mut usn,
            "devmodel.bambu.com" => &mut model,
            "devname.bambu.com" => &mut name,
            "location" => &mut location,
            _ => continue,
        };
        // The first of a repeated header counts.
        slot.get_or_insert(value.trim());
    }

    if nt? != BAMBU_NT {
        return None;
    }
    // A serial number is letters and digits; anything else isn't a printer
    // Rollcall could be set up with.
    let serial = usn.filter(|s| {
        !s.is_empty() && s.len() <= MAX_TEXT && s.bytes().all(|b| b.is_ascii_alphanumeric())
    })?;

    // The printer says where it is, but only an address on the local
    // network is believed: otherwise it's where the datagram came from.
    let host = location
        .and_then(|l| l.parse::<IpAddr>().ok())
        .filter(|ip| is_lan_host(*ip))
        .unwrap_or(from);

    Some(Found {
        kind: ConnectionKind::Bambu,
        host: host.to_string(),
        name: name.and_then(clean),
        serial: Some(serial.to_string()),
        model: model.and_then(clean),
    })
}

/// An address a printer on a home or office network has: 10.0.0.0/8,
/// 172.16.0.0/12 or 192.168.0.0/16 (RFC 1918), and nothing else. Both the
/// sender of an announcement and the address it names must pass.
///
/// This is a list of what is believed, not of what is refused, so this
/// machine (loopback), link-local addresses (169.254.169.254 is a cloud's
/// metadata service), carrier NAT and the reserved ranges are all out,
/// though [`crate::net::is_private_ip`] calls them private. IPv4 only: the
/// listener's sockets are IPv4, and Bambu Lab printers announce an IPv4
/// address.
fn is_lan_host(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => ip.is_private(),
        IpAddr::V6(_) => false,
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

/// A UDP socket on every interface's `port`, shared with whatever else
/// listens there (Bambu Studio and OrcaSlicer do).
fn bind(port: u16) -> std::io::Result<UdpSocket> {
    let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    socket.set_reuse_address(true)?;
    // Linux and the BSDs share a port between listeners only with this too.
    // Without it the port is still listened on when nothing else has it.
    #[cfg(all(unix, not(target_os = "solaris"), not(target_os = "illumos")))]
    let _ = socket.set_reuse_port(true);
    socket.set_nonblocking(true)?;
    socket.bind(&SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, port)).into())?;
    UdpSocket::from_std(socket.into())
}

/// Listens for Bambu Lab announcements for `wait`, and reports the printers
/// heard, each once. A port that couldn't be listened on is a note in the
/// report, not a failure: other ways of finding printers still count.
pub async fn listen(wait: Duration) -> Report {
    let broadcast = bind(PORT);
    let multicast = bind(MULTICAST_PORT).inspect(|socket| {
        // Without the group the port still hears broadcasts sent to it.
        let _ = socket.join_multicast_v4(MULTICAST_GROUP, Ipv4Addr::UNSPECIFIED);
    });
    listen_on(broadcast, multicast, wait, is_lan_host).await
}

/// [`listen`], on the sockets for port 2021 and port 1990 as they were
/// bound. Datagrams from a sender that `believed` refuses are dropped; it
/// is [`is_lan_host`] outside the tests, which can only send from this
/// machine.
async fn listen_on(
    broadcast: std::io::Result<UdpSocket>,
    multicast: std::io::Result<UdpSocket>,
    wait: Duration,
    believed: fn(IpAddr) -> bool,
) -> Report {
    let mut notes = Vec::new();
    let (broadcast, multicast) = match (broadcast, multicast) {
        (Err(why), Err(_)) => {
            return Report {
                found: Vec::new(),
                notes: vec![format!(
                    "Couldn't listen on UDP {PORT} for Bambu Lab printers: {why}"
                )],
            };
        }
        (Err(why), Ok(multicast)) => {
            notes.push(if why.kind() == std::io::ErrorKind::AddrInUse {
                format!(
                    "UDP port {PORT} is in use (by Bambu Studio on this machine, for example), \
                     so Bambu Lab printers may not be heard."
                )
            } else {
                format!(
                    "Couldn't listen on UDP {PORT}, so Bambu Lab printers may not be heard: {why}"
                )
            });
            (None, Some(multicast))
        }
        (Ok(broadcast), multicast) => (Some(broadcast), multicast.ok()),
    };

    let mut found = Vec::new();
    let (mut a, mut b) = ([0u8; MAX_DATAGRAM], [0u8; MAX_DATAGRAM]);
    let deadline = tokio::time::Instant::now() + wait;
    while found.len() < MAX_FOUND {
        let heard = tokio::select! {
            _ = tokio::time::sleep_until(deadline) => break,
            heard = recv(broadcast.as_ref(), &mut a) => heard.map(|(n, from)| (&a[..n], from)),
            heard = recv(multicast.as_ref(), &mut b) => heard.map(|(n, from)| (&b[..n], from)),
        };
        // A failed read (Windows reports another datagram's ICMP error
        // this way) is not the end of listening.
        let Ok((datagram, from)) = heard else {
            continue;
        };
        // An announcement comes from the local network or it isn't one.
        if !believed(from.ip()) {
            continue;
        }
        // Printers repeat themselves every few seconds, and on both ports.
        if let Some(printer) = parse_notify(datagram, from.ip())
            && !found.contains(&printer)
        {
            found.push(printer);
        }
    }
    Report {
        found: merge(found),
        notes,
    }
}

/// The next datagram on `socket`; never, when the port couldn't be bound.
async fn recv(socket: Option<&UdpSocket>, buf: &mut [u8]) -> std::io::Result<(usize, SocketAddr)> {
    match socket {
        Some(socket) => socket.recv_from(buf).await,
        None => std::future::pending().await,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOTIFY: &str = "NOTIFY * HTTP/1.1\r\n\
        HOST: 239.255.255.250:1990\r\n\
        Server: UPnP/1.0\r\n\
        Location: 192.168.1.50\r\n\
        NT: urn:bambulab-com:device:3dprinter:1\r\n\
        USN: 01P00A123456789\r\n\
        Cache-Control: max-age=1800\r\n\
        DevModel.bambu.com: C11\r\n\
        DevName.bambu.com: Workshop P1P\r\n\
        DevSignal.bambu.com: -45\r\n\
        DevConnect.bambu.com: lan\r\n\
        DevBind.bambu.com: free\r\n\r\n";

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    fn workshop() -> Found {
        Found {
            kind: ConnectionKind::Bambu,
            host: "192.168.1.50".into(),
            name: Some("Workshop P1P".into()),
            serial: Some("01P00A123456789".into()),
            model: Some("C11".into()),
        }
    }

    #[test]
    fn parse_notify_reads_a_bambu_announcement() {
        assert_eq!(
            parse_notify(NOTIFY.as_bytes(), ip("192.168.1.50")),
            Some(workshop())
        );

        // Bare line feeds, and header names in any case.
        let odd = NOTIFY
            .replace("\r\n", "\n")
            .replace("NT:", "nt:")
            .replace("USN:", "Usn:")
            .replace("DevModel.bambu.com:", "DEVMODEL.BAMBU.COM:")
            .replace("DevName.bambu.com:", "devname.bambu.com:")
            .replace("Location:", "LOCATION:");
        assert_eq!(
            parse_notify(odd.as_bytes(), ip("192.168.1.50")),
            Some(workshop())
        );
    }

    #[test]
    fn parse_notify_ignores_other_devices() {
        let from = ip("192.168.1.50");
        let search = "M-SEARCH * HTTP/1.1\r\n\
            HOST: 239.255.255.250:1990\r\n\
            MAN: \"ssdp:discover\"\r\n\
            ST: urn:bambulab-com:device:3dprinter:1\r\n\
            NT: urn:bambulab-com:device:3dprinter:1\r\n\
            USN: 01P00A123456789\r\n\r\n";
        assert_eq!(parse_notify(search.as_bytes(), from), None);

        let tv = NOTIFY.replace(
            "urn:bambulab-com:device:3dprinter:1",
            "urn:schemas-upnp-org:device:MediaRenderer:1",
        );
        assert_eq!(parse_notify(tv.as_bytes(), from), None);

        let mut broken = NOTIFY.as_bytes().to_vec();
        broken.extend_from_slice(&[0xff, 0xfe]);
        assert_eq!(parse_notify(&broken, from), None);

        assert_eq!(parse_notify(b"", from), None);
        // No serial number: nothing to set a Bambu Lab printer up with.
        let nameless = NOTIFY.replace("USN: 01P00A123456789\r\n", "");
        assert_eq!(parse_notify(nameless.as_bytes(), from), None);
    }

    #[test]
    fn parse_notify_uses_the_sender_when_location_is_missing_or_odd() {
        let from = ip("192.168.1.77");
        let host = |datagram: String| parse_notify(datagram.as_bytes(), from).map(|f| f.host);

        let missing = NOTIFY.replace("Location: 192.168.1.50\r\n", "");
        assert_eq!(host(missing).as_deref(), Some("192.168.1.77"));

        // An address on the internet, this machine, or no address at all:
        // an announcement can't point Rollcall somewhere else.
        for odd in [
            "8.8.8.8",
            "127.0.0.1",
            "0.0.0.0",
            "0.1.2.3",
            "169.254.169.254",
            "169.254.10.20",
            "100.64.0.1",
            "192.0.2.1",
            "240.0.0.1",
            "255.255.255.255",
            "239.255.255.250",
            "::1",
            "fd00::50",
            "printer.example.com",
            "http://192.168.1.50/",
            "",
        ] {
            let datagram = NOTIFY.replace("Location: 192.168.1.50", &format!("Location: {odd}"));
            assert_eq!(
                host(datagram).as_deref(),
                Some("192.168.1.77"),
                "Location: {odd}"
            );
        }

        // A private one is believed.
        assert_eq!(host(NOTIFY.to_string()).as_deref(), Some("192.168.1.50"));
    }

    #[test]
    fn only_home_network_addresses_are_believed() {
        for lan in ["10.0.0.5", "172.16.0.1", "172.31.255.254", "192.168.1.50"] {
            assert!(is_lan_host(ip(lan)), "{lan}");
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
            assert!(!is_lan_host(ip(other)), "{other}");
        }
    }

    /// A socket of the listener's on a port nothing else has, with
    /// `datagrams` already sent to it from this machine (127.0.0.1).
    async fn sent(datagrams: &[&str]) -> std::io::Result<UdpSocket> {
        let socket = bind(0)?;
        let port = socket.local_addr()?.port();
        let sender = UdpSocket::bind(("127.0.0.1", 0)).await?;
        for datagram in datagrams {
            sender
                .send_to(datagram.as_bytes(), ("127.0.0.1", port))
                .await?;
        }
        Ok(socket)
    }

    #[tokio::test]
    async fn listen_lists_a_printer_heard_twice_once() {
        let wait = Duration::from_millis(300);
        // The tests can only send from 127.0.0.1, which the listener
        // refuses, so here every sender is believed.
        let anyone: fn(IpAddr) -> bool = |_| true;
        let other = NOTIFY
            .replace("192.168.1.50", "192.168.1.51")
            .replace("01P00A123456789", "01S00C987654321")
            .replace("Workshop P1P", "Office X1C");

        // On one port: the same announcement three times around another
        // printer's, and something that isn't an announcement.
        let heard = sent(&[
            NOTIFY,
            "M-SEARCH * HTTP/1.1\r\n\r\n",
            NOTIFY,
            &other,
            NOTIFY,
        ])
        .await;
        let report = listen_on(heard, busy(), wait, anyone).await;
        assert_eq!(report.found.len(), 2, "{:?}", report.found);
        assert_eq!(report.found[0], workshop());
        assert_eq!(report.found[1].host, "192.168.1.51");
        assert!(report.notes.is_empty(), "{:?}", report.notes);

        // On both ports.
        let report = listen_on(sent(&[NOTIFY]).await, sent(&[NOTIFY]).await, wait, anyone).await;
        assert_eq!(report.found, vec![workshop()]);
    }

    #[tokio::test]
    async fn listen_drops_an_announcement_from_this_machine() {
        // As `listen` runs it: a 127.0.0.1 sender is any program on the
        // machine Rollcall runs on, not a printer.
        let heard = sent(&[NOTIFY]).await;
        let report = listen_on(heard, busy(), Duration::from_millis(300), is_lan_host).await;
        assert!(report.found.is_empty(), "{:?}", report.found);
    }

    fn denied_text() -> String {
        std::io::Error::from(std::io::ErrorKind::PermissionDenied).to_string()
    }

    fn busy() -> std::io::Result<UdpSocket> {
        Err(std::io::Error::from(std::io::ErrorKind::AddrInUse))
    }

    #[tokio::test]
    async fn listen_reports_a_busy_port() {
        let wait = Duration::from_millis(100);

        // Bambu Studio, or a second Rollcall, already holding the port and
        // not sharing it. (When this bind fails, something else has it,
        // which tests the same thing.) Whether Rollcall can share it then
        // depends on the system: either way it answers, and a note is
        // about the port.
        let _held = std::net::UdpSocket::bind(("0.0.0.0", PORT));
        let report = listen(wait).await;
        assert!(report.notes.len() <= 1, "{:?}", report.notes);
        assert!(
            report.notes.iter().all(|n| n.contains("2021")),
            "{:?}",
            report.notes
        );

        // 2021 taken, 1990 free: still listening, with a note.
        let report = listen_on(busy(), bind(0), wait, is_lan_host).await;
        assert_eq!(report.notes.len(), 1);
        assert!(report.notes[0].contains("2021"), "{:?}", report.notes);
        assert!(report.notes[0].contains("in use"), "{:?}", report.notes);

        // 2021 not to be had for another reason: the note gives the reason
        // and doesn't blame another program.
        let denied = Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied));
        let report = listen_on(denied, bind(0), wait, is_lan_host).await;
        assert_eq!(report.notes.len(), 1);
        assert!(report.notes[0].contains("2021"), "{:?}", report.notes);
        assert!(!report.notes[0].contains("in use"), "{:?}", report.notes);
        assert!(
            report.notes[0].ends_with(&denied_text()),
            "{:?}",
            report.notes
        );

        // Neither: nothing found, and why.
        let report = listen_on(busy(), busy(), wait, is_lan_host).await;
        assert!(report.found.is_empty());
        assert_eq!(report.notes.len(), 1);
        assert!(
            report.notes[0].starts_with("Couldn't listen on UDP 2021 for Bambu Lab printers: "),
            "{:?}",
            report.notes
        );

        // 2021 bound: nothing to say, whatever became of 1990.
        assert!(
            listen_on(bind(0), busy(), wait, is_lan_host)
                .await
                .notes
                .is_empty()
        );
        assert!(
            listen_on(bind(0), bind(0), wait, is_lan_host)
                .await
                .notes
                .is_empty()
        );
    }
}
