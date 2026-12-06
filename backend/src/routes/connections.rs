use crate::openapi::area;
use crate::{
    AppState,
    auth::CurrentUser,
    error::AppResult,
    models::{PrinterConnection, PrinterSlot, SaveConnection, SetSlot},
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
    PrinterConnection {
        printer_id: c.printer_id,
        kind: c.kind().unwrap_or(crate::models::ConnectionKind::Bambu),
        has_secret: c.has_secret(),
        live: s.printers.live(c.printer_id).await,
        slots,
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
    request_body = SaveConnection,
    responses((status = 200, body = PrinterConnection)),
)]
async fn save(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
    Json(body): Json<SaveConnection>,
) -> AppResult<Json<PrinterConnection>> {
    super::check_target(&s, &me, Some(&body.host)).await?;
    connections::save(&s.pool, me.id, id, body).await?;
    s.printers.reload(id).await;
    let c = connections::get(&s.pool, id)
        .await?
        .ok_or(crate::error::AppError::NotFound("printer connection"))?;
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
    request_body = SetSlot,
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
