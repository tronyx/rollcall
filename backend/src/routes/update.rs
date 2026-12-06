use crate::{
    AppState,
    about::{self, About},
    auth::{Admin, CurrentUser, Rights},
    update::{self, UpdateStatus},
};
use axum::{Json, extract::State};
use utoipa_axum::{router::OpenApiRouter, routes};

pub fn routes() -> OpenApiRouter<AppState> {
    crate::openapi::area(
        "Updates",
        OpenApiRouter::default()
            .routes(routes!(status))
            .routes(routes!(check))
            .routes(routes!(about_rollcall)),
    )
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

/// `POST /api/update/check`: asks GitHub now (at most once a minute), for
/// **Check for updates**. Admins only.
#[utoipa::path(
    post,
    path = "/update/check",
    summary = "Look for a newer Rollcall now",
    responses((status = 200, body = UpdateStatus)),
    security(("session" = ["admin"]), ("token" = ["admin"])),
)]
async fn check(_: Admin) -> Json<UpdateStatus> {
    Json(update::check_now().await)
}

/// `GET /api/about`: this Rollcall's version and build, with what it runs
/// on for admins.
#[utoipa::path(
    get,
    path = "/about",
    summary = "This Rollcall's version, build and software",
    responses((status = 200, body = About)),
)]
async fn about_rollcall(State(s): State<AppState>, _: CurrentUser, rights: Rights) -> Json<About> {
    Json(about::about(&s.pool, rights.is_admin()).await)
}
