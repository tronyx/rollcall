//! Settings › AI: which model reads product pages.

use crate::{
    AppState,
    auth::Admin,
    error::{AppError, AppResult},
    repo::ai::{self, AiSettings, SaveAiSettings},
    scraper::draft::Draft,
};
use axum::{
    Json, Router,
    extract::State,
    routing::{get, post},
};
use serde::Serialize;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/admin/ai", get(show).put(save))
        .route("/admin/ai/test", post(test))
}

async fn show(State(s): State<AppState>, _: Admin) -> AppResult<Json<AiSettings>> {
    Ok(Json(ai::get(&s.pool, &s.scraper).await?))
}

async fn save(
    State(s): State<AppState>,
    _: Admin,
    Json(body): Json<SaveAiSettings>,
) -> AppResult<Json<AiSettings>> {
    Ok(Json(ai::save(&s.pool, &s.scraper, body).await?))
}

#[derive(Serialize)]
struct Tested {
    /// What the model read from a short sample.
    draft: Draft,
}

/// A label's worth of text the model should read without trouble.
const SAMPLE: &str = "eSUN PLA+ 3D Printer Filament, 1.75mm, 1kg spool, Cold White. \
Nozzle temperature 205-225°C, bed temperature 60-80°C.";

/// `POST /api/admin/ai/test`: asks the chosen model to read a short sample,
/// so a wrong address, model name or key shows up here rather than on a phone.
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
        Err(e) => Err(AppError::Unavailable(format!(
            "The model didn't answer: {e:#}"
        ))),
    }
}
