//! Label templates: the label designs each account saves.

use crate::{
    db::{Db, new_id, now, q},
    error::{AppError, AppResult},
    models::{LabelTemplate, SaveLabelTemplate},
};
use chrono::{DateTime, Utc};
use uuid::Uuid;

/// Each account can save up to this many designs.
const MAX_TEMPLATES: i64 = 50;
/// A design's JSON, at most this many bytes.
const MAX_DESIGN: usize = 16 * 1024;

#[derive(sqlx::FromRow)]
struct Row {
    id: Uuid,
    name: String,
    design: String,
    updated_at: DateTime<Utc>,
}

impl From<Row> for LabelTemplate {
    fn from(r: Row) -> Self {
        Self {
            id: r.id,
            name: r.name,
            design: serde_json::from_str(&r.design).unwrap_or_default(),
            updated_at: r.updated_at,
        }
    }
}

pub async fn list(pool: &Db, me: Uuid) -> AppResult<Vec<LabelTemplate>> {
    let rows: Vec<Row> = pool
        .all(
            q("SELECT id, name, design, updated_at FROM label_templates WHERE owner_id = $1 ORDER BY lower(name)")
                .bind(me),
        )
        .await?;
    Ok(rows.into_iter().map(Into::into).collect())
}

async fn own(pool: &Db, me: Uuid, id: Uuid) -> AppResult<LabelTemplate> {
    pool.opt::<Row>(
        q("SELECT id, name, design, updated_at FROM label_templates WHERE id = $1 AND owner_id = $2")
            .bind(id)
            .bind(me),
    )
    .await?
    .map(Into::into)
    .ok_or(AppError::NotFound("label template"))
}

/// The name, trimmed, and the design as the JSON text to store.
fn clean(input: &SaveLabelTemplate) -> AppResult<(String, String)> {
    let name = input.name.trim();
    if name.is_empty() || name.chars().count() > 60 {
        return Err(AppError::BadRequest(
            "a template name is 1 to 60 characters".into(),
        ));
    }
    if !input.design.is_object() {
        return Err(AppError::BadRequest("design must be a JSON object".into()));
    }
    let design = input.design.to_string();
    if design.len() > MAX_DESIGN {
        return Err(AppError::BadRequest(format!(
            "a design is at most {} KB",
            MAX_DESIGN / 1024
        )));
    }
    Ok((name.to_string(), design))
}

fn name_taken(e: sqlx::Error) -> AppError {
    match AppError::from(e) {
        AppError::Conflict(_) => {
            AppError::Conflict("you already have a template with that name".into())
        }
        other => other,
    }
}

pub async fn create(pool: &Db, me: Uuid, input: SaveLabelTemplate) -> AppResult<LabelTemplate> {
    let (name, design) = clean(&input)?;
    let count: i64 = pool
        .scalar(q("SELECT count(*) FROM label_templates WHERE owner_id = $1").bind(me))
        .await?;
    if count >= MAX_TEMPLATES {
        return Err(AppError::BadRequest(format!(
            "you can save up to {MAX_TEMPLATES} templates"
        )));
    }
    let id = new_id();
    pool.run(
        q(r#"
        INSERT INTO label_templates (id, owner_id, name, design, created_at, updated_at)
        VALUES ($1, $2, $3, $4, $5, $5)
        "#)
        .bind(id)
        .bind(me)
        .bind(name)
        .bind(design)
        .bind(now()),
    )
    .await
    .map_err(name_taken)?;
    own(pool, me, id).await
}

pub async fn update(
    pool: &Db,
    me: Uuid,
    id: Uuid,
    input: SaveLabelTemplate,
) -> AppResult<LabelTemplate> {
    own(pool, me, id).await?;
    let (name, design) = clean(&input)?;
    pool.run(
        q("UPDATE label_templates SET name = $1, design = $2, updated_at = $3 WHERE id = $4")
            .bind(name)
            .bind(design)
            .bind(now())
            .bind(id),
    )
    .await
    .map_err(name_taken)?;
    own(pool, me, id).await
}

pub async fn delete(pool: &Db, me: Uuid, id: Uuid) -> AppResult<()> {
    own(pool, me, id).await?;
    pool.run(q("DELETE FROM label_templates WHERE id = $1").bind(id))
        .await?;
    Ok(())
}
