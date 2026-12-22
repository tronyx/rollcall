//! Custom fields: each account's own extra fields on its spools.

use super::{contains_pattern, spools};
use crate::{
    db::{Db, ilike, new_id, now, q},
    error::{AppError, AppResult},
    models::{CustomField, CustomValue, FieldKind, SaveCustomField, SpoolView},
};
use chrono::NaiveDate;
use rust_decimal::Decimal;
use std::{
    collections::{HashMap, HashSet},
    str::FromStr,
};
use uuid::Uuid;

/// Each account can add up to this many fields.
const MAX_FIELDS: i64 = 50;
const MAX_TEXT: usize = 500;

#[derive(sqlx::FromRow)]
struct FieldRow {
    id: Uuid,
    owner_id: Uuid,
    name: String,
    kind: FieldKind,
    choices: Option<String>,
    sort_order: i32,
}

impl FieldRow {
    fn choices(&self) -> Vec<String> {
        self.choices
            .as_deref()
            .and_then(|c| serde_json::from_str(c).ok())
            .unwrap_or_default()
    }
    fn into_field(self) -> CustomField {
        let choices = self.choices();
        CustomField {
            id: self.id,
            name: self.name,
            kind: self.kind,
            choices,
            sort_order: self.sort_order,
        }
    }
}

const FIELD_COLUMNS: &str = "id, owner_id, name, kind, choices, sort_order";

pub async fn list(pool: &Db, me: Uuid) -> AppResult<Vec<CustomField>> {
    let rows: Vec<FieldRow> = pool
        .all(
            q(format!(
                "SELECT {FIELD_COLUMNS} FROM custom_fields WHERE owner_id = $1 ORDER BY sort_order, lower(name)"
            ))
            .bind(me),
        )
        .await?;
    Ok(rows.into_iter().map(FieldRow::into_field).collect())
}

async fn own_field(pool: &Db, me: Uuid, id: Uuid) -> AppResult<FieldRow> {
    pool.opt(
        q(format!(
            "SELECT {FIELD_COLUMNS} FROM custom_fields WHERE id = $1 AND owner_id = $2"
        ))
        .bind(id)
        .bind(me),
    )
    .await?
    .ok_or(AppError::NotFound("custom field"))
}

fn clean_choices(kind: FieldKind, choices: Vec<String>) -> AppResult<Option<String>> {
    if kind != FieldKind::Choice {
        return Ok(None);
    }
    let mut seen = HashSet::new();
    let list: Vec<String> = choices
        .into_iter()
        .map(|c| c.trim().to_string())
        .filter(|c| !c.is_empty() && seen.insert(c.to_lowercase()))
        .collect();
    if list.is_empty() {
        return Err(AppError::BadRequest(
            "a choice field needs at least one choice".into(),
        ));
    }
    if list.len() > 100 || list.iter().any(|c| c.chars().count() > 100) {
        return Err(AppError::BadRequest(
            "use up to 100 choices of up to 100 characters".into(),
        ));
    }
    Ok(Some(
        serde_json::to_string(&list).expect("strings serialize"),
    ))
}

fn clean_name(name: &str) -> AppResult<String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 60 {
        return Err(AppError::BadRequest(
            "a field name is 1 to 60 characters".into(),
        ));
    }
    Ok(name.to_string())
}

pub async fn create(pool: &Db, me: Uuid, input: SaveCustomField) -> AppResult<CustomField> {
    let name = clean_name(&input.name)?;
    let kind = input
        .kind
        .ok_or_else(|| AppError::BadRequest("kind is required".into()))?;
    let choices = clean_choices(kind, input.choices)?;
    let count: i64 = pool
        .scalar(q("SELECT count(*) FROM custom_fields WHERE owner_id = $1").bind(me))
        .await?;
    if count >= MAX_FIELDS {
        return Err(AppError::BadRequest(format!(
            "you can add up to {MAX_FIELDS} fields"
        )));
    }
    let id = new_id();
    pool.run(
        q(r#"
        INSERT INTO custom_fields (id, owner_id, name, kind, choices, sort_order, created_at, updated_at)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $7)
        "#)
        .bind(id)
        .bind(me)
        .bind(name)
        .bind(kind)
        .bind(choices)
        .bind(input.sort_order)
        .bind(now()),
    )
    .await
    .map_err(name_taken)?;
    Ok(own_field(pool, me, id).await?.into_field())
}

fn name_taken(e: sqlx::Error) -> AppError {
    match AppError::from(e) {
        AppError::Conflict(_) => {
            AppError::Conflict("you already have a field with that name".into())
        }
        other => other,
    }
}

pub async fn update(
    pool: &Db,
    me: Uuid,
    id: Uuid,
    input: SaveCustomField,
) -> AppResult<CustomField> {
    let field = own_field(pool, me, id).await?;
    if input.kind.is_some_and(|k| k != field.kind) {
        return Err(AppError::BadRequest(
            "a field's kind can't change; add a new field instead".into(),
        ));
    }
    let name = clean_name(&input.name)?;
    let choices = clean_choices(field.kind, input.choices)?;
    pool.run(
        q("UPDATE custom_fields SET name = $1, choices = $2, sort_order = $3, updated_at = $4 WHERE id = $5")
            .bind(name)
            .bind(choices)
            .bind(input.sort_order)
            .bind(now())
            .bind(id),
    )
    .await
    .map_err(name_taken)?;
    Ok(own_field(pool, me, id).await?.into_field())
}

pub async fn delete(pool: &Db, me: Uuid, id: Uuid) -> AppResult<()> {
    own_field(pool, me, id).await?;
    pool.run(q("DELETE FROM custom_fields WHERE id = $1").bind(id))
        .await?;
    Ok(())
}

/// A value as stored: numbers normalized, `true`/`false`, `YYYY-MM-DD`, or a
/// choice spelled as the field spells it. Empty means no value.
fn normalize(kind: FieldKind, choices: &[String], raw: &str) -> Result<Option<String>, String> {
    let v = raw.trim();
    if v.is_empty() {
        return Ok(None);
    }
    Ok(Some(match kind {
        FieldKind::Text => {
            if v.chars().count() > MAX_TEXT {
                return Err(format!("up to {MAX_TEXT} characters"));
            }
            v.to_string()
        }
        FieldKind::Number => Decimal::from_str(&v.replace(',', ""))
            .map_err(|_| format!("{v} isn't a number"))?
            .normalize()
            .to_string(),
        FieldKind::Boolean => match v.to_ascii_lowercase().as_str() {
            "true" | "yes" | "1" => "true".into(),
            "false" | "no" | "0" => "false".into(),
            _ => return Err("use true or false".into()),
        },
        FieldKind::Date => NaiveDate::from_str(v)
            .map_err(|_| format!("{v} isn't a date like 2026-11-28"))?
            .to_string(),
        FieldKind::Choice => choices
            .iter()
            .find(|c| c.eq_ignore_ascii_case(v))
            .cloned()
            .ok_or_else(|| format!("{v} isn't one of the choices: {}", choices.join(", ")))?,
    }))
}

/// Sets a spool's values: each field id to a value, or null to clear it.
/// The fields are the spool owner's; you need edit access to the spool.
pub async fn set_values(
    pool: &Db,
    me: Uuid,
    spool: Uuid,
    values: HashMap<Uuid, Option<serde_json::Value>>,
) -> AppResult<SpoolView> {
    let owner = spools::require_edit(pool, me, spool).await?;
    let fields: Vec<FieldRow> = pool
        .all(
            q(format!(
                "SELECT {FIELD_COLUMNS} FROM custom_fields WHERE owner_id = $1"
            ))
            .bind(owner),
        )
        .await?;
    let mut tx = pool.begin().await?;
    for (field_id, value) in values {
        let field = fields
            .iter()
            .find(|f| f.id == field_id)
            .ok_or(AppError::NotFound("custom field"))?;
        let raw = match value {
            None | Some(serde_json::Value::Null) => String::new(),
            Some(serde_json::Value::String(s)) => s,
            Some(other) => other.to_string(),
        };
        let value = normalize(field.kind, &field.choices(), &raw)
            .map_err(|e| AppError::BadRequest(format!("{}: {e}", field.name)))?;
        tx.run(
            q("DELETE FROM spool_custom_values WHERE field_id = $1 AND spool_id = $2")
                .bind(field_id)
                .bind(spool),
        )
        .await?;
        if let Some(v) = value {
            tx.run(
                q("INSERT INTO spool_custom_values (field_id, spool_id, value) VALUES ($1, $2, $3)")
                    .bind(field_id)
                    .bind(spool)
                    .bind(v),
            )
            .await?;
        }
    }
    // Writing the spool row marks it changed (and orders concurrent edits).
    tx.run(
        q("UPDATE spools SET updated_at = $1 WHERE id = $2")
            .bind(now())
            .bind(spool),
    )
    .await?;
    tx.commit().await?;
    spools::get_spool(pool, me, spool).await
}

/// Fills in each spool's `custom`: all of its owner's fields, in order, with
/// the spool's values.
pub async fn attach(pool: &Db, list: &mut [SpoolView]) -> AppResult<()> {
    if list.is_empty() {
        return Ok(());
    }
    let owners: Vec<Uuid> = list
        .iter()
        .map(|s| s.owner_id)
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    let marks: Vec<String> = (1..=owners.len()).map(|i| format!("${i}")).collect();
    let mut fq = q(format!(
        "SELECT {FIELD_COLUMNS} FROM custom_fields WHERE owner_id IN ({}) ORDER BY sort_order, lower(name)",
        marks.join(", ")
    ));
    let mut vq = q(format!(
        "SELECT v.field_id, v.spool_id, v.value FROM spool_custom_values v \
         JOIN custom_fields f ON f.id = v.field_id WHERE f.owner_id IN ({})",
        marks.join(", ")
    ));
    for o in &owners {
        fq = fq.bind(*o);
        vq = vq.bind(*o);
    }
    let fields: Vec<FieldRow> = pool.all(fq).await?;
    if fields.is_empty() {
        return Ok(());
    }
    let values: Vec<(Uuid, Uuid, String)> = pool.all(vq).await?;
    let values: HashMap<(Uuid, Uuid), String> =
        values.into_iter().map(|(f, s, v)| ((f, s), v)).collect();
    let mut by_owner: HashMap<Uuid, Vec<&FieldRow>> = HashMap::new();
    for f in &fields {
        by_owner.entry(f.owner_id).or_default().push(f);
    }
    for s in list.iter_mut() {
        s.custom = by_owner
            .get(&s.owner_id)
            .into_iter()
            .flatten()
            .map(|f| CustomValue {
                field_id: f.id,
                name: f.name.clone(),
                kind: f.kind,
                choices: f.choices(),
                value: values.get(&(f.id, s.id)).cloned(),
            })
            .collect();
    }
    Ok(())
}

/// The SQL conditions for custom field filters, numbered from `$first`,
/// and their values. Only your own fields can be filtered on.
pub async fn filter_sql(
    pool: &Db,
    me: Uuid,
    filters: &[(Uuid, String)],
    first: usize,
) -> AppResult<(String, Vec<(Uuid, String)>)> {
    let mut sql = String::new();
    let mut binds = Vec::new();
    for (field_id, raw) in filters {
        let field = own_field(pool, me, *field_id).await?;
        let n = first + 2 * binds.len();
        let (cond, value) = if field.kind == FieldKind::Text {
            match contains_pattern(pool.backend(), raw) {
                Some(p) => (ilike(pool.backend(), "cv.value", &format!("${}", n + 1)), p),
                None => continue,
            }
        } else {
            match normalize(field.kind, &field.choices(), raw)
                .map_err(|e| AppError::BadRequest(format!("{}: {e}", field.name)))?
            {
                Some(v) => (format!("cv.value = ${}", n + 1), v),
                None => continue,
            }
        };
        sql.push_str(&format!(
            " AND EXISTS (SELECT 1 FROM spool_custom_values cv \
               WHERE cv.spool_id = s.id AND cv.field_id = ${n} AND {cond})"
        ));
        binds.push((field.id, value));
    }
    Ok((sql, binds))
}
