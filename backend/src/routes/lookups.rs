use crate::{
    AppState,
    auth::{Admin, CurrentUser},
    error::AppResult,
    models::{
        Brand, KnownSpool, Location, LocationShare, Material, MaterialDefaults, NewLocation,
        NewLocations, NewMaterial, NewReusableSpool, ReusableSpool, ShareLocation,
    },
    repo::lookups,
};
use axum::{
    Json, Router,
    extract::{Path, State},
    http::StatusCode,
    routing::{delete, get, post, put},
};
use uuid::Uuid;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/brands", get(brands))
        .route("/materials", get(materials).post(create_material))
        .route(
            "/materials/{id}",
            put(update_material).delete(delete_material),
        )
        .route(
            "/reusable-spools",
            get(reusable_spools).post(create_reusable_spool),
        )
        .route("/spool-weights", get(spool_weights))
        .route(
            "/reusable-spools/{id}",
            put(update_reusable_spool).delete(delete_reusable_spool),
        )
        .route("/locations", get(locations).post(create_location))
        .route("/locations/batch", post(create_locations))
        .route(
            "/locations/{id}",
            put(update_location).delete(delete_location),
        )
        .route("/locations/{id}/shares", get(shares).put(share))
        .route("/locations/{id}/shares/{user_id}", delete(unshare))
        .route("/locations/shares", axum::routing::put(share_all))
        .route("/locations/shares/{user}", delete(unshare_all))
}

async fn brands(State(s): State<AppState>) -> AppResult<Json<Vec<Brand>>> {
    Ok(Json(lookups::list_brands(&s.pool).await?))
}

async fn materials(State(s): State<AppState>) -> AppResult<Json<Vec<Material>>> {
    Ok(Json(lookups::list_materials(&s.pool).await?))
}

/// `POST /api/materials` (admins): a material by its code. Anyone also
/// adds one by saving a filament of a material the list doesn't have.
async fn create_material(
    State(s): State<AppState>,
    _: Admin,
    Json(body): Json<NewMaterial>,
) -> AppResult<(StatusCode, Json<Material>)> {
    Ok((
        StatusCode::CREATED,
        Json(lookups::create_material(&s.pool, &body).await?),
    ))
}

/// `DELETE /api/materials/{id}` (admins): only one no filament is of.
async fn delete_material(
    State(s): State<AppState>,
    _: Admin,
    Path(id): Path<Uuid>,
) -> AppResult<StatusCode> {
    lookups::delete_material(&s.pool, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn update_material(
    State(s): State<AppState>,
    _: Admin,
    Path(id): Path<Uuid>,
    Json(body): Json<MaterialDefaults>,
) -> AppResult<Json<Material>> {
    Ok(Json(lookups::update_material(&s.pool, id, &body).await?))
}

async fn reusable_spools(
    State(s): State<AppState>,
    CurrentUser(_): CurrentUser,
) -> AppResult<Json<Vec<ReusableSpool>>> {
    Ok(Json(lookups::list_reusable_spools(&s.pool).await?))
}

/// Empty weights of regular spools by brand, to suggest a spool weight.
async fn spool_weights(CurrentUser(_): CurrentUser) -> Json<&'static [KnownSpool]> {
    Json(lookups::known_spools())
}

async fn create_reusable_spool(
    State(s): State<AppState>,
    _: Admin,
    Json(body): Json<NewReusableSpool>,
) -> AppResult<(StatusCode, Json<ReusableSpool>)> {
    Ok((
        StatusCode::CREATED,
        Json(lookups::create_reusable_spool(&s.pool, &body).await?),
    ))
}

async fn update_reusable_spool(
    State(s): State<AppState>,
    _: Admin,
    Path(id): Path<Uuid>,
    Json(body): Json<NewReusableSpool>,
) -> AppResult<Json<ReusableSpool>> {
    Ok(Json(
        lookups::update_reusable_spool(&s.pool, id, &body).await?,
    ))
}

async fn delete_reusable_spool(
    State(s): State<AppState>,
    _: Admin,
    Path(id): Path<Uuid>,
) -> AppResult<StatusCode> {
    lookups::delete_reusable_spool(&s.pool, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn locations(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
) -> AppResult<Json<Vec<Location>>> {
    Ok(Json(lookups::list_locations(&s.pool, me.id).await?))
}

async fn create_location(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Json(body): Json<NewLocation>,
) -> AppResult<(StatusCode, Json<Location>)> {
    Ok((
        StatusCode::CREATED,
        Json(lookups::create_location(&s.pool, me.id, body).await?),
    ))
}

async fn create_locations(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Json(body): Json<NewLocations>,
) -> AppResult<(StatusCode, Json<Vec<Location>>)> {
    Ok((
        StatusCode::CREATED,
        Json(lookups::create_locations(&s.pool, me.id, body).await?),
    ))
}

async fn update_location(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
    Json(body): Json<NewLocation>,
) -> AppResult<Json<Location>> {
    Ok(Json(
        lookups::update_location(&s.pool, me.id, id, body).await?,
    ))
}

async fn delete_location(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<StatusCode> {
    lookups::delete_location(&s.pool, me.id, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn shares(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Vec<LocationShare>>> {
    Ok(Json(lookups::list_shares(&s.pool, me.id, id).await?))
}

async fn share(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
    Json(body): Json<ShareLocation>,
) -> AppResult<Json<Vec<LocationShare>>> {
    Ok(Json(lookups::share(&s.pool, me.id, id, body).await?))
}

async fn unshare(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path((id, user_id)): Path<(Uuid, Uuid)>,
) -> AppResult<StatusCode> {
    lookups::unshare(&s.pool, me.id, id, user_id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `PUT /api/locations/shares`: share every location you own with an
/// account in one go.
async fn share_all(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Json(body): Json<crate::models::ShareAllLocations>,
) -> AppResult<Json<crate::models::SharedAll>> {
    Ok(Json(lookups::share_all(&s.pool, me.id, body).await?))
}

/// `DELETE /api/locations/shares/{user}`: stop sharing all of them with an
/// account, named by its id or its username.
async fn unshare_all(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(user): Path<String>,
) -> AppResult<StatusCode> {
    lookups::unshare_all(&s.pool, me.id, &user).await?;
    Ok(StatusCode::NO_CONTENT)
}
