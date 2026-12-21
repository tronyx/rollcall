use crate::openapi::area;
use crate::{
    AppState,
    auth::{Admin, CurrentUser},
    error::AppResult,
    models::{
        Brand, KnownSpool, Location, LocationOrder, LocationShare, Material, MaterialDefaults,
        NewLocation, NewLocations, NewMaterial, NewReusableSpool, ReusableSpool, ShareLocation,
    },
    repo::lookups,
};
use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
};
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::default()
        .merge(area(
            "Brands and materials",
            OpenApiRouter::default()
                .routes(routes!(brands))
                .routes(routes!(materials, create_material))
                .routes(routes!(update_material, delete_material)),
        ))
        .merge(area(
            "Reusable spools",
            OpenApiRouter::default()
                .routes(routes!(reusable_spools, create_reusable_spool))
                .routes(routes!(spool_weights))
                .routes(routes!(update_reusable_spool, delete_reusable_spool)),
        ))
        .merge(area(
            "Locations",
            OpenApiRouter::default()
                .routes(routes!(locations, create_location))
                .routes(routes!(create_locations))
                .routes(routes!(shelf))
                .routes(routes!(order_locations))
                .routes(routes!(update_location, delete_location))
                .routes(routes!(shares, share))
                .routes(routes!(unshare))
                .routes(routes!(share_all))
                .routes(routes!(unshare_all)),
        ))
}

#[derive(serde::Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
struct BrandsQuery {
    /// Only the brands of spools you can see (yours, and those in locations
    /// shared with you), as the dashboard's brand filter lists them.
    #[serde(default)]
    used: bool,
}

/// `GET /api/brands`: every brand, or with `used=true` only yours in use.
#[utoipa::path(
    get,
    path = "/brands",
    summary = "Every brand, or the ones of your spools",
    params(BrandsQuery),
    responses((status = 200, body = [Brand])),
)]
async fn brands(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Query(query): Query<BrandsQuery>,
) -> AppResult<Json<Vec<Brand>>> {
    Ok(Json(if query.used {
        lookups::brands_in_use(&s.pool, me.id).await?
    } else {
        lookups::list_brands(&s.pool).await?
    }))
}

#[utoipa::path(
    get,
    path = "/materials",
    summary = "Every material, with its defaults",
    responses((status = 200, body = [Material])),
)]
async fn materials(State(s): State<AppState>) -> AppResult<Json<Vec<Material>>> {
    Ok(Json(lookups::list_materials(&s.pool).await?))
}

/// `POST /api/materials` (admins): a material by its code. Anyone also
/// adds one by saving a filament of a material the list doesn't have.
#[utoipa::path(
    post,
    path = "/materials",
    summary = "Add a material",
    responses((status = 201, body = Material)),
    security(("session" = ["admin"]), ("token" = ["admin"])),
)]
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
#[utoipa::path(
    delete,
    path = "/materials/{id}",
    summary = "Delete a material no filament uses",
    responses((status = 204)),
    security(("session" = ["admin"]), ("token" = ["admin"])),
)]
async fn delete_material(
    State(s): State<AppState>,
    _: Admin,
    Path(id): Path<Uuid>,
) -> AppResult<StatusCode> {
    lookups::delete_material(&s.pool, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    put,
    path = "/materials/{id}",
    summary = "Change a material's defaults",
    responses((status = 200, body = Material)),
    security(("session" = ["admin"]), ("token" = ["admin"])),
)]
async fn update_material(
    State(s): State<AppState>,
    _: Admin,
    Path(id): Path<Uuid>,
    Json(body): Json<MaterialDefaults>,
) -> AppResult<Json<Material>> {
    Ok(Json(lookups::update_material(&s.pool, id, &body).await?))
}

#[utoipa::path(
    get,
    path = "/reusable-spools",
    summary = "Reusable spools, for refills",
    responses((status = 200, body = [ReusableSpool])),
)]
async fn reusable_spools(
    State(s): State<AppState>,
    _: CurrentUser,
) -> AppResult<Json<Vec<ReusableSpool>>> {
    Ok(Json(lookups::list_reusable_spools(&s.pool).await?))
}

/// Empty weights of regular spools by brand, to suggest a spool weight.
#[utoipa::path(
    get,
    path = "/spool-weights",
    summary = "Empty weights of regular spools by brand",
    responses((status = 200, body = [KnownSpool])),
)]
async fn spool_weights(_: CurrentUser) -> Json<&'static [KnownSpool]> {
    Json(lookups::known_spools())
}

#[utoipa::path(
    post,
    path = "/reusable-spools",
    summary = "Add a reusable spool",
    responses((status = 201, body = ReusableSpool)),
    security(("session" = ["admin"]), ("token" = ["admin"])),
)]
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

#[utoipa::path(
    put,
    path = "/reusable-spools/{id}",
    summary = "Change a reusable spool",
    responses((status = 200, body = ReusableSpool)),
    security(("session" = ["admin"]), ("token" = ["admin"])),
)]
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

#[utoipa::path(
    delete,
    path = "/reusable-spools/{id}",
    summary = "Delete a reusable spool",
    responses((status = 204)),
    security(("session" = ["admin"]), ("token" = ["admin"])),
)]
async fn delete_reusable_spool(
    State(s): State<AppState>,
    _: Admin,
    Path(id): Path<Uuid>,
) -> AppResult<StatusCode> {
    lookups::delete_reusable_spool(&s.pool, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    get,
    path = "/locations",
    summary = "Your locations, and the ones shared with you",
    responses((status = 200, body = [Location])),
)]
async fn locations(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
) -> AppResult<Json<Vec<Location>>> {
    Ok(Json(lookups::list_locations(&s.pool, me.id).await?))
}

#[utoipa::path(
    post,
    path = "/locations",
    summary = "Add a location",
    responses((status = 201, body = Location)),
)]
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

#[utoipa::path(
    post,
    path = "/locations/batch",
    summary = "Add several locations at once",
    responses((status = 201, body = [Location])),
)]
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

/// Your shelf: where the app puts a new spool, and where a spool taken
/// out of a printer goes back to. Your oldest top-level location of the
/// shelf kind, else the one named "Shelf"; made when you have neither.
#[utoipa::path(
    post,
    path = "/locations/shelf",
    summary = "Your shelf location, made if you have none",
    responses((status = 200, body = Location)),
)]
async fn shelf(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
) -> AppResult<Json<Location>> {
    let mut tx = s.pool.begin().await?;
    let id = lookups::shelf_in(&mut tx, me.id).await?;
    tx.commit().await?;
    Ok(Json(lookups::get_location(&s.pool, me.id, id).await?))
}

#[utoipa::path(
    put,
    path = "/locations/order",
    summary = "Put your locations in order",
    description = "Each location in `ids` gets its place in the list as its sort order, \
                   such as the ones inside one place after one was dragged. Answers the \
                   locations you can see, in their new order.",
    responses((status = 200, body = [Location])),
)]
async fn order_locations(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Json(body): Json<LocationOrder>,
) -> AppResult<Json<Vec<Location>>> {
    Ok(Json(
        lookups::order_locations(&s.pool, me.id, &body.ids).await?,
    ))
}

#[utoipa::path(
    put,
    path = "/locations/{id}",
    summary = "Change a location",
    responses((status = 200, body = Location)),
)]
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

#[utoipa::path(
    delete,
    path = "/locations/{id}",
    summary = "Delete a location",
    responses((status = 204)),
)]
async fn delete_location(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<StatusCode> {
    lookups::delete_location(&s.pool, me.id, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    get,
    path = "/locations/{id}/shares",
    summary = "Who a location is shared with",
    responses((status = 200, body = [LocationShare])),
)]
async fn shares(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Vec<LocationShare>>> {
    Ok(Json(lookups::list_shares(&s.pool, me.id, id).await?))
}

#[utoipa::path(
    put,
    path = "/locations/{id}/shares",
    summary = "Share a location with an account",
    responses((status = 200, body = [LocationShare])),
)]
async fn share(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
    Json(body): Json<ShareLocation>,
) -> AppResult<Json<Vec<LocationShare>>> {
    Ok(Json(lookups::share(&s.pool, me.id, id, body).await?))
}

#[utoipa::path(
    delete,
    path = "/locations/{id}/shares/{user_id}",
    summary = "Stop sharing a location with an account",
    responses((status = 204)),
)]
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
#[utoipa::path(
    put,
    path = "/locations/shares",
    summary = "Share every location you own with an account",
    responses((status = 200, body = crate::models::SharedAll)),
)]
async fn share_all(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Json(body): Json<crate::models::ShareAllLocations>,
) -> AppResult<Json<crate::models::SharedAll>> {
    Ok(Json(lookups::share_all(&s.pool, me.id, body).await?))
}

/// `DELETE /api/locations/shares/{user}`: stop sharing all of them with an
/// account, named by its id or its username.
#[utoipa::path(
    delete,
    path = "/locations/shares/{user}",
    summary = "Stop sharing all your locations with an account",
    responses((status = 204)),
)]
async fn unshare_all(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(user): Path<String>,
) -> AppResult<StatusCode> {
    lookups::unshare_all(&s.pool, me.id, &user).await?;
    Ok(StatusCode::NO_CONTENT)
}
