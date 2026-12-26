//! Finding printers on the local network, to fill in a printer's
//! connection with. Nothing here saves anything.

use crate::openapi::area;
use crate::{
    AppState,
    auth::{CurrentUser, Rights},
    discover::{Found, Report, default_port, scan::RangeError, scan::parse_range},
    error::{AppError, AppResult},
    models::{ConnectionKind, DiscoveryResult, FoundPrinter, ScanRange, User},
    repo::{accounts, connections},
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
/// reads doesn't.
async fn check_may_look(s: &AppState, me: &User, rights: Rights) -> AppResult<()> {
    if !rights.can_write() {
        return Err(rights.refusal());
    }
    if me.is_admin || accounts::local_network_for_all(&s.pool).await? {
        return Ok(());
    }
    Err(AppError::Forbidden(
        "Local network addresses are off for non-admins, so only an admin can look for \
         printers. An admin can turn them on in Settings › Accounts."
            .into(),
    ))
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

/// Whether `found` is the printer the connection `have` is to: at the
/// same address, or a Bambu Lab printer with the same serial number.
fn is_set_up(found: &Found, have: &connections::Stored) -> bool {
    if same_address(Some(found.kind), &found.host) == same_address(have.kind(), &have.host) {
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

/// `report` for `me`: each printer marked when `me` has it set up already.
async fn result(s: &AppState, me: &User, report: Report) -> AppResult<DiscoveryResult> {
    let mine = connections::list(&s.pool, me.id).await?;
    let printers = report
        .found
        .into_iter()
        .map(|found| FoundPrinter {
            set_up: mine.iter().any(|have| is_set_up(&found, have)),
            kind: found.kind,
            host: found.host,
            name: found.name,
            serial: found.serial,
            model: found.model,
        })
        .collect();
    Ok(DiscoveryResult {
        printers,
        notes: report.notes,
    })
}

/// `GET /api/printer-discovery`: the printers that announce themselves on
/// the network Rollcall is on. It listens for 6 seconds before it answers.
#[utoipa::path(
    get,
    path = "/printer-discovery",
    summary = "Find the printers that announce themselves on the local network",
    description = "Listens for 6 seconds for Bambu Lab printers' announcements and for Klipper \
                   (Moonraker), OctoPrint and PrusaLink over mDNS, then answers. One search \
                   runs at a time, a listen or a scan. For admins, \
                   and for others while an admin has local network addresses on for everyone. \
                   Rollcall in a container on its own network hears nothing: scan an address \
                   range instead.",
    responses(
        (status = 200, body = DiscoveryResult),
        (status = 403, description = "A view-only account, an API token that only reads, or not an admin while local network addresses are off for non-admins.", body = crate::openapi::ApiError),
        (status = 404, description = "On a hosted Rollcall, where looking for printers is off.", body = crate::openapi::ApiError),
        (status = 409, description = "Another search for printers is running, a listen or a scan.", body = crate::openapi::ApiError),
    ),
)]
async fn listen(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    rights: Rights,
) -> AppResult<Json<DiscoveryResult>> {
    check_not_hosted()?;
    check_may_look(&s, &me, rights).await?;
    let report = s.discovery.listen().await.ok_or_else(busy)?;
    Ok(Json(result(&s, &me, report).await?))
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
        (status = 404, description = "On a hosted Rollcall, where looking for printers is off.", body = crate::openapi::ApiError),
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
            helper_id: None,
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
                    &have(kind, host, None)
                ),
                "{kind} at {host}"
            );
        }
        assert!(is_set_up(
            &found(OctoPrint, "192.168.1.9:5000", None),
            &have("octoprint", "192.168.1.9:5000", None)
        ));
        assert!(!is_set_up(
            &found(Moonraker, "192.168.1.9", None),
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
                    &have(kind, host, None)
                ),
                "{kind} at {host}"
            );
        }

        // A Bambu Lab printer that moved is known by its serial number.
        let moved = found(Bambu, "192.168.1.50", Some("01P00A123456789"));
        assert!(is_set_up(
            &moved,
            &have("bambu", "192.168.1.77", Some(" 01p00a123456789 "))
        ));
        assert!(!is_set_up(
            &moved,
            &have("bambu", "192.168.1.77", Some("01S00C987654321"))
        ));
        // No serial number heard, or none saved, is no match.
        assert!(!is_set_up(
            &found(Bambu, "192.168.1.50", None),
            &have("bambu", "192.168.1.77", None)
        ));
        assert!(!is_set_up(
            &found(Bambu, "192.168.1.50", Some("")),
            &have("bambu", "192.168.1.77", Some(""))
        ));
        // Only between Bambu Lab printers.
        assert!(!is_set_up(
            &moved,
            &have("moonraker", "192.168.1.77", Some("01P00A123456789"))
        ));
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
