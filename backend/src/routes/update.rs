use crate::{
    AppState,
    about::{self, About},
    auth::{Admin, CurrentUser, Rights},
    update::{self, UpdateStatus},
};
use crate::{
    error::{AppError, AppResult},
    phone::{self, Phone},
};
use axum::{Json, extract::State};
use utoipa_axum::{router::OpenApiRouter, routes};

pub fn routes() -> OpenApiRouter<AppState> {
    crate::openapi::area(
        "Updates",
        OpenApiRouter::default()
            .routes(routes!(status))
            .routes(routes!(check))
            .routes(routes!(about_rollcall))
            .routes(routes!(on_a_phone)),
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

/// `GET /api/phone`: where a phone at home opens this Rollcall, for an
/// install on Windows. Admins only.
#[utoipa::path(
    get,
    path = "/phone",
    summary = "Where a phone on your network opens Rollcall",
    description = "Only for Rollcall installed on Windows with its installer. Elsewhere it is 404: Rollcall can't tell which address leads to it from outside a container or a server.",
    responses(
        (status = 200, body = Phone),
        (status = 404, description = "This Rollcall isn't an install on Windows.", body = crate::openapi::ApiError),
    ),
    security(("session" = ["admin"]), ("token" = ["admin"])),
)]
async fn on_a_phone(_: Admin) -> AppResult<Json<Phone>> {
    phone::phone()
        .map(Json)
        .ok_or(AppError::NotFound("the page for phones"))
}
