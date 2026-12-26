use crate::openapi::area;
use crate::{
    AppState,
    auth::{CurrentUser, Rights},
    error::{AppError, AppResult},
    models::{
        ConnectionKind, PrinterConnection, PrinterSlot, SaveConnection, SetSlot, TrustCertificate,
    },
    repo::connections,
};
use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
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
    Ok(view_with(s, c, slots).await)
}

async fn view_with(
    s: &AppState,
    c: connections::Stored,
    slots: Vec<crate::models::PrinterSlot>,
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
    let mut out = Vec::new();
    for c in connections::list(&s.pool, me.id).await? {
        let loaded = slots.remove(&c.printer_id).unwrap_or_default();
        out.push(view_with(&s, c, loaded).await);
    }
    Ok(Json(out))
}

#[utoipa::path(
    put,
    path = "/printers/{id}/connection",
    summary = "Set up or change a printer's connection",
    responses(
        (status = 200, body = PrinterConnection),
        (status = 400, description = "Something in the connection isn't right, or this Rollcall is hosted: there printers connect through a Rollcall helper, and no connection is saved.", body = crate::openapi::ApiError),
    ),
)]
async fn save(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
    Json(body): Json<SaveConnection>,
) -> AppResult<Json<PrinterConnection>> {
    // A hosted Rollcall connects to no printer itself, so it takes no
    // connection, whatever the address. Those it has stay as they are.
    if crate::net::hosted() {
        return Err(AppError::BadRequest(crate::net::HOSTED_PRINTERS.into()));
    }
    super::check_target(&s, &me, Some(&body.host)).await?;
    // No request names a helper yet: the connection keeps the one it has.
    connections::save(&s.pool, me.id, id, body, connections::HelperChange::Keep).await?;
    s.printers.reload(id).await;
    let c = connections::get(&s.pool, id)
        .await?
        .ok_or(AppError::NotFound("printer connection"))?;
    Ok(Json(view(&s, c).await?))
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
        (status = 400, description = "On a hosted Rollcall, which connects to no printer itself.", body = crate::openapi::ApiError),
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
    // A hosted Rollcall can't see the printer's certificate, so it changes
    // none it has kept.
    if crate::net::hosted() {
        return Err(AppError::BadRequest(crate::net::HOSTED_PRINTERS.into()));
    }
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
