//! Filament dryers, each with its slots. A drying session says which
//! dryer and which slot its spool is in.

use super::drying::{self, DryingSession};
use super::photos::{self, Machine};
use crate::{
    db::{Db, new_id, now, q},
    error::{AppError, AppResult},
    models::trim_opt,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// A dryer, with what is drying in it.
#[derive(Debug, Clone, Serialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct Dryer {
    pub id: Uuid,
    pub name: String,
    pub model: Option<String>,
    /// How many spools it takes at once, 1 to 32.
    pub slots: i32,
    pub notes: Option<String>,
    /// The sessions running in it, by slot.
    #[sqlx(skip)]
    pub drying: Vec<DryingSession>,
    /// Your own picture of it, at `/api/photos/{id}/file`. None: the app
    /// shows a drawing of its model.
    #[sqlx(skip)]
    pub photo_url: Option<String>,
}

/// `POST /api/dryers` and `PUT /api/dryers/{id}`.
#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct NewDryer {
    pub name: String,
    #[serde(default)]
    pub model: Option<String>,
    pub slots: i32,
    #[serde(default)]
    pub notes: Option<String>,
}

const COLUMNS: &str = "id, name, model, slots, notes";

async fn with_drying(pool: &Db, mut dryer: Dryer) -> AppResult<Dryer> {
    dryer.drying = drying::running_in(pool, dryer.id).await?;
    Ok(dryer)
}

/// One dryer with what is drying in it and its picture.
async fn complete(pool: &Db, dryer: Dryer) -> AppResult<Dryer> {
    let mut dryer = with_drying(pool, dryer).await?;
    dryer.photo_url = photos::machine_photo_url(pool, Machine::Dryer, dryer.id).await?;
    Ok(dryer)
}

/// Your dryers, by name.
pub async fn list(pool: &Db, me: Uuid) -> AppResult<Vec<Dryer>> {
    let dryers: Vec<Dryer> = pool
        .all(
            q(format!(
                "SELECT {COLUMNS} FROM dryers WHERE owner_id = $1 ORDER BY lower(name), id"
            ))
            .bind(me),
        )
        .await?;
    let mut pictures = photos::machine_photo_urls(pool, me, Machine::Dryer).await?;
    let mut out = Vec::with_capacity(dryers.len());
    for dryer in dryers {
        let mut dryer = with_drying(pool, dryer).await?;
        dryer.photo_url = pictures.remove(&dryer.id);
        out.push(dryer);
    }
    Ok(out)
}

/// One of your dryers' name and slots.
pub async fn mine(pool: &Db, me: Uuid, id: Uuid) -> AppResult<(String, i32)> {
    pool.opt(
        q("SELECT name, slots FROM dryers WHERE id = $1 AND owner_id = $2")
            .bind(id)
            .bind(me),
    )
    .await?
    .ok_or(AppError::NotFound("dryer"))
}

/// Adds a dryer (`id` is None) or changes one. It can't lose a slot a
/// spool is in.
pub async fn save(pool: &Db, me: Uuid, id: Option<Uuid>, input: NewDryer) -> AppResult<Dryer> {
    let name = input.name.trim().to_string();
    if name.is_empty() {
        return Err(AppError::BadRequest("A dryer needs a name.".into()));
    }
    if !(1..=32).contains(&input.slots) {
        return Err(AppError::BadRequest("A dryer has 1 to 32 slots.".into()));
    }
    let model = trim_opt(input.model);
    let notes = trim_opt(input.notes);
    let at = now();
    let id = match id {
        None => {
            let id = new_id();
            pool.run(
                q(r#"
                INSERT INTO dryers (id, owner_id, name, model, slots, notes, created_at, updated_at)
                VALUES ($1, $2, $3, $4, $5, $6, $7, $7)
                "#)
                .bind(id)
                .bind(me)
                .bind(&name)
                .bind(&model)
                .bind(input.slots)
                .bind(&notes)
                .bind(at),
            )
            .await?;
            id
        }
        Some(id) => {
            mine(pool, me, id).await?;
            drying::close_stale(pool).await?;
            let highest: Option<i32> = pool
                .scalar(
                    q("SELECT max(slot) FROM drying_sessions \
                       WHERE dryer_id = $1 AND ended_at IS NULL")
                    .bind(id),
                )
                .await?;
            if let Some(slot) = highest.filter(|s| *s > input.slots) {
                return Err(AppError::Conflict(format!(
                    "Slot {slot} is in use. Take that spool out first."
                )));
            }
            pool.run(
                q(r#"
                UPDATE dryers
                SET name = $3, model = $4, slots = $5, notes = $6, updated_at = $7
                WHERE id = $1 AND owner_id = $2
                "#)
                .bind(id)
                .bind(me)
                .bind(&name)
                .bind(&model)
                .bind(input.slots)
                .bind(&notes)
                .bind(at),
            )
            .await?;
            id
        }
    };
    let dryer: Dryer = pool
        .one(q(format!("SELECT {COLUMNS} FROM dryers WHERE id = $1")).bind(id))
        .await?;
    complete(pool, dryer).await
}

/// Deletes a dryer with nothing drying in it. Its finished sessions stay
/// in the history, with the name they kept.
/// Deletes your dryer, unless spools are drying in it, and gives back its
/// picture's file names, for the caller to remove.
pub async fn delete(pool: &Db, me: Uuid, id: Uuid) -> AppResult<Vec<String>> {
    mine(pool, me, id).await?;
    drying::close_stale(pool).await?;
    let busy: bool = pool
        .scalar(
            q("SELECT EXISTS (SELECT 1 FROM drying_sessions \
               WHERE dryer_id = $1 AND ended_at IS NULL)")
            .bind(id),
        )
        .await?;
    if busy {
        return Err(AppError::Conflict(
            "Spools are drying in it. Take them out first.".into(),
        ));
    }
    photos::delete_machine(pool, me, Machine::Dryer, id).await
}
