//! Projects: your own groups of prints, with what each took and cost.

use super::power::{self, Power};
use crate::{
    db::{Db, Dec, OptDec, new_id, now, q},
    error::{AppError, AppResult},
    models::{
        NewProject, PlanFilament, PlannedFilament, PrintFailureReason, PrintOutcome, Project,
    },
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
           (SELECT count(*) FROM prints p
            WHERE p.project_id = pj.id AND NOT p.awaiting_print) AS print_count,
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
    with_usage(pool, me, rows, None).await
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
    Ok(with_usage(pool, me, vec![row], Some(id)).await?.remove(0))
}

/// Filament a project's prints took, in one currency.
#[derive(sqlx::FromRow)]
struct FilamentSum {
    project_id: Uuid,
    currency: Option<String>,
    #[sqlx(try_from = "Dec")]
    grams: Decimal,
    #[sqlx(try_from = "OptDec")]
    cost: Option<Decimal>,
}

/// Adds what the projects' prints took and cost: added up in the database
/// from what each print kept when it was logged (see [`super::snapshots`]),
/// for `only` that project or for all of yours.
async fn with_usage(
    pool: &Db,
    me: Uuid,
    rows: Vec<ProjectRow>,
    only: Option<Uuid>,
) -> AppResult<Vec<Project>> {
    let sums: Vec<FilamentSum> = pool
        .all(
            q(r#"
        SELECT p.project_id, ps.currency, sum(ps.grams) AS grams, sum(ps.cost) AS cost
        FROM prints p
        JOIN print_slots ps ON ps.print_id = p.id AND ps.status = 'logged'
        WHERE p.owner_id = $1 AND p.project_id IS NOT NULL
          AND ($2 IS NULL OR p.project_id = $2)
        GROUP BY p.project_id, ps.currency
        "#)
            .bind(me)
            .bind(only),
        )
        .await?;
    let mut grams: HashMap<Uuid, Decimal> = HashMap::new();
    let mut costs: HashMap<Uuid, BTreeMap<String, Decimal>> = HashMap::new();
    for s in sums {
        *grams.entry(s.project_id).or_default() += s.grams;
        if let Some(cost) = s.cost {
            let currency = s
                .currency
                .as_deref()
                .map(str::trim)
                .filter(|c| !c.is_empty())
                .unwrap_or("USD")
                .to_string();
            *costs
                .entry(s.project_id)
                .or_default()
                .entry(currency)
                .or_default() += cost;
        }
    }
    let mut power = power::by_project(pool, me, None, only).await?;
    let currency = power::currency(pool, me).await?;
    Ok(rows
        .into_iter()
        .map(|r| {
            let power: Power = power.remove(&Some(r.id)).unwrap_or_default();
            let power_cost = power.cost(&currency);
            Project {
                grams: grams.get(&r.id).copied().unwrap_or_default().round_dp(1),
                costs: costs
                    .remove(&r.id)
                    .unwrap_or_default()
                    .into_iter()
                    .map(|(c, v)| (c, v.round_dp(2)))
                    .collect(),
                hours: power.hours(),
                power_cost: power_cost.as_ref().map(|c| c.0),
                power_currency: power_cost.map(|c| c.1),
                id: r.id,
                name: r.name,
                notes: r.notes,
                archived: r.archived,
                created_at: r.created_at,
                print_count: r.print_count,
                failed_count: r.failed_count,
            }
        })
        .collect())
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

/// Sets a print's project, outcome, why it failed, time and pieces. The
/// project must be yours.
#[allow(clippy::too_many_arguments)]
pub async fn set_print(
    pool: &Db,
    me: Uuid,
    print_id: Uuid,
    project_id: Option<Uuid>,
    outcome: PrintOutcome,
    failure_reason: Option<Option<PrintFailureReason>>,
    failure_note: Option<Option<String>>,
    duration_s: Option<Option<i32>>,
    pieces: Option<Option<i32>>,
) -> AppResult<()> {
    let max = super::orders::MAX_QUANTITY;
    if pieces.flatten().is_some_and(|n| !(1..=max).contains(&n)) {
        return Err(AppError::BadRequest(format!(
            "a print makes 1 to {max} pieces"
        )));
    }
    let failure_note =
        failure_note.map(|n| n.map(|n| n.trim().to_string()).filter(|n| !n.is_empty()));
    if failure_note
        .as_ref()
        .and_then(Option::as_ref)
        .is_some_and(|n| n.chars().count() > 500)
    {
        return Err(AppError::BadRequest(
            "a failure note can be at most 500 characters".into(),
        ));
    }
    if duration_s.flatten().is_some_and(|d| d < 0) {
        return Err(AppError::BadRequest(
            "a print can't run for negative time".into(),
        ));
    }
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
    // A success has no reason; a failure keeps what isn't sent.
    if outcome == PrintOutcome::Success {
        pool.run(
            q("UPDATE prints SET failure_reason = NULL, failure_note = NULL WHERE id = $1")
                .bind(print_id),
        )
        .await?;
    } else {
        if let Some(reason) = failure_reason {
            pool.run(
                q("UPDATE prints SET failure_reason = $1 WHERE id = $2")
                    .bind(reason)
                    .bind(print_id),
            )
            .await?;
        }
        if let Some(note) = failure_note {
            pool.run(
                q("UPDATE prints SET failure_note = $1 WHERE id = $2")
                    .bind(note)
                    .bind(print_id),
            )
            .await?;
        }
    }
    if let Some(d) = duration_s {
        let before: Option<i32> = pool
            .scalar(q("SELECT duration_s FROM prints WHERE id = $1").bind(print_id))
            .await?;
        pool.run(
            q("UPDATE prints SET duration_s = $1 WHERE id = $2")
                .bind(d)
                .bind(print_id),
        )
        .await?;
        // A different time took different energy; the same one keeps its cost.
        if before != d {
            super::snapshots::reprice_power(pool, print_id).await?;
        }
    }
    if let Some(n) = pieces {
        pool.run(
            q("UPDATE prints SET pieces = $1 WHERE id = $2")
                .bind(n)
                .bind(print_id),
        )
        .await?;
    }
    Ok(())
}

/// The most filaments one project can plan.
const MAX_PLANNED: usize = 100;

#[derive(sqlx::FromRow)]
struct PlannedRow {
    filament_id: Uuid,
    #[sqlx(try_from = "crate::db::Dec")]
    grams: Decimal,
    brand_name: String,
    material_code: String,
    product_name: Option<String>,
    color_name: String,
    color_hex: Option<String>,
}

#[derive(sqlx::FromRow)]
struct UsedRow {
    filament_id: Uuid,
    #[sqlx(try_from = "crate::db::Dec")]
    grams: Decimal,
}

/// What the project plans to use, with what's used and in stock.
pub async fn planned(pool: &Db, me: Uuid, id: Uuid) -> AppResult<Vec<PlannedFilament>> {
    get(pool, me, id).await?;
    let rows: Vec<PlannedRow> = pool
        .all(
            q(r#"
        SELECT pf.filament_id, pf.grams, b.name AS brand_name, m.code AS material_code,
               f.product_name, f.color_name, f.color_hex
        FROM project_filaments pf
        JOIN filaments f ON f.id = pf.filament_id
        JOIN brands b    ON b.id = f.brand_id
        JOIN materials m ON m.id = f.material_id
        WHERE pf.project_id = $1
        ORDER BY pf.created_at, b.name, f.color_name
        "#)
            .bind(id),
        )
        .await?;
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    // By the filament each slot was taken from, kept on the slot: a spool
    // deleted since still counts toward the plan.
    let used: Vec<UsedRow> = pool
        .all(
            q(r#"
        SELECT ps.filament_id, sum(ps.grams) AS grams
        FROM prints p
        JOIN print_slots ps ON ps.print_id = p.id AND ps.status = 'logged'
        WHERE p.owner_id = $1 AND p.project_id = $2 AND ps.filament_id IS NOT NULL
        GROUP BY ps.filament_id
        "#)
            .bind(me)
            .bind(id),
        )
        .await?;
    let used_g: HashMap<Uuid, Decimal> =
        used.into_iter().map(|u| (u.filament_id, u.grams)).collect();
    let in_stock: Vec<UsedRow> = pool
        .all(
            q(r#"
        SELECT s.filament_id, sum(s.remaining_weight_g) AS grams
        FROM spools s
        WHERE s.owner_id = $1 AND s.status NOT IN ('empty', 'archived')
        GROUP BY s.filament_id
        "#)
            .bind(me),
        )
        .await?;
    let stock: HashMap<Uuid, Decimal> = in_stock
        .into_iter()
        .map(|u| (u.filament_id, u.grams))
        .collect();
    Ok(rows
        .into_iter()
        .map(|r| {
            let used = used_g.get(&r.filament_id).copied().unwrap_or_default();
            let in_stock = stock.get(&r.filament_id).copied().unwrap_or_default();
            let to_go = (r.grams - used).max(Decimal::ZERO);
            PlannedFilament {
                filament_id: r.filament_id,
                grams: r.grams.round_dp(1),
                used_g: used.round_dp(1),
                in_stock_g: in_stock.round_dp(1),
                short_g: (to_go - in_stock).max(Decimal::ZERO).round_dp(1),
                brand_name: r.brand_name,
                material_code: r.material_code,
                product_name: r.product_name,
                color_name: r.color_name,
                color_hex: r.color_hex,
            }
        })
        .collect())
}

/// Replaces what the project plans to use. Each filament must be yours,
/// and is listed once; grams over zero.
pub async fn set_planned(
    pool: &Db,
    me: Uuid,
    id: Uuid,
    plan: &[PlanFilament],
) -> AppResult<Vec<PlannedFilament>> {
    get(pool, me, id).await?;
    if plan.len() > MAX_PLANNED {
        return Err(AppError::BadRequest(format!(
            "a project can plan at most {MAX_PLANNED} filaments"
        )));
    }
    let mut seen = std::collections::HashSet::new();
    for p in plan {
        if !seen.insert(p.filament_id) {
            return Err(AppError::BadRequest("a filament is listed twice".into()));
        }
        if p.grams <= Decimal::ZERO || p.grams >= Decimal::from(1_000_000) {
            return Err(AppError::BadRequest(
                "planned grams are more than 0 and less than 1,000,000".into(),
            ));
        }
        let mine: Option<Uuid> = pool
            .scalar_opt(
                q("SELECT id FROM filaments WHERE id = $1 AND owner_id = $2")
                    .bind(p.filament_id)
                    .bind(me),
            )
            .await?;
        if mine.is_none() {
            return Err(AppError::BadRequest("no such filament".into()));
        }
    }
    let mut tx = pool.begin().await?;
    tx.run(q("DELETE FROM project_filaments WHERE project_id = $1").bind(id))
        .await?;
    let at = now();
    for (i, p) in plan.iter().enumerate() {
        tx.run(
            q(r#"
            INSERT INTO project_filaments (id, project_id, filament_id, grams, created_at)
            VALUES ($1, $2, $3, $4, $5)
            "#)
            .bind(new_id())
            .bind(id)
            .bind(p.filament_id)
            .bind(p.grams.round_dp(2))
            // Kept in the order given.
            .bind(at + chrono::Duration::milliseconds(i as i64)),
        )
        .await?;
    }
    tx.commit().await?;
    planned(pool, me, id).await
}
