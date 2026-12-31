use crate::openapi::area;
use crate::{
    AppState,
    auth::{CurrentUser, Rights},
    error::{AppError, AppResult},
    models::{
        ConnectionConnector, ConnectionKind, PrinterConnection, PrinterSlot, SaveConnection,
        SetSlot, TrustCertificate, trim_opt,
    },
    repo::{connections, connectors},
};
use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use std::collections::HashMap;
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;

pub fn routes() -> OpenApiRouter<AppState> {
    area(
        "Printer connections",
        OpenApiRouter::default()
            .routes(routes!(list))
            .routes(routes!(save, remove))
            .routes(routes!(trust_certificate))
            .routes(routes!(set_slot)),
    )
}

async fn view(s: &AppState, c: connections::Stored) -> AppResult<PrinterConnection> {
    let slots = connections::slots(&s.pool, c.printer_id).await?;
    // The owner sees the name of the connector its own printer goes through,
    // also while it isn't shown the list of them. A connector removed this
    // very moment has none: its connection is without a connector by now.
    let connector = match c.connector_id {
        Some(id) => match connectors::get(&s.pool, id).await {
            Ok(connector) => Some(connector.name),
            Err(AppError::NotFound(_)) => None,
            Err(e) => return Err(e),
        },
        None => None,
    };
    Ok(view_with(s, c, slots, connector).await)
}

async fn view_with(
    s: &AppState,
    c: connections::Stored,
    slots: Vec<crate::models::PrinterSlot>,
    connector: Option<String>,
) -> PrinterConnection {
    // Only a Bambu Lab connection is pinned.
    let pinned = c.kind() == Some(ConnectionKind::Bambu);
    PrinterConnection {
        printer_id: c.printer_id,
        kind: c.kind().unwrap_or(ConnectionKind::Bambu),
        has_secret: c.has_secret(),
        live: s.printers.live(c.printer_id).await,
        slots,
        certificate: c.cert_pin.filter(|_| pinned),
        new_certificate: c.cert_seen.filter(|_| pinned),
        connector: c
            .connector_id
            .zip(connector)
            .map(|(id, name)| ConnectionConnector { id, name }),
        connector_removed: c.connector_removed,
        enabled_before_removal: c.enabled_before_removal,
        host: c.host,
        serial: c.serial,
        username: c.username,
        enabled: c.enabled,
    }
}

/// `GET /api/printer-connections`: your printers' connections, with what
/// each printer is doing now.
#[utoipa::path(
    get,
    path = "/printer-connections",
    summary = "Your printers' connections, with what each printer is doing now",
    responses((status = 200, body = [PrinterConnection])),
)]
async fn list(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
) -> AppResult<Json<Vec<PrinterConnection>>> {
    let mut slots = connections::all_slots(&s.pool, me.id).await?;
    let rows = connections::list(&s.pool, me.id).await?;
    // The connectors' names, read once, and only when a connection has one.
    let names: HashMap<Uuid, String> = if rows.iter().any(|c| c.connector_id.is_some()) {
        let all = connectors::list(&s.pool).await?;
        all.into_iter().map(|h| (h.id, h.name)).collect()
    } else {
        HashMap::new()
    };
    let mut out = Vec::new();
    for c in rows {
        let loaded = slots.remove(&c.printer_id).unwrap_or_default();
        let connector = c.connector_id.and_then(|id| names.get(&id).cloned());
        out.push(view_with(&s, c, loaded, connector).await);
    }
    Ok(Json(out))
}

#[utoipa::path(
    put,
    path = "/printers/{id}/connection",
    summary = "Set up or change a printer's connection",
    description = "Every save says how the printer is reached, in `connector_id`, which must be \
                   there. A Rollcall Connector's id: through that one. It connects to the \
                   printer on its own network, so the address is one of that network and isn't \
                   held to where your account may connect from Rollcall. Who may: admins; \
                   members too on a hosted Rollcall, and elsewhere while an admin has local \
                   network addresses on for everyone; a view-only account never. `null`: \
                   Rollcall connects to the printer itself, also when the connection went \
                   through a Rollcall Connector before; a hosted Rollcall saves no such \
                   connection. A save that leaves `connector_id` out is refused. Changing only \
                   the Rollcall Connector keeps the saved secret and the certificate a Bambu \
                   Lab printer is trusted by; another kind or address forgets both, and another \
                   serial number the certificate. A save that moves the connection between a \
                   Rollcall Connector and Rollcall itself, either way, forgets the saved \
                   secret, also at the same address: send `secret` with it, or get the `400` of \
                   a new connection without one. A connection whose Rollcall Connector was \
                   removed counts as going through one. A connection whose Rollcall Connector \
                   was removed (`connector_removed`) is off and names no Rollcall Connector. \
                   For it `connector_id: null` alone is what it was left with, not a choice: to \
                   turn it on, name a Rollcall Connector, or send `connector_id: null` with \
                   `direct: true` for Rollcall to connect to the printer itself. Either clears \
                   `connector_removed`. A save that leaves it off needs neither. An account \
                   that may no longer use a Rollcall Connector can still turn its connection \
                   through one off: a save that names the Rollcall Connector the connection \
                   has, with `enabled: false` and nothing else changed, is not held to who may \
                   use a Rollcall Connector.",
    responses(
        (status = 200, body = PrinterConnection),
        (status = 400, description = "Something in the connection isn't right; `connector_id` is left out; a Rollcall Connector is named together with `direct: true`; the Rollcall Connector named isn't there (any more) or isn't paired yet; the connection's Rollcall Connector was removed and the save turns it on without naming a Rollcall Connector or saying `direct: true`; or this Rollcall is hosted and `connector_id` is `null`: there printers connect through a Rollcall Connector.", body = crate::openapi::ApiError),
        (status = 403, description = "The address is one your account may not connect to from Rollcall. A member while only admins may use a Rollcall Connector gets 403 for a save with a Rollcall Connector, unless it only turns the connection off; a view-only account can't save at all.", body = crate::openapi::ApiError),
    ),
)]
async fn save(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    rights: Rights,
    Path(id): Path<Uuid>,
    Json(body): Json<SaveConnection>,
) -> AppResult<Json<PrinterConnection>> {
    // Said or refused: a save from before there were connectors doesn't
    // get to mean "directly".
    let connector = connections::way(&body)?;
    if let Some(connector) = connector {
        // The address is on the connector's network, not Rollcall's: it isn't
        // checked against where this account may connect from here, and
        // nothing here ever connects to it. What is checked is whether
        // the account may use a connector at all. The connector itself is
        // looked at as the connection is written. An account that lost
        // that right may still turn off the connection it has.
        if !only_turns_off(&s, &me, id, connector, &body).await? {
            super::connectors::check_may_use(&s, &me, rights).await?;
        }
    } else {
        // A hosted Rollcall connects to no printer itself, so without a
        // connector it takes no connection, whatever the address. Those it
        // has stay as they are.
        if crate::net::hosted() {
            return Err(AppError::BadRequest(crate::net::HOSTED_PRINTERS.into()));
        }
        // Also for an address that was a connector's to reach until now.
        super::check_target(&s, &me, Some(&body.host)).await?;
    }
    connections::save(&s.pool, me.id, id, body).await?;
    s.printers.reload(id).await;
    let c = connections::get(&s.pool, id)
        .await?
        .ok_or(AppError::NotFound("printer connection"))?;
    Ok(Json(view(&s, c).await?))
}

/// Whether saving `body` does nothing but turn off the connection `me`'s printer
/// already has through `connector`: the same Rollcall Connector, kind, address,
/// serial number and user name, no new secret, and off. Such a save reaches for
/// nothing, so it isn't held to who may use a Rollcall Connector: an account
/// that lost the right would otherwise be left with a printer it can remove but
/// not switch off.
async fn only_turns_off(
    s: &AppState,
    me: &crate::models::User,
    printer: Uuid,
    connector: Uuid,
    body: &SaveConnection,
) -> AppResult<bool> {
    if body.enabled || trim_opt(body.secret.clone()).is_some() {
        return Ok(false);
    }
    let Some(have) = connections::get(&s.pool, printer).await? else {
        return Ok(false);
    };
    Ok(have.owner_id == me.id
        && have.connector_id == Some(connector)
        && have.kind() == Some(body.kind)
        && have.host.trim() == body.host.trim()
        && have.serial == trim_opt(body.serial.clone())
        && have.username == trim_opt(body.username.clone()))
}

/// `POST /api/printers/{id}/connection/trust-certificate` with
/// `{"certificate": …}`: the certificate the printer was refused for
/// becomes the one Rollcall trusts.
#[utoipa::path(
    post,
    path = "/printers/{id}/connection/trust-certificate",
    summary = "Trust a Bambu Lab printer's new certificate",
    description = "Rollcall keeps the certificate a Bambu Lab printer showed when it first \
                   connected, and refuses the printer when it shows another: the connection's \
                   `new_certificate`. Send that value here to trust it, after a reset of the \
                   printer or a swap of its mainboard. A printer put in its place gets its own \
                   serial number and access code in the connection instead, which forgets the \
                   old certificate. The printer's owner may, and an admin for any printer.",
    responses(
        (status = 200, body = PrinterConnection),
        (status = 400, description = "On a hosted Rollcall, for a connection that names no Rollcall Connector: Rollcall connects to no printer itself there.", body = crate::openapi::ApiError),
        (status = 403, description = "A view-only account, or an API token that only reads.", body = crate::openapi::ApiError),
        (status = 404, description = "No such printer, one that isn't yours while you aren't an admin, or one with no connection.", body = crate::openapi::ApiError),
        (status = 409, description = "The certificate named isn't the one the printer was last refused for: it showed another since, or the trusted one again.", body = crate::openapi::ApiError),
    ),
)]
async fn trust_certificate(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    rights: Rights,
    Path(id): Path<Uuid>,
    Json(body): Json<TrustCertificate>,
) -> AppResult<Json<PrinterConnection>> {
    // An admin's token without full access is a member's here too.
    if rights.is_admin() {
        connections::a_printer(&s.pool, id).await?;
    } else {
        connections::own_printer(&s.pool, me.id, id).await?;
    }
    let gone = AppError::NotFound("printer connection");
    let Some(before) = connections::get(&s.pool, id).await? else {
        return Err(gone);
    };
    // A hosted Rollcall sees a printer's certificate only through a
    // connector, so it changes none it has kept for a connection without one.
    if crate::net::hosted() && before.connector_id.is_none() {
        return Err(AppError::BadRequest(crate::net::HOSTED_PRINTERS.into()));
    }
    let seen = body.certificate.trim().to_ascii_lowercase();
    if !connections::trust_seen(&s.pool, id, &seen).await? {
        return Err(AppError::Conflict(
            "The printer's certificate changed again. Look at the new one before trusting it."
                .into(),
        ));
    }
    // Who decided it, for which printer, and from which key to which. The
    // keys are no secret; their start is what the form shows.
    let start = |key: &str| key.chars().take(16).collect::<String>();
    tracing::info!(
        user_id = %me.id,
        username = %me.username,
        printer_id = %id,
        old_key = %before.cert_pin.as_deref().map(start).unwrap_or_default(),
        new_key = %start(&seen),
        "printer certificate trusted"
    );
    s.printers.reload(id).await;
    let c = connections::get(&s.pool, id).await?.ok_or(gone)?;
    Ok(Json(view(&s, c).await?))
}

#[utoipa::path(
    delete,
    path = "/printers/{id}/connection",
    summary = "Remove a printer's connection",
    responses((status = 204)),
)]
async fn remove(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<StatusCode> {
    connections::delete(&s.pool, me.id, id).await?;
    s.printers.stop(id).await;
    Ok(StatusCode::NO_CONTENT)
}

/// `PUT /api/printers/{id}/slots/{slot}` with `{"spool_id": …}`: the spool
/// in that slot, or `null` for none.
#[utoipa::path(
    put,
    path = "/printers/{id}/slots/{slot}",
    summary = "Say which spool is in a printer slot",
    responses((status = 200, body = [PrinterSlot])),
)]
async fn set_slot(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path((id, slot)): Path<(Uuid, i16)>,
    Json(body): Json<SetSlot>,
) -> AppResult<Json<Vec<PrinterSlot>>> {
    Ok(Json(
        connections::set_slot(&s.pool, me.id, id, slot, body.spool_id).await?,
    ))
}
