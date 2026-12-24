use crate::openapi::area;
use crate::{
    AppState,
    auth::CurrentUser,
    error::AppResult,
    models::{Equipment, EquipmentFilter, PhotoOwner, SaveEquipment},
    repo::{
        equipment, photos,
        wear::{self, SaveWear, Wear},
    },
};
use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
};
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;

pub fn routes() -> OpenApiRouter<AppState> {
    area(
        "Equipment",
        OpenApiRouter::default()
            .routes(routes!(list, create))
            .routes(routes!(show, update, remove))
            .routes(routes!(use_one))
            .routes(routes!(wear_list))
            .routes(routes!(wear_save))
            .routes(routes!(wear_reset)),
    )
}

#[utoipa::path(
    get,
    path = "/equipment",
    summary = "Your equipment and accessories",
    params(EquipmentFilter),
    responses((status = 200, body = [Equipment])),
)]
async fn list(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Query(filter): Query<EquipmentFilter>,
) -> AppResult<Json<Vec<Equipment>>> {
    Ok(Json(equipment::list(&s.pool, me.id, &filter).await?))
}

#[utoipa::path(
    get,
    path = "/equipment/{id}",
    summary = "One piece of equipment",
    responses((status = 200, body = Equipment)),
)]
async fn show(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Equipment>> {
    Ok(Json(equipment::get(&s.pool, me.id, id).await?))
}

#[utoipa::path(
    post,
    path = "/equipment",
    summary = "Add a piece of equipment",
    responses((status = 201, body = Equipment)),
)]
async fn create(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Json(body): Json<SaveEquipment>,
) -> AppResult<(StatusCode, Json<Equipment>)> {
    Ok((
        StatusCode::CREATED,
        Json(equipment::save(&s.pool, me.id, None, body).await?),
    ))
}

#[utoipa::path(
    put,
    path = "/equipment/{id}",
    summary = "Change a piece of equipment",
    responses((status = 200, body = Equipment)),
)]
async fn update(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
    Json(body): Json<SaveEquipment>,
) -> AppResult<Json<Equipment>> {
    Ok(Json(equipment::save(&s.pool, me.id, Some(id), body).await?))
}

#[utoipa::path(
    delete,
    path = "/equipment/{id}",
    summary = "Delete a piece of equipment",
    responses((status = 204)),
)]
async fn remove(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<StatusCode> {
    let owner = PhotoOwner {
        equipment_id: Some(id),
        ..Default::default()
    };
    let files = photos::file_names(&s.pool, &owner).await?;
    equipment::delete(&s.pool, me.id, id).await?;
    photos::remove_files(&s.uploads, &files).await;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /api/equipment/{id}/use`: one was used, so there's one fewer.
#[utoipa::path(
    post,
    path = "/equipment/{id}/use",
    summary = "Take one off an item's quantity",
    description = "For a swap: the quantity goes down by one, never below 0. Nothing else changes. `running_low` in the answer says whether it's now under its Keep at least.",
    responses((status = 200, body = Equipment)),
)]
async fn use_one(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Equipment>> {
    Ok(Json(equipment::use_one(&s.pool, me.id, id).await?))
}

/// `GET /api/equipment/wear`: the print hours and grams each item has been
/// through on a printer, and whether it's past its limit.
#[utoipa::path(
    get,
    path = "/equipment/wear",
    summary = "How much use each installed item has had, and whether it is past its limit",
    responses((status = 200, body = [Wear])),
)]
async fn wear_list(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
) -> AppResult<Json<Vec<Wear>>> {
    Ok(Json(wear::list(&s.pool, me.id).await?))
}

/// `PUT /api/equipment/{id}/wear`: its "replace after" limits, and since
/// when it has been on its printer.
#[utoipa::path(
    put,
    path = "/equipment/{id}/wear",
    summary = "Set an item's \"replace after\" limits and when it was installed",
    responses((status = 200, body = Wear)),
)]
async fn wear_save(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
    Json(body): Json<SaveWear>,
) -> AppResult<Json<Wear>> {
    Ok(Json(wear::save(&s.pool, me.id, id, body).await?))
}

/// `POST /api/equipment/{id}/wear/reset`: it was replaced, so its counters
/// start again.
#[utoipa::path(
    post,
    path = "/equipment/{id}/wear/reset",
    summary = "Start the wear counters again after replacing an item",
    responses((status = 200, body = Wear)),
)]
async fn wear_reset(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Wear>> {
    Ok(Json(wear::reset(&s.pool, me.id, id).await?))
}
