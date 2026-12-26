//! The AI step the admin picks in Settings: none, a model on your own
//! server, or Claude. It's kept in `app_settings`; with nothing picked,
//! `ANTHROPIC_API_KEY` decides, as before there was a setting.

use crate::{
    db::{Db, now, q},
    error::{AppError, AppResult},
    scraper::{AiChoice, ScraperService, local::LocalConfig},
};
use serde::{Deserialize, Serialize};

#[derive(sqlx::FromRow)]
struct Row {
    ai_provider: Option<String>,
    ai_url: Option<String>,
    ai_model: Option<String>,
    ai_api_key: Option<String>,
}

/// `GET /api/admin/ai`. The API key itself is never sent back.
#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct AiSettings {
    /// `none`, `local` or `claude`: what's in use now.
    pub provider: &'static str,
    /// True when nothing was picked in Settings and `ANTHROPIC_API_KEY` decides.
    pub from_environment: bool,
    /// The local server's address.
    pub url: Option<String>,
    pub model: Option<String>,
    /// A key is saved (for Claude, or the local server).
    pub api_key_set: bool,
    /// `ANTHROPIC_API_KEY` is set, so Claude works without a key here.
    pub environment_key: bool,
}

/// `PUT /api/admin/ai`.
#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct SaveAiSettings {
    pub provider: String,
    pub url: Option<String>,
    pub model: Option<String>,
    /// A new key. Left out keeps the saved one; empty removes it.
    pub api_key: Option<String>,
}

async fn row(pool: &Db) -> AppResult<Row> {
    let mut row: Row = pool
        .one(q(
            "SELECT ai_provider, ai_url, ai_model, ai_api_key FROM app_settings",
        ))
        .await?;
    // It may be stored encrypted (`SECRET_KEY`).
    row.ai_api_key = crate::secrets::open_opt(row.ai_api_key);
    Ok(row)
}

fn choice(r: &Row) -> AiChoice {
    let text = |v: &Option<String>| v.clone().filter(|s| !s.trim().is_empty());
    match r.ai_provider.as_deref() {
        Some("none") => AiChoice::None,
        Some("claude") => AiChoice::Claude {
            api_key: text(&r.ai_api_key),
            model: text(&r.ai_model),
        },
        Some("local") => AiChoice::Local(LocalConfig {
            url: text(&r.ai_url).unwrap_or_default(),
            model: text(&r.ai_model).unwrap_or_default(),
            api_key: text(&r.ai_api_key),
        }),
        _ => AiChoice::Environment,
    }
}

/// Puts the saved choice to use. Run at startup and after a restore.
pub async fn apply(pool: &Db, scraper: &ScraperService) -> AppResult<()> {
    let r = row(pool).await?;
    if let Err(e) = scraper.set_ai(&choice(&r)) {
        // A saved choice that no longer works (say, Claude with the
        // environment's key removed) turns the step off rather than failing.
        tracing::warn!("the AI step in Settings can't be used: {e:#}");
        scraper.set_ai(&AiChoice::None).ok();
    }
    Ok(())
}

pub async fn get(pool: &Db, scraper: &ScraperService) -> AppResult<AiSettings> {
    let r = row(pool).await?;
    let env = scraper.env_has_claude();
    let (provider, from_environment) = match r.ai_provider.as_deref() {
        Some("none") => ("none", false),
        Some("claude") => ("claude", false),
        Some("local") => ("local", false),
        _ => (if env { "claude" } else { "none" }, true),
    };
    Ok(AiSettings {
        provider,
        from_environment,
        url: r.ai_url,
        model: r.ai_model,
        api_key_set: r.ai_api_key.is_some_and(|k| !k.is_empty()),
        environment_key: env,
    })
}

pub async fn save(
    pool: &Db,
    scraper: &ScraperService,
    input: SaveAiSettings,
) -> AppResult<AiSettings> {
    let old = row(pool).await?;
    let clean = |v: Option<String>| v.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    let url = clean(input.url);
    let model = clean(input.model);
    let provider = input.provider.trim().to_ascii_lowercase();
    // A key belongs to one provider: Claude's isn't sent to a local server.
    let api_key = match input.api_key {
        None if old.ai_provider.as_deref() == Some(provider.as_str()) => old.ai_api_key.clone(),
        None => None,
        Some(k) => clean(Some(k)),
    };
    match provider.as_str() {
        "none" => {}
        "claude" => {
            if api_key.is_none() && !scraper.env_has_claude() {
                return Err(AppError::BadRequest(
                    "Add an Anthropic API key to use Claude.".into(),
                ));
            }
        }
        "local" => {
            let ok = url
                .as_deref()
                .and_then(|u| url::Url::parse(u).ok())
                .is_some_and(|u| matches!(u.scheme(), "http" | "https") && u.host().is_some());
            if !ok {
                return Err(AppError::BadRequest(
                    "Give the model server's address, like http://ollama:11434.".into(),
                ));
            }
            // On a hosted Rollcall the local network is the hosting's.
            if url.as_deref().is_some_and(crate::scraper::local::refuses) {
                return Err(AppError::BadRequest(crate::net::HOSTED_ONLY.into()));
            }
            if model.is_none() {
                return Err(AppError::BadRequest(
                    "Give the model's name, like qwen2.5vl:7b.".into(),
                ));
            }
        }
        _ => {
            return Err(AppError::BadRequest("Pick none, local or claude.".into()));
        }
    }
    if model.as_deref().is_some_and(|m| m.chars().count() > 200)
        || url.as_deref().is_some_and(|u| u.len() > 500)
        || api_key.as_deref().is_some_and(|k| k.len() > 500)
    {
        return Err(AppError::BadRequest("That's longer than it can be.".into()));
    }
    let new = Row {
        ai_provider: Some(provider),
        ai_url: url,
        ai_model: model,
        ai_api_key: api_key,
    };
    scraper
        .set_ai(&choice(&new))
        .map_err(|e| AppError::BadRequest(format!("{e:#}")))?;
    pool.run(
        q("UPDATE app_settings SET ai_provider = $1, ai_url = $2, ai_model = $3, ai_api_key = $4, updated_at = $5")
            .bind(new.ai_provider)
            .bind(new.ai_url)
            .bind(new.ai_model)
            .bind(crate::secrets::seal_opt(new.ai_api_key))
            .bind(now()),
    )
    .await?;
    get(pool, scraper).await
}
