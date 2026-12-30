//! What orders are sent in: the shop's package sizes, each order's package
//! and weight, and the file of them Pirate Ship reads.

use super::{csv_files, products::Weight, *};
use crate::models::{NewPackage, NewParcel, Package};

/// The most package sizes a shop keeps.
const MAX_PACKAGES: i64 = 100;
/// The longest side of a package, in inches.
const MAX_SIDE: Decimal = Decimal::from_parts(999, 0, 0, false, 0);
/// The most orders one file holds, or one save packs.
const MAX_PARCELS: usize = 500;

const COLUMNS: &str = "id, name, length_in, width_in, height_in, weight_oz";

pub async fn packages(pool: &Db, me: Uuid) -> AppResult<Vec<Package>> {
    let mut all: Vec<Package> = pool
        .all(
            q(format!(
                "SELECT {COLUMNS} FROM packages WHERE owner_id = $1"
            ))
            .bind(me),
        )
        .await?;
    all.sort_by_key(|p| (p.name.to_lowercase(), p.id));
    Ok(all)
}

async fn package(pool: &Db, me: Uuid, id: Uuid) -> AppResult<Package> {
    pool.opt(
        q(format!(
            "SELECT {COLUMNS} FROM packages WHERE owner_id = $1 AND id = $2"
        ))
        .bind(me)
        .bind(id),
    )
    .await?
    .ok_or(AppError::NotFound("package"))
}

/// The package as it's saved, checked.
fn clean(p: &NewPackage) -> AppResult<Package> {
    let side = |v: Decimal| {
        let v = v.round_dp(2);
        if v <= Decimal::ZERO || v > MAX_SIDE {
            return Err(AppError::BadRequest(format!(
                "a package's side is more than 0 and at most {MAX_SIDE} inches"
            )));
        }
        Ok(v)
    };
    Ok(Package {
        id: Uuid::nil(),
        name: text(Some(&p.name), "a package's name", 100)?
            .ok_or_else(|| AppError::BadRequest("a package needs a name".into()))?,
        length_in: side(p.length_in)?,
        width_in: side(p.width_in)?,
        height_in: p.height_in.map(side).transpose()?,
        weight_oz: Weight::Empty.check(p.weight_oz)?,
    })
}

pub async fn add_package(pool: &Db, me: Uuid, input: &NewPackage) -> AppResult<Package> {
    let p = clean(input)?;
    let mut tx = pool.begin().await?;
    lock_account(&mut tx, me).await?;
    let count: i64 = tx
        .scalar(q("SELECT count(*) FROM packages WHERE owner_id = $1").bind(me))
        .await?;
    if count >= MAX_PACKAGES {
        return Err(AppError::BadRequest(format!(
            "you can keep at most {MAX_PACKAGES} packages"
        )));
    }
    let id = new_id();
    tx.run(
        q(
            "INSERT INTO packages (id, owner_id, name, length_in, width_in, height_in, weight_oz, \
             created_at) VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
        )
        .bind(id)
        .bind(me)
        .bind(p.name)
        .bind(p.length_in)
        .bind(p.width_in)
        .bind(p.height_in)
        .bind(p.weight_oz)
        .bind(now()),
    )
    .await?;
    tx.commit().await?;
    package(pool, me, id).await
}

pub async fn update_package(
    pool: &Db,
    me: Uuid,
    id: Uuid,
    input: &NewPackage,
) -> AppResult<Package> {
    let p = clean(input)?;
    pool.run(
        q(
            "UPDATE packages SET name = $3, length_in = $4, width_in = $5, height_in = $6, \
             weight_oz = $7 WHERE id = $1 AND owner_id = $2",
        )
        .bind(id)
        .bind(me)
        .bind(p.name)
        .bind(p.length_in)
        .bind(p.width_in)
        .bind(p.height_in)
        .bind(p.weight_oz),
    )
    .await?;
    package(pool, me, id).await
}

/// Orders sent in it keep their weight.
pub async fn delete_package(pool: &Db, me: Uuid, id: Uuid) -> AppResult<()> {
    let gone = pool
        .run(
            q("DELETE FROM packages WHERE id = $1 AND owner_id = $2")
                .bind(id)
                .bind(me),
        )
        .await?;
    if gone == 0 {
        return Err(AppError::NotFound("package"));
    }
    Ok(())
}

/// Saves what orders are sent in and weigh packed, all or none. Not a new
/// version of the order: nothing it's edited by changes.
pub async fn set_parcels(pool: &Db, me: Uuid, parcels: &[NewParcel]) -> AppResult<()> {
    if parcels.len() > MAX_PARCELS {
        return Err(AppError::BadRequest(format!(
            "at most {MAX_PARCELS} orders at a time"
        )));
    }
    let mut tx = pool.begin().await?;
    for p in parcels {
        write::yours(&mut tx, "orders", me, p.order_id, "order").await?;
        if let Some(id) = p.package_id {
            write::yours(&mut tx, "packages", me, id, "package").await?;
        }
        let weight = p.weight_oz.map(|w| Weight::Packed.check(w)).transpose()?;
        tx.run(
            q("UPDATE orders SET package_id = $2, weight_oz = $3 WHERE id = $1")
                .bind(p.order_id)
                .bind(p.package_id)
                .bind(weight),
        )
        .await?;
    }
    tx.commit().await?;
    Ok(())
}

/// The orders as a spreadsheet Pirate Ship reads: a row each, by number.
pub async fn pirate_ship_csv(pool: &Db, me: Uuid, ids: &[Uuid]) -> AppResult<String> {
    if ids.is_empty() || ids.len() > MAX_PARCELS {
        return Err(AppError::BadRequest(format!(
            "a file holds 1 to {MAX_PARCELS} orders"
        )));
    }
    let mut orders = read::load(pool, me, ids).await?;
    if ids.iter().any(|id| !orders.iter().any(|o| o.id == *id)) {
        return Err(AppError::NotFound("order"));
    }
    orders.sort_by_key(|o| o.number);
    let sizes: HashMap<Uuid, Package> = packages(pool, me)
        .await?
        .into_iter()
        .map(|p| (p.id, p))
        .collect();
    csv_files::pirate_ship(&orders, &sizes)
}
