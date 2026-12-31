//! The shop's tax settings and its saved tax rates.

use super::*;
use crate::models::{NewTaxRate, TaxRate, TaxRatePart, TaxSettings};

/// The most tax rates a shop keeps.
const MAX_RATES: i64 = 100;
/// The most postcode beginnings one rate covers.
const MOST_PREFIXES: usize = 50;

#[derive(sqlx::FromRow)]
struct SettingsRow {
    tax_enabled: Option<bool>,
    tax_country: Option<String>,
    tax_id_label: Option<String>,
    tax_id: Option<String>,
}

pub async fn tax_settings(pool: &Db, me: Uuid) -> AppResult<TaxSettings> {
    let row: Option<SettingsRow> = pool
        .opt(
            q("SELECT tax_enabled, tax_country, tax_id_label, tax_id \
               FROM user_settings WHERE user_id = $1")
            .bind(me),
        )
        .await?;
    Ok(row
        .map(|r| TaxSettings {
            enabled: r.tax_enabled.unwrap_or(false),
            country: r.tax_country,
            tax_id_label: r.tax_id_label,
            tax_id: r.tax_id,
        })
        .unwrap_or_default())
}

/// A country's two-letter code, in capitals, or an error.
fn country(v: Option<&str>) -> AppResult<Option<String>> {
    let Some(v) = v.map(str::trim).filter(|v| !v.is_empty()) else {
        return Ok(None);
    };
    if v.len() != 2 || !v.bytes().all(|b| b.is_ascii_alphabetic()) {
        return Err(AppError::BadRequest(
            "a country is its two-letter code, such as US or GB".into(),
        ));
    }
    Ok(Some(v.to_ascii_uppercase()))
}

pub async fn set_tax_settings(pool: &Db, me: Uuid, input: &TaxSettings) -> AppResult<TaxSettings> {
    let country = country(input.country.as_deref())?;
    let label = text(
        input.tax_id_label.as_deref(),
        "what the tax ID is called",
        40,
    )?;
    let id = text(input.tax_id.as_deref(), "the tax ID", 40)?;
    pool.run(
        q(
            "UPDATE user_settings SET tax_enabled = $2, tax_country = $3, tax_id_label = $4, \
           tax_id = $5, updated_at = $6 WHERE user_id = $1",
        )
        .bind(me)
        .bind(input.enabled)
        .bind(country)
        .bind(label)
        .bind(id)
        .bind(now()),
    )
    .await?;
    tax_settings(pool, me).await
}

#[derive(sqlx::FromRow)]
struct RateRow {
    id: Uuid,
    name: String,
    label: String,
    country: Option<String>,
    region: Option<String>,
    postal_prefixes: Option<String>,
    is_home: bool,
    prices_include: bool,
    shipping_taxed: bool,
    round_each: bool,
    checked_on: Option<NaiveDate>,
    archived_at: Option<DateTime<Utc>>,
}

#[derive(sqlx::FromRow)]
struct PartRow {
    tax_rate_id: Uuid,
    name: String,
    #[sqlx(try_from = "Dec")]
    rate: Decimal,
}

const RATE_COLUMNS: &str = "id, name, label, country, region, postal_prefixes, is_home, \
     prices_include, shipping_taxed, round_each, checked_on, archived_at";

/// The rates of `me`'s shop, or the one `only` names, with their parts.
pub(super) async fn rates(tx: &mut Tx, me: Uuid, only: Option<Uuid>) -> AppResult<Vec<TaxRate>> {
    let one = if only.is_some() { " AND id = $2" } else { "" };
    let mut query = q(format!(
        "SELECT {RATE_COLUMNS} FROM tax_rates WHERE owner_id = $1{one} \
         ORDER BY sort_order, created_at, id"
    ))
    .bind(me);
    if let Some(id) = only {
        query = query.bind(id);
    }
    let rows: Vec<RateRow> = tx.all(query).await?;
    let parts: Vec<PartRow> = tx
        .all(
            q(
                "SELECT p.tax_rate_id, p.name, p.rate FROM tax_rate_parts p \
               JOIN tax_rates r ON r.id = p.tax_rate_id WHERE r.owner_id = $1 \
               ORDER BY p.sort_order, p.id",
            )
            .bind(me),
        )
        .await?;
    let mut by_rate: HashMap<Uuid, Vec<TaxRatePart>> = HashMap::new();
    for p in parts {
        by_rate.entry(p.tax_rate_id).or_default().push(TaxRatePart {
            name: p.name,
            rate: p.rate.normalize(),
        });
    }
    Ok(rows
        .into_iter()
        .map(|r| {
            let parts = by_rate.remove(&r.id).unwrap_or_default();
            TaxRate {
                id: r.id,
                name: r.name,
                label: r.label,
                country: r.country,
                region: r.region,
                postal_prefixes: r
                    .postal_prefixes
                    .map(|p| p.split(',').map(str::to_string).collect())
                    .unwrap_or_default(),
                is_home: r.is_home,
                prices_include: r.prices_include,
                shipping_taxed: r.shipping_taxed,
                round_each: r.round_each,
                checked_on: r.checked_on,
                archived_at: r.archived_at,
                total: parts.iter().map(|p| p.rate).sum::<Decimal>().normalize(),
                parts,
            }
        })
        .collect())
}

pub async fn tax_rates(pool: &Db, me: Uuid) -> AppResult<Vec<TaxRate>> {
    let mut tx = pool.begin().await?;
    rates(&mut tx, me, None).await
}

async fn tax_rate(pool: &Db, me: Uuid, id: Uuid) -> AppResult<TaxRate> {
    let mut tx = pool.begin().await?;
    rates(&mut tx, me, Some(id))
        .await?
        .pop()
        .ok_or(AppError::NotFound("tax rate"))
}

struct CleanRate {
    name: String,
    label: String,
    country: Option<String>,
    region: Option<String>,
    postal_prefixes: Option<String>,
    parts: Vec<(String, Decimal)>,
}

fn clean_rate(input: &NewTaxRate) -> AppResult<CleanRate> {
    let name = text(Some(&input.name), "a tax rate's name", 100)?
        .ok_or_else(|| AppError::BadRequest("a tax rate needs a name".into()))?;
    let label =
        text(Some(&input.label), "what customers see a tax called", 40)?.ok_or_else(|| {
            AppError::BadRequest("say what customers see the tax called, such as VAT".into())
        })?;
    let mut prefixes: Vec<String> = Vec::new();
    for p in &input.postal_prefixes {
        let p = p.trim().to_ascii_uppercase();
        if p.is_empty() {
            continue;
        }
        if p.chars().count() > 10
            || !p
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == ' ' || c == '-')
        {
            return Err(AppError::BadRequest(format!(
                "\"{p}\" isn't the beginning of a postcode: letters, numbers, spaces and dashes, \
                 up to 10"
            )));
        }
        if !prefixes.contains(&p) {
            prefixes.push(p);
        }
    }
    if prefixes.len() > MOST_PREFIXES {
        return Err(AppError::BadRequest(format!(
            "a tax rate covers at most {MOST_PREFIXES} postcode beginnings"
        )));
    }
    let mut parts = Vec::with_capacity(input.parts.len());
    for p in &input.parts {
        let name = text(Some(&p.name), "a tax rate part's name", 40)?
            .ok_or_else(|| AppError::BadRequest("each part of a tax rate needs a name".into()))?;
        parts.push((name, p.rate.normalize()));
    }
    crate::tax::check_parts(&parts.iter().map(|p| p.1).collect::<Vec<_>>())?;
    Ok(CleanRate {
        name,
        label,
        country: country(input.country.as_deref())?,
        region: text(input.region.as_deref(), "a tax rate's region", 100)?,
        postal_prefixes: (!prefixes.is_empty()).then(|| prefixes.join(",")),
        parts,
    })
}

/// Writes a rate's parts in place of any it had, and makes it the only home
/// rate when it is one.
async fn finish_rate(tx: &mut Tx, me: Uuid, id: Uuid, r: &CleanRate, home: bool) -> AppResult<()> {
    tx.run(q("DELETE FROM tax_rate_parts WHERE tax_rate_id = $1").bind(id))
        .await?;
    for (i, (name, rate)) in r.parts.iter().enumerate() {
        tx.run(
            q(
                "INSERT INTO tax_rate_parts (id, tax_rate_id, name, rate, sort_order) \
               VALUES ($1, $2, $3, $4, $5)",
            )
            .bind(new_id())
            .bind(id)
            .bind(name)
            .bind(*rate)
            .bind(i as i32),
        )
        .await?;
    }
    if home {
        tx.run(
            q("UPDATE tax_rates SET is_home = $3 WHERE owner_id = $1 AND id <> $2 AND is_home")
                .bind(me)
                .bind(id)
                .bind(false),
        )
        .await?;
    }
    Ok(())
}

pub async fn add_tax_rate(pool: &Db, me: Uuid, input: &NewTaxRate) -> AppResult<TaxRate> {
    let r = clean_rate(input)?;
    let mut tx = pool.begin().await?;
    lock_account(&mut tx, me).await?;
    let count: i64 = tx
        .scalar(q("SELECT count(*) FROM tax_rates WHERE owner_id = $1").bind(me))
        .await?;
    if count >= MAX_RATES {
        return Err(AppError::BadRequest(format!(
            "a shop keeps at most {MAX_RATES} tax rates; delete or reuse one"
        )));
    }
    let last: i32 = tx
        .scalar(
            q("SELECT coalesce(max(sort_order), -1) FROM tax_rates WHERE owner_id = $1").bind(me),
        )
        .await?;
    let id = new_id();
    let at = now();
    tx.run(
        q(
            "INSERT INTO tax_rates (id, owner_id, name, label, country, region, postal_prefixes, \
           is_home, prices_include, shipping_taxed, round_each, checked_on, sort_order, \
           created_at, updated_at) \
           VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $14)",
        )
        .bind(id)
        .bind(me)
        .bind(&r.name)
        .bind(&r.label)
        .bind(&r.country)
        .bind(&r.region)
        .bind(&r.postal_prefixes)
        .bind(input.is_home)
        .bind(input.prices_include)
        .bind(input.shipping_taxed)
        .bind(input.round_each)
        .bind(input.checked_on.unwrap_or_else(|| at.date_naive()))
        .bind(last + 1)
        .bind(at),
    )
    .await?;
    finish_rate(&mut tx, me, id, &r, input.is_home).await?;
    tx.commit().await?;
    tax_rate(pool, me, id).await
}

pub async fn update_tax_rate(
    pool: &Db,
    me: Uuid,
    id: Uuid,
    input: &NewTaxRate,
) -> AppResult<TaxRate> {
    let r = clean_rate(input)?;
    let mut tx = pool.begin().await?;
    let changed = tx
        .run(
            q(
                "UPDATE tax_rates SET name = $3, label = $4, country = $5, region = $6, \
               postal_prefixes = $7, is_home = $8, prices_include = $9, shipping_taxed = $10, \
               round_each = $11, checked_on = coalesce($12, checked_on), updated_at = $13 \
               WHERE owner_id = $1 AND id = $2",
            )
            .bind(me)
            .bind(id)
            .bind(&r.name)
            .bind(&r.label)
            .bind(&r.country)
            .bind(&r.region)
            .bind(&r.postal_prefixes)
            .bind(input.is_home)
            .bind(input.prices_include)
            .bind(input.shipping_taxed)
            .bind(input.round_each)
            .bind(input.checked_on)
            .bind(now()),
        )
        .await?;
    if changed == 0 {
        return Err(AppError::NotFound("tax rate"));
    }
    finish_rate(&mut tx, me, id, &r, input.is_home).await?;
    tx.commit().await?;
    tax_rate(pool, me, id).await
}

/// Archives a rate, so new orders don't offer it, or brings it back. An
/// archived rate is no longer the home rate.
pub async fn set_tax_rate_archived(
    pool: &Db,
    me: Uuid,
    id: Uuid,
    archived: bool,
) -> AppResult<TaxRate> {
    let at = now();
    let query = if archived {
        q(
            "UPDATE tax_rates SET archived_at = $3, is_home = $4, updated_at = $3 \
           WHERE owner_id = $1 AND id = $2",
        )
        .bind(me)
        .bind(id)
        .bind(at)
        .bind(false)
    } else {
        q("UPDATE tax_rates SET archived_at = NULL, updated_at = $3 \
           WHERE owner_id = $1 AND id = $2")
        .bind(me)
        .bind(id)
        .bind(at)
    };
    let changed = pool.run(query).await?;
    if changed == 0 {
        return Err(AppError::NotFound("tax rate"));
    }
    tax_rate(pool, me, id).await
}

/// Deletes a rate no order has used; one that has is archived instead.
pub async fn delete_tax_rate(pool: &Db, me: Uuid, id: Uuid) -> AppResult<()> {
    let mut tx = pool.begin().await?;
    let mine: i64 = tx
        .scalar(
            q("SELECT count(*) FROM tax_rates WHERE owner_id = $1 AND id = $2")
                .bind(me)
                .bind(id),
        )
        .await?;
    if mine == 0 {
        return Err(AppError::NotFound("tax rate"));
    }
    let used: i64 = tx
        .scalar(q("SELECT count(*) FROM order_tax WHERE tax_rate_id = $1").bind(id))
        .await?;
    if used > 0 {
        return Err(AppError::Conflict(
            "Orders have used this tax rate, so it can't be deleted. Archive it instead.".into(),
        ));
    }
    tx.run(q("DELETE FROM tax_rate_parts WHERE tax_rate_id = $1").bind(id))
        .await?;
    tx.run(q("DELETE FROM tax_rates WHERE id = $1").bind(id))
        .await?;
    tx.commit().await?;
    Ok(())
}
