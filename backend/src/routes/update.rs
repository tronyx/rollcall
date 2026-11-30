use crate::{
    AppState,
    auth::Admin,
    update::{self, UpdateStatus},
};
use axum::{Json, Router, routing::get};

pub fn routes() -> Router<AppState> {
    Router::new().route("/update", get(status))
}

/// `GET /api/update`: whether a newer Rollcall is out. Admins only.
async fn status(Admin(_): Admin) -> Json<UpdateStatus> {
    Json(update::status())
}
