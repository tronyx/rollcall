//! Projects: your own groups of prints, with what each took and cost.

use super::{
    power,
    stats::{UsedSlot, add_cost, used_slots},
};
use crate::{
    db::{Db, new_id, now, q},
    error::{AppError, AppResult},
    models::{
        NewProject, PlanFilament, PlannedFilament, PrintOutcome, Project, SpoolFilter, SpoolStatus,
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
    let used = used_slots(pool, me, None).await?;
    let power = power_by_project(pool, me).await?;
    Ok(with_usage(rows, &used, &power))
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
    let power = power_by_project(pool, me).await?;
    Ok(with_usage(vec![row], &used, &power).remove(0))
}

/// Seconds and electricity cost by project, with the currency.
struct ProjectPower {
    seconds: HashMap<Uuid, i64>,
    costs: HashMap<Uuid, Decimal>,
    currency: String,
}

async fn power_by_project(pool: &Db, me: Uuid) -> AppResult<ProjectPower> {
    let rate = power::rate(pool, me).await?;
    let mut out = ProjectPower {
        seconds: HashMap::new(),
        costs: HashMap::new(),
        currency: rate.currency.clone(),
    };
    for p in power::prints(pool, me, &rate, None).await? {
        let Some(pid) = p.project_id else { continue };
        *out.seconds.entry(pid).or_default() += p.seconds;
        if let Some(c) = p.cost {
            *out.costs.entry(pid).or_default() += c;
        }
    }
    Ok(out)
}

fn with_usage(rows: Vec<ProjectRow>, used: &[UsedSlot], power: &ProjectPower) -> Vec<Project> {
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
            hours: (Decimal::from(power.seconds.get(&r.id).copied().unwrap_or_default())
                / Decimal::from(3600))
            .round_dp(1),
            power_cost: power.costs.get(&r.id).copied(),
            power_currency: power
                .costs
                .contains_key(&r.id)
                .then(|| power.currency.clone()),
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
    duration_s: Option<Option<i32>>,
) -> AppResult<()> {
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
    if let Some(d) = duration_s {
        pool.run(
            q("UPDATE prints SET duration_s = $1 WHERE id = $2")
                .bind(d)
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
    let used: Vec<UsedRow> = pool
        .all(
            q(r#"
        SELECT s.filament_id, ps.grams
        FROM prints p
        JOIN print_slots ps ON ps.print_id = p.id AND ps.status = 'logged'
        JOIN spools s       ON s.id = ps.spool_id
        WHERE p.owner_id = $1 AND p.project_id = $2
        "#)
            .bind(me)
            .bind(id),
        )
        .await?;
    let mut used_g: HashMap<Uuid, Decimal> = HashMap::new();
    for u in used {
        *used_g.entry(u.filament_id).or_default() += u.grams;
    }
    let mut stock: HashMap<Uuid, Decimal> = HashMap::new();
    for s in super::spools::list_spools(pool, me, &SpoolFilter::default()).await? {
        if s.owner_id == me && !matches!(s.status, SpoolStatus::Empty | SpoolStatus::Archived) {
            *stock.entry(s.filament_id).or_default() += s.remaining_weight_g;
        }
    }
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
