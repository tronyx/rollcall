//! Finding printers, to fill in a printer's connection with: on the network
//! Rollcall is on, and on the lists of the Rollcall Connectors that are
//! connected. Nothing here saves anything, and no Rollcall Connector is asked to
//! look: a Rollcall Connector's list is what the Rollcall Connector has already
//! sent.

use crate::openapi::area;
use crate::{
    AppState,
    auth::{CurrentUser, Rights},
    discover::{Found, Report, clean, default_port, scan::RangeError, scan::parse_range},
    error::{AppError, AppResult},
    models::{ConnectionConnector, ConnectionKind, DiscoveryResult, FoundPrinter, ScanRange, User},
    repo::{accounts, connections, connectors},
    tunnel::frame::ListEntry,
};
use axum::{Json, extract::State};
use utoipa_axum::{router::OpenApiRouter, routes};

pub fn routes() -> OpenApiRouter<AppState> {
    area(
        "Printer discovery",
        OpenApiRouter::default()
            .routes(routes!(listen))
            .routes(routes!(scan)),
    )
}

/// Who may look for printers: an admin, and anyone else who can change
/// things while an admin has local network addresses on for everyone, the
/// rule [`super::check_target`] has for a printer's address. Looking makes
/// Rollcall send to the network, so an account or API token that only
/// reads doesn't ([`check_writes`]).
async fn check_may_look(s: &AppState, me: &User, rights: Rights) -> AppResult<()> {
    check_writes(rights)?;
    if me.is_admin || accounts::local_network_for_all(&s.pool).await? {
        return Ok(());
    }
    Err(AppError::Forbidden(
        "Local network addresses are off for non-admins, so only an admin can look for \
         printers. An admin can turn them on in Settings › Accounts."
            .into(),
    ))
}

/// Finding printers is for filling in a connection, which an account or
/// API token that only reads can't save.
fn check_writes(rights: Rights) -> AppResult<()> {
    if rights.can_write() {
        Ok(())
    } else {
        Err(rights.refusal())
    }
}

/// On a hosted Rollcall there is no looking for printers, for anyone: the
/// network it would look on is the hosting's. Asked before anything else.
fn check_not_hosted() -> AppResult<()> {
    if crate::net::hosted() {
        return Err(AppError::NotHere(crate::net::HOSTED_NO_DISCOVERY));
    }
    Ok(())
}

/// The 409 while another search, a listen or a scan, has the turn.
fn busy() -> AppError {
    AppError::Conflict(
        "Rollcall is already looking for printers. Try again in a few seconds.".into(),
    )
}

/// A connection's address as it is compared: no spaces, one case, and
/// without the port when it is the one its kind of printer has anyway.
fn same_address(kind: Option<ConnectionKind>, host: &str) -> String {
    let host = host.trim().to_ascii_lowercase();
    let usual = kind
        .and_then(default_port)
        .and_then(|port| host.strip_suffix(&format!(":{port}")));
    match usual {
        // `fe80::80` has no port to take off.
        Some(bare) if !bare.contains(':') || bare.ends_with(']') => bare.to_string(),
        _ => host,
    }
}

/// Whether `found` is the printer the connection `have` is to: at the same
/// address by the same way, or a Bambu Lab printer with the same serial number.
/// `through` is the Rollcall Connector whose list `found` is on, None for one
/// Rollcall found itself. An address is one on the network of whoever connects
/// to it, so the same address by another way is another device; a serial number
/// is the printer's own, whatever the way.
fn is_set_up(found: &Found, through: Option<uuid::Uuid>, have: &connections::Stored) -> bool {
    // A connection that lost its connector names none, and its address is
    // still one on that connector's network: it goes no way at all.
    if !have.connector_removed
        && through == have.connector_id
        && same_address(Some(found.kind), &found.host) == same_address(have.kind(), &have.host)
    {
        return true;
    }
    let serial = |s: &Option<String>| {
        s.as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_ascii_lowercase)
    };
    found.kind == ConnectionKind::Bambu
        && have.kind() == Some(ConnectionKind::Bambu)
        && serial(&found.serial).is_some_and(|found| Some(found) == serial(&have.serial))
}

/// `found`, marked when one of `mine` is a connection to it already.
fn shown(
    found: Found,
    connector: Option<&ConnectionConnector>,
    mine: &[connections::Stored],
) -> FoundPrinter {
    let through = connector.map(|h| h.id);
    FoundPrinter {
        set_up: mine.iter().any(|have| is_set_up(&found, through, have)),
        kind: found.kind,
        host: found.host,
        name: found.name,
        serial: found.serial,
        model: found.model,
        connector: connector.cloned(),
    }
}

/// `report` for `me`: each printer marked when `me` has it set up already.
async fn result(s: &AppState, me: &User, report: Report) -> AppResult<DiscoveryResult> {
    let mine = connections::list(&s.pool, me.id).await?;
    let found = report.found.into_iter();
    Ok(DiscoveryResult {
        printers: found.map(|found| shown(found, None, &mine)).collect(),
        notes: report.notes,
    })
}

/// An address and a port as a connection's address has them: an IPv6
/// address in brackets.
fn with_port(host: &str, port: u16) -> String {
    if host.contains(':') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    }
}

/// The printers one entry of a Rollcall Connector's list stands for, as found
/// printers. A Bambu Lab printer is one, at its address: its ports are fixed.
/// The others are one for each port the Rollcall Connector will connect to, with
/// the port in the address unless it is the one that kind of printer has anyway.
/// An entry of a kind Rollcall doesn't know is none.
///
/// The list came from another machine. The tunnel cleaned its texts and
/// [`rollcall_link::addr::usable`] checked the kind and the address; the texts
/// are cleaned here once more, as what a printer announces is, so nothing
/// that is shown or filled into a form rests on that having happened.
fn listed(entry: &ListEntry) -> Vec<Found> {
    let Some(kind) = ConnectionKind::parse(&entry.kind) else {
        return Vec::new();
    };
    let text = |s: &Option<String>| s.as_deref().and_then(clean);
    let at = |host: String| Found {
        kind,
        host,
        name: text(&entry.name),
        serial: text(&entry.serial),
        model: text(&entry.model),
    };
    match default_port(kind) {
        None => vec![at(entry.host.clone())],
        Some(usual) => {
            let ports = entry.ports.iter();
            ports
                .map(|port| match *port == usual {
                    true => at(entry.host.clone()),
                    false => at(with_port(&entry.host, *port)),
                })
                .collect()
        }
    }
}

/// What the Rollcall Connectors have on their lists, for `me`: each printer with
/// its Rollcall Connector, in the order of the Rollcall Connectors' names. A
/// paired Rollcall Connector that shows no printer gets a note that says what to
/// do about it: one that isn't connected has no list to show, and one that is
/// may have nothing on its list yet. None when no Rollcall Connector is paired
/// at all.
async fn from_connectors(s: &AppState, me: &User) -> AppResult<Option<DiscoveryResult>> {
    let mine = connections::list(&s.pool, me.id).await?;
    let lists = s.connectors.lists();
    let mut printers = Vec::new();
    for (id, name, entries) in &lists {
        let connector = ConnectionConnector {
            id: *id,
            name: name.clone(),
        };
        let found = entries.iter().flat_map(listed);
        printers.extend(found.map(|found| shown(found, Some(&connector), &mine)));
    }
    let all = connectors::list(&s.pool).await?;
    let paired: Vec<_> = all.into_iter().filter(|h| h.paired).collect();
    if paired.is_empty() {
        return Ok(None);
    }
    let mut notes = Vec::new();
    for connector in paired {
        match lists.iter().find(|(id, ..)| *id == connector.id) {
            None => notes.push(format!(
                "{} isn't connected, so its printers aren't listed. Start the Rollcall \
                 Connector on your network.",
                connector.name
            )),
            Some((_, _, entries)) if entries.is_empty() => notes.push(format!(
                "{} has no printers on its list. Add your printers on the Rollcall Connector's own page.",
                connector.name
            )),
            Some(_) => {}
        }
    }
    Ok(Some(DiscoveryResult { printers, notes }))
}

/// `GET /api/printer-discovery`: the printers that announce themselves on
/// the network Rollcall is on. It listens for 6 seconds before it answers.
#[utoipa::path(
    get,
    path = "/printer-discovery",
    summary = "Find the printers that announce themselves on the local network, and those on the Rollcall Connectors' lists",
    description = "Listens for 6 seconds for Bambu Lab printers' announcements and for Klipper \
                   (Moonraker), OctoPrint and PrusaLink over mDNS, then answers. One search \
                   runs at a time, a listen or a scan. For admins, and for others while an \
                   admin has local network addresses on for everyone. Rollcall in a container \
                   on its own network hears nothing: scan an address range instead. After those \
                   come the printers on the list of each Rollcall Connector that is connected, \
                   each with its `connector`: no Rollcall Connector is asked to look, the list \
                   is what it has sent. They are for the accounts that may connect a printer \
                   through a Rollcall Connector, which elsewhere than on a hosted Rollcall are \
                   the same accounts. A paired Rollcall Connector that shows no printer is \
                   named in `notes`, with what to do: it isn't connected, or its list is empty. \
                   A hosted Rollcall doesn't listen: once a Rollcall Connector is paired it \
                   answers at once, with the Rollcall Connectors' lists only, for admins and \
                   members.",
    responses(
        (status = 200, body = DiscoveryResult),
        (status = 403, description = "A view-only account, an API token that only reads, or not an admin while local network addresses are off for non-admins.", body = crate::openapi::ApiError),
        (status = 404, description = "On a hosted Rollcall that has no paired Rollcall Connector: there is nowhere to find a printer.", body = crate::openapi::ApiError),
        (status = 409, description = "Another search for printers is running, a listen or a scan.", body = crate::openapi::ApiError),
    ),
)]
async fn listen(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    rights: Rights,
) -> AppResult<Json<DiscoveryResult>> {
    // Each half under its own rule. A hosted Rollcall looks nowhere itself,
    // so there it is the connectors' lists or nothing.
    if crate::net::hosted() {
        check_writes(rights)?;
        super::connectors::check_may_use(&s, &me, rights).await?;
        // No paired connector: as before there were connectors. With one, the
        // answer is its list, also while that is empty or the connector away.
        let Some(found) = from_connectors(&s, &me).await? else {
            return Err(AppError::NotHere(crate::net::HOSTED_NO_DISCOVERY));
        };
        return Ok(Json(found));
    }
    check_may_look(&s, &me, rights).await?;
    let report = s.discovery.listen().await.ok_or_else(busy)?;
    let mut found = result(&s, &me, report).await?;
    // The connectors' half is read after the listen, so it is as the connectors
    // stand when the answer goes out, not six seconds before.
    //
    // Elsewhere than hosted, whoever may look may use a connector, by the same
    // switch. It is asked all the same, so the two rules can't drift apart
    // unseen. Only a refusal leaves the connectors' half out, which takes the
    // switch being turned off between the two checks: then a member is
    // refused one way and an admin's narrower token the other. Anything
    // else that goes wrong is not an answer.
    let connectors = match super::connectors::check_may_use(&s, &me, rights).await {
        Ok(()) => from_connectors(&s, &me).await?,
        Err(AppError::Forbidden(_) | AppError::Denied { .. }) => None,
        Err(e) => return Err(e),
    };
    if let Some(connectors) = connectors {
        found.printers.extend(connectors.printers);
        found.notes.extend(connectors.notes);
    }
    Ok(Json(found))
}

/// `POST /api/printer-discovery/scan` with `{"range": …}`: the printers
/// that answer in a range of local network addresses.
#[utoipa::path(
    post,
    path = "/printer-discovery/scan",
    summary = "Find printers by scanning a range of local network addresses",
    description = "Asks each address on the ports printers use (8883, and 990 to check a Bambu Lab \
                   printer, 7125, 80 and 5000) what it is, for 20 seconds at most. One search runs at a time, a listen or a scan. The same accounts \
                   may use it as may listen.",
    responses(
        (status = 200, body = DiscoveryResult),
        (status = 400, description = "The range isn't one, isn't on a local network, or is more than a /24.", body = crate::openapi::ApiError),
        (status = 403, description = "A view-only account, an API token that only reads, or not an admin while local network addresses are off for non-admins.", body = crate::openapi::ApiError),
        (status = 404, description = "On a hosted Rollcall, which scans nothing: no Rollcall Connector is asked to scan either.", body = crate::openapi::ApiError),
        (status = 409, description = "Another search for printers is running, a listen or a scan.", body = crate::openapi::ApiError),
    ),
)]
async fn scan(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    rights: Rights,
    Json(body): Json<ScanRange>,
) -> AppResult<Json<DiscoveryResult>> {
    check_not_hosted()?;
    check_may_look(&s, &me, rights).await?;
    let hosts = parse_range(&body.range).map_err(|why| {
        AppError::BadRequest(
            match why {
                RangeError::NotParsed => {
                    "Enter a range like 192.168.1.0/24, 192.168.1.20-192.168.1.40 or one address."
                }
                RangeError::NotPrivate => "Only addresses on your local network can be scanned.",
                RangeError::TooBig => "Scan at most 256 addresses (a /24) at a time.",
            }
            .into(),
        )
    })?;
    let report = s.discovery.scan(hosts).await.ok_or_else(busy)?;
    Ok(Json(result(&s, &me, report).await?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(kind: ConnectionKind, host: &str, serial: Option<&str>) -> Found {
        Found {
            kind,
            host: host.into(),
            name: None,
            serial: serial.map(Into::into),
            model: None,
        }
    }

    fn have(kind: &str, host: &str, serial: Option<&str>) -> connections::Stored {
        connections::Stored {
            printer_id: uuid::Uuid::new_v4(),
            owner_id: uuid::Uuid::new_v4(),
            kind: kind.into(),
            host: host.into(),
            serial: serial.map(Into::into),
            username: None,
            secret: None,
            enabled: true,
            cert_pin: None,
            cert_seen: None,
            connector_id: None,
            connector_removed: false,
            enabled_before_removal: false,
        }
    }

    #[test]
    fn a_printer_is_known_by_its_address_or_its_bambu_serial() {
        use ConnectionKind::{Bambu, Moonraker, OctoPrint};
        // The same address, however it was typed.
        for (kind, host) in [
            ("moonraker", "192.168.1.9"),
            ("moonraker", " 192.168.1.9:7125 "),
            ("octoprint", "192.168.1.9"),
        ] {
            assert!(
                is_set_up(
                    &found(Moonraker, "192.168.1.9", None),
                    None,
                    &have(kind, host, None)
                ),
                "{kind} at {host}"
            );
        }
        assert!(is_set_up(
            &found(OctoPrint, "192.168.1.9:5000", None),
            None,
            &have("octoprint", "192.168.1.9:5000", None)
        ));
        assert!(!is_set_up(
            &found(Moonraker, "192.168.1.9", None),
            None,
            &have("moonraker", "voron.local", None)
        ));
        // Another port is another thing to connect to.
        for (kind, host) in [
            ("octoprint", "192.168.1.9:5000"),
            ("moonraker", "192.168.1.9:80"),
            ("moonraker", "192.168.1.90"),
        ] {
            assert!(
                !is_set_up(
                    &found(Moonraker, "192.168.1.9", None),
                    None,
                    &have(kind, host, None)
                ),
                "{kind} at {host}"
            );
        }

        // A Bambu Lab printer that moved is known by its serial number.
        let moved = found(Bambu, "192.168.1.50", Some("01P00A123456789"));
        assert!(is_set_up(
            &moved,
            None,
            &have("bambu", "192.168.1.77", Some(" 01p00a123456789 "))
        ));
        assert!(!is_set_up(
            &moved,
            None,
            &have("bambu", "192.168.1.77", Some("01S00C987654321"))
        ));
        // No serial number heard, or none saved, is no match.
        assert!(!is_set_up(
            &found(Bambu, "192.168.1.50", None),
            None,
            &have("bambu", "192.168.1.77", None)
        ));
        assert!(!is_set_up(
            &found(Bambu, "192.168.1.50", Some("")),
            None,
            &have("bambu", "192.168.1.77", Some(""))
        ));
        // Only between Bambu Lab printers.
        assert!(!is_set_up(
            &moved,
            None,
            &have("moonraker", "192.168.1.77", Some("01P00A123456789"))
        ));
    }

    #[test]
    fn an_address_is_known_only_by_the_same_way() {
        use ConnectionKind::{Bambu, Moonraker};
        let connector = uuid::Uuid::new_v4();
        let through = |connector: Option<uuid::Uuid>| connections::Stored {
            connector_id: connector,
            ..have("moonraker", "192.168.1.9", None)
        };
        let voron = found(Moonraker, "192.168.1.9", None);
        assert!(is_set_up(
            &voron,
            Some(connector),
            &through(Some(connector))
        ));
        assert!(is_set_up(&voron, None, &through(None)));
        // The same address on another network is another device.
        assert!(!is_set_up(&voron, None, &through(Some(connector))));
        assert!(!is_set_up(&voron, Some(connector), &through(None)));
        let other = Some(uuid::Uuid::new_v4());
        assert!(!is_set_up(&voron, Some(connector), &through(other)));
        // A serial number is the printer's own, whichever way it is reached.
        let x1 = found(Bambu, "192.168.1.50", Some("01P00A123456789"));
        let saved = connections::Stored {
            connector_id: Some(connector),
            ..have("bambu", "10.0.0.7", Some("01P00A123456789"))
        };
        assert!(is_set_up(&x1, None, &saved));
        // One that lost its connector is at no address Rollcall can name: it
        // names no connector, and the address was that connector's network's.
        let lost = connections::Stored {
            connector_removed: true,
            ..through(None)
        };
        assert!(!is_set_up(&voron, None, &lost));
        assert!(!is_set_up(&voron, Some(connector), &lost));
    }

    #[test]
    fn a_connectors_entry_is_a_printer_for_each_port() {
        let entry = |kind: &str, host: &str, ports: &[u16]| ListEntry {
            kind: kind.into(),
            host: host.into(),
            name: Some(" Vor\u{7}on ".into()),
            serial: Some("\n".into()),
            model: None,
            ports: ports.to_vec(),
        };
        let hosts = |entry: ListEntry| -> Vec<String> {
            listed(&entry).into_iter().map(|f| f.host).collect()
        };
        // A Bambu Lab printer's ports are fixed: one printer, no port.
        assert_eq!(
            hosts(entry("bambu", "192.168.1.50", &[8883, 990])),
            ["192.168.1.50"]
        );
        assert_eq!(
            hosts(entry("moonraker", "voron.lan", &[7125])),
            ["voron.lan"]
        );
        assert_eq!(
            hosts(entry("octoprint", "192.168.1.80", &[80, 5000])),
            ["192.168.1.80", "192.168.1.80:5000"]
        );
        assert_eq!(
            hosts(entry("prusalink", "fe80::1", &[8080])),
            ["[fe80::1]:8080"]
        );
        assert_eq!(hosts(entry("prusalink", "fe80::1", &[80])), ["fe80::1"]);
        assert!(listed(&entry("telnet", "192.168.1.9", &[23])).is_empty());
        // Texts are cleaned, and one that is empty then is none.
        let one = &listed(&entry("moonraker", "voron.lan", &[7125]))[0];
        assert_eq!(one.name.as_deref(), Some("Voron"));
        assert_eq!(one.serial, None);
        // Nothing that turns the text beside it around, or hides in it.
        assert_eq!(
            clean("Vo\u{202e}ron\u{200b} \u{2066}XL\u{2069}\u{feff}").as_deref(),
            Some("Voron XL")
        );
        // What joins letters and emoji stays.
        assert_eq!(clean("a\u{200d}b").as_deref(), Some("a\u{200d}b"));
    }

    #[test]
    fn the_usual_port_is_left_off_an_address() {
        use ConnectionKind::{Bambu, Moonraker, PrusaLink};
        assert_eq!(
            same_address(Some(Moonraker), "Voron.local:7125"),
            "voron.local"
        );
        assert_eq!(
            same_address(Some(PrusaLink), "192.168.1.9:80"),
            "192.168.1.9"
        );
        assert_eq!(
            same_address(Some(PrusaLink), "192.168.1.9:8080"),
            "192.168.1.9:8080"
        );
        assert_eq!(same_address(Some(Bambu), "192.168.1.9"), "192.168.1.9");
        assert_eq!(same_address(None, "192.168.1.9:80"), "192.168.1.9:80");
        // An IPv6 address that ends like a port keeps its end.
        assert_eq!(same_address(Some(PrusaLink), "fe80::80"), "fe80::80");
        assert_eq!(same_address(Some(PrusaLink), "[fe80::1]:80"), "[fe80::1]");
    }
}
