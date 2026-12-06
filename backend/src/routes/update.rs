use crate::{
    AppState,
    auth::Admin,
    update::{self, UpdateStatus},
};
use axum::Json;
use utoipa_axum::{router::OpenApiRouter, routes};

pub fn routes() -> OpenApiRouter<AppState> {
    crate::openapi::area("Updates", OpenApiRouter::default().routes(routes!(status)))
}

/// `GET /api/update`: whether a newer Rollcall is out. Admins only.
#[utoipa::path(
    get,
    path = "/update",
    summary = "Whether a newer Rollcall is out",
    responses((status = 200, body = UpdateStatus)),
    security(("session" = ["admin"]), ("token" = ["admin"])),
)]
async fn status(_: Admin) -> Json<UpdateStatus> {
    Json(update::status())
}
