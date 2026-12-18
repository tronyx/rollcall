use crate::openapi::area;
use crate::{
    AppState,
    auth::CurrentUser,
    error::AppResult,
    models::PhotoOwner,
    repo::{
        dryers::{self, Dryer, NewDryer},
        photos,
    },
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
        "Dryers",
        OpenApiRouter::default()
            .routes(routes!(list, create))
            .routes(routes!(update, delete)),
    )
}

#[utoipa::path(
    get,
    path = "/dryers",
    summary = "Your dryers, with what is drying in each",
    responses((status = 200, body = [Dryer])),
)]
async fn list(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
) -> AppResult<Json<Vec<Dryer>>> {
    Ok(Json(dryers::list(&s.pool, me.id).await?))
}

#[utoipa::path(
    post,
    path = "/dryers",
    summary = "Add a dryer",
    responses((status = 201, body = Dryer)),
)]
async fn create(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Json(body): Json<NewDryer>,
) -> AppResult<(StatusCode, Json<Dryer>)> {
    Ok((
        StatusCode::CREATED,
        Json(dryers::save(&s.pool, me.id, None, body).await?),
    ))
}

#[utoipa::path(
    put,
    path = "/dryers/{id}",
    summary = "Change a dryer",
    responses((status = 200, body = Dryer)),
)]
async fn update(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
    Json(body): Json<NewDryer>,
) -> AppResult<Json<Dryer>> {
    Ok(Json(dryers::save(&s.pool, me.id, Some(id), body).await?))
}

#[utoipa::path(
    delete,
    path = "/dryers/{id}",
    summary = "Delete a dryer",
    responses((status = 204)),
)]
async fn delete(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<StatusCode> {
    // Its picture goes with it: the row by the cascade, the file here.
    let owner = PhotoOwner {
        dryer_id: Some(id),
        ..Default::default()
    };
    let files = photos::file_names(&s.pool, &owner).await?;
    dryers::delete(&s.pool, me.id, id).await?;
    photos::remove_files(&s.uploads, &files).await;
    Ok(StatusCode::NO_CONTENT)
}
