use crate::{
    AppState,
    auth::CurrentUser,
    error::AppResult,
    models::{PrinterConnection, PrinterSlot, SaveConnection, SetSlot},
    repo::connections,
};
use axum::{
    Json, Router,
    extract::{Path, State},
    http::StatusCode,
    routing::{get, put},
};
use uuid::Uuid;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/printer-connections", get(list))
        .route("/printers/{id}/connection", put(save).delete(remove))
        .route("/printers/{id}/slots/{slot}", put(set_slot))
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
