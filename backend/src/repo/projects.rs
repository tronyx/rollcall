//! Projects: your own groups of prints, with what each took and cost.

use super::stats::{UsedSlot, add_cost, used_slots};
use crate::{
    db::{Db, new_id, now, q},
    error::{AppError, AppResult},
    models::{NewProject, PrintOutcome, Project},
};
use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use std::collections::{BTreeMap, HashMap};
use uuid::Uuid;

#[derive(sqlx::FromRow)]
struct ProjectRow {
    id: Uuid,
    name: String,
    notes: Option<String>,
    archived: bool,
    created_at: DateTime<Utc>,
    print_count: i64,
    failed_count: i64,
}

const SELECT: &str = r#"
    SELECT pj.id, pj.name, pj.notes, pj.archived, pj.created_at,
           (SELECT count(*) FROM prints p WHERE p.project_id = pj.id) AS print_count,
           (SELECT count(*) FROM prints p
            WHERE p.project_id = pj.id AND p.outcome = 'failed') AS failed_count
    FROM projects pj
"#;

/// Yours, newest first, archived ones last.
pub async fn list(pool: &Db, me: Uuid) -> AppResult<Vec<Project>> {
    let rows: Vec<ProjectRow> = pool
        .all(
            q(format!(
                "{SELECT} WHERE pj.owner_id = $1 ORDER BY pj.archived, pj.created_at DESC, pj.id DESC"
            ))
            .bind(me),
        )
        .await?;
    let used = used_slots(pool, me, None).await?;
    Ok(with_usage(rows, &used))
}

pub async fn get(pool: &Db, me: Uuid, id: Uuid) -> AppResult<Project> {
    let row: ProjectRow = pool
        .opt(
            q(format!("{SELECT} WHERE pj.owner_id = $1 AND pj.id = $2"))
                .bind(me)
                .bind(id),
        )
        .await?
        .ok_or(AppError::NotFound("project"))?;
    let used = used_slots(pool, me, None).await?;
    Ok(with_usage(vec![row], &used).remove(0))
}

fn with_usage(rows: Vec<ProjectRow>, used: &[UsedSlot]) -> Vec<Project> {
    let mut grams: HashMap<Uuid, Decimal> = HashMap::new();
    let mut costs: HashMap<Uuid, BTreeMap<String, Decimal>> = HashMap::new();
    for s in used {
        let Some(pid) = s.project_id else { continue };
        *grams.entry(pid).or_default() += s.grams;
        add_cost(costs.entry(pid).or_default(), s);
    }
    rows.into_iter()
        .map(|r| Project {
            grams: grams.get(&r.id).copied().unwrap_or_default().round_dp(1),
            costs: costs
                .remove(&r.id)
                .unwrap_or_default()
                .into_iter()
                .map(|(c, v)| (c, v.round_dp(2)))
                .collect(),
            id: r.id,
            name: r.name,
            notes: r.notes,
            archived: r.archived,
            created_at: r.created_at,
            print_count: r.print_count,
            failed_count: r.failed_count,
        })
        .collect()
}

fn clean(input: &NewProject) -> AppResult<(String, Option<String>)> {
    let name = input.name.trim();
    if name.is_empty() || name.chars().count() > 200 {
        return Err(AppError::BadRequest(
            "a project name is 1 to 200 characters".into(),
        ));
    }
    let notes = input
        .notes
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .map(str::to_string);
    Ok((name.to_string(), notes))
}

fn name_taken(e: sqlx::Error) -> AppError {
    match AppError::from(e) {
        AppError::Conflict(_) => {
            AppError::Conflict("you already have a project with that name".into())
        }
        other => other,
    }
}

pub async fn create(pool: &Db, me: Uuid, input: &NewProject) -> AppResult<Project> {
    let (name, notes) = clean(input)?;
    let id = new_id();
    pool.run(
        q(r#"
        INSERT INTO projects (id, owner_id, name, notes, archived, created_at, updated_at)
        VALUES ($1, $2, $3, $4, $5, $6, $6)
        "#)
        .bind(id)
        .bind(me)
        .bind(name)
        .bind(notes)
        .bind(input.archived)
        .bind(now()),
    )
    .await
    .map_err(name_taken)?;
    get(pool, me, id).await
}

pub async fn update(pool: &Db, me: Uuid, id: Uuid, input: &NewProject) -> AppResult<Project> {
    let (name, notes) = clean(input)?;
    // Checked first: MySQL counts a row set to what it was as unchanged.
    get(pool, me, id).await?;
    pool.run(
        q(r#"
        UPDATE projects SET name = $1, notes = $2, archived = $3, updated_at = $4
        WHERE id = $5 AND owner_id = $6
        "#)
        .bind(name)
        .bind(notes)
        .bind(input.archived)
        .bind(now())
        .bind(id)
        .bind(me),
    )
    .await
    .map_err(name_taken)?;
    get(pool, me, id).await
}

/// Its prints stay, without a project.
pub async fn delete(pool: &Db, me: Uuid, id: Uuid) -> AppResult<()> {
    // Not left to ON DELETE SET NULL alone: SQLite only does that with
    // foreign keys on, and this keeps every backend the same.
    let mut tx = pool.begin().await?;
    tx.run(
        q("UPDATE prints SET project_id = NULL WHERE project_id = $1 AND owner_id = $2")
            .bind(id)
            .bind(me),
    )
    .await?;
    let n = tx
        .run(
            q("DELETE FROM projects WHERE id = $1 AND owner_id = $2")
                .bind(id)
                .bind(me),
        )
        .await?;
    if n == 0 {
        return Err(AppError::NotFound("project"));
    }
    tx.commit().await?;
    Ok(())
}

/// Sets a print's project and outcome. The project must be yours.
pub async fn set_print(
    pool: &Db,
    me: Uuid,
    print_id: Uuid,
    project_id: Option<Uuid>,
    outcome: PrintOutcome,
) -> AppResult<()> {
    if let Some(pid) = project_id {
        let mine: Option<Uuid> = pool
            .scalar_opt(
                q("SELECT id FROM projects WHERE id = $1 AND owner_id = $2")
                    .bind(pid)
                    .bind(me),
            )
            .await?;
        if mine.is_none() {
            return Err(AppError::BadRequest("no such project".into()));
        }
    }
    let mine: Option<Uuid> = pool
        .scalar_opt(
            q("SELECT id FROM prints WHERE id = $1 AND owner_id = $2")
                .bind(print_id)
                .bind(me),
        )
        .await?;
    if mine.is_none() {
        return Err(AppError::NotFound("print"));
    }
    pool.run(
        q("UPDATE prints SET project_id = $1, outcome = $2 WHERE id = $3")
            .bind(project_id)
            .bind(outcome)
            .bind(print_id),
    )
    .await?;
    Ok(())
}
