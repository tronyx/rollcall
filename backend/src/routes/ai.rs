//! Settings › AI: which model reads product pages, order emails and labels.

use crate::openapi::area;
use crate::{
    AppState,
    auth::Admin,
    error::{AppError, AppResult},
    repo::ai::{self, AiSettings, SaveAiSettings},
    scraper::draft::Draft,
};
use axum::{Json, extract::State};
use serde::Serialize;
use utoipa_axum::{router::OpenApiRouter, routes};

pub fn routes() -> OpenApiRouter<AppState> {
    area(
        "AI",
        OpenApiRouter::default()
            .routes(routes!(status))
            .routes(routes!(show, save))
            .routes(routes!(test)),
    )
}

#[derive(Serialize, utoipa::ToSchema)]
#[schema(as = AiStatus)]
struct Status {
    /// `none`, `claude` or `local`: the AI step in use.
    provider: &'static str,
    /// Photos of a label can be read. Always true: the text on them is read
    /// without an AI step, which, when there is one, fills in the rest.
    reads_labels: bool,
}

/// `GET /api/ai`: whether there is an AI step, for every account, so the
/// Add spool form knows whether to offer **Read a label**.
#[utoipa::path(
    get,
    path = "/ai",
    summary = "Whether an AI step is set up",
    responses((status = 200, body = Status)),
)]
async fn status(State(s): State<AppState>) -> Json<Status> {
    let provider = match s.scraper.ai().as_deref() {
        None => "none",
        Some(crate::scraper::Ai::Claude(_)) => "claude",
        Some(crate::scraper::Ai::Local(_)) => "local",
    };
    Json(Status {
        provider,
        reads_labels: true,
    })
}

#[utoipa::path(
    get,
    path = "/admin/ai",
    summary = "The AI step for reading product pages and order emails",
    responses((status = 200, body = AiSettings)),
    security(("session" = ["admin"]), ("token" = ["admin"])),
)]
async fn show(State(s): State<AppState>, _: Admin) -> AppResult<Json<AiSettings>> {
    Ok(Json(ai::get(&s.pool, &s.scraper).await?))
}

#[utoipa::path(
    put,
    path = "/admin/ai",
    summary = "Change the AI step",
    responses((status = 200, body = AiSettings)),
    security(("session" = ["admin"]), ("token" = ["admin"])),
)]
async fn save(
    State(s): State<AppState>,
    _: Admin,
    Json(body): Json<SaveAiSettings>,
) -> AppResult<Json<AiSettings>> {
    Ok(Json(ai::save(&s.pool, &s.scraper, body).await?))
}

#[derive(Serialize, utoipa::ToSchema)]
#[schema(as = AiTest)]
struct Tested {
    /// What the model read from a short sample.
    draft: Draft,
}

/// A label's worth of text the model should read without trouble.
const SAMPLE: &str = "eSUN PLA+ 3D Printer Filament, 1.75mm, 1kg spool, Cold White. \
Nozzle temperature 205-225°C, bed temperature 60-80°C.";

/// `POST /api/admin/ai/test`: asks the chosen model to read a short sample,
/// so a wrong address, model name or key shows up here rather than on a phone.
#[utoipa::path(
    post,
    path = "/admin/ai/test",
    summary = "Ask the chosen model to read a short sample",
    responses((status = 200, body = Tested)),
    security(("session" = ["admin"]), ("token" = ["admin"])),
)]
async fn test(State(s): State<AppState>, _: Admin) -> AppResult<Json<Tested>> {
    let Some(model) = s.scraper.ai() else {
        return Err(AppError::BadRequest("No AI step is chosen.".into()));
    };
    let materials = crate::repo::lookups::material_codes(&s.pool).await?;
    match model
        .extract("https://example.com/sample", SAMPLE, &materials)
        .await
    {
        Ok(draft) if draft.brand_name.is_some() || draft.material_code.is_some() => {
            Ok(Json(Tested { draft }))
        }
        Ok(_) => Err(AppError::Unavailable(
            "The model answered but read nothing from the sample. Try a larger model.".into(),
        )),
        // Not asked at all: a hosted Rollcall refused its address.
        Err(e) if crate::net::is_hosted_refusal(e.as_ref()) => {
            Err(AppError::BadRequest(crate::net::HOSTED_ONLY.into()))
        }
        Err(e) => Err(AppError::Unavailable(format!(
            "The model didn't answer: {e:#}"
        ))),
    }
}
