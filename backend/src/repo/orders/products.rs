//! What the shop sells: products, their options and quantity prices.

use super::write::{MAX_PLATES, currency, default_currency, yours};
use super::*;
use crate::models::{NewProduct, NewProductOption, Product, ProductOption, QuantityPrice};
use rust_decimal::prelude::ToPrimitive;

/// The most options one product has.
const MAX_OPTIONS: usize = 100;
/// The most quantity prices one option has.
const MAX_BREAKS: usize = 20;
/// The most pieces from a plate.
const MAX_PIECES: i32 = 1000;
/// The most minutes one piece takes: a week and a half of days and nights.
const MAX_MINUTES: i32 = 15_000;

/// What a weight is of, for checking it.
pub(super) enum Weight {
    /// One piece of a product.
    Piece,
    /// A package with nothing in it, which may round to nothing.
    Empty,
    /// An order in its package.
    Packed,
}

impl Weight {
    /// The weight in ounces to the hundredth, or an error.
    pub(super) fn check(&self, oz: Decimal) -> AppResult<Decimal> {
        /// A thousand pounds.
        const MAX: Decimal = Decimal::from_parts(16_000, 0, 0, false, 0);
        let oz = oz.round_dp(2);
        let (what, least) = match self {
            Self::Piece => ("a piece", "more than 0"),
            Self::Empty => ("an empty package", "0"),
            Self::Packed => ("a packed order", "more than 0"),
        };
        let low = match self {
            Self::Empty => oz < Decimal::ZERO,
            _ => oz <= Decimal::ZERO,
        };
        if low || oz > MAX {
            return Err(AppError::BadRequest(format!(
                "{what} weighs {least} to {MAX} ounces"
            )));
        }
        Ok(oz)
    }
}

#[derive(sqlx::FromRow)]
struct ProductRow {
    id: Uuid,
    name: String,
    model_id: Option<Uuid>,
    model_name: Option<String>,
    plates: i32,
    pieces_per_plate: i32,
    currency: String,
    #[sqlx(try_from = "OptDec")]
    packaging: Option<Decimal>,
    #[sqlx(try_from = "OptDec")]
    labor_minutes: Option<Decimal>,
    #[sqlx(try_from = "OptDec")]
    weight_oz: Option<Decimal>,
    notes: Option<String>,
    version: i32,
    archived_at: Option<DateTime<Utc>>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
    order_count: i64,
}

#[derive(sqlx::FromRow)]
struct OptionRow {
    id: Uuid,
    product_id: Uuid,
    name: Option<String>,
    sku: Option<String>,
    filament_id: Option<Uuid>,
    brand_name: Option<String>,
    material_code: Option<String>,
    color_name: Option<String>,
    color_hex: Option<String>,
    #[sqlx(try_from = "Dec")]
    price: Decimal,
    stock: Option<Dec>,
}

#[derive(sqlx::FromRow)]
struct PriceRow {
    option_id: Uuid,
    from_quantity: i32,
    #[sqlx(try_from = "Dec")]
    price: Decimal,
}

/// The products of `me`'s shop by name, or the one `only` names, with their
/// options.
async fn read(tx: &mut Tx, me: Uuid, only: Option<Uuid>) -> AppResult<Vec<Product>> {
    let one = if only.is_some() { " AND p.id = $2" } else { "" };
    let ask = |sql: String| {
        let query = q(sql).bind(me);
        match only {
            Some(id) => query.bind(id),
            None => query,
        }
    };
    let rows: Vec<ProductRow> = tx
        .all(ask(format!(
            "SELECT p.id, p.name, p.model_id, md.name AS model_name, p.plates, \
             p.pieces_per_plate, p.currency, p.packaging, p.labor_minutes, p.weight_oz, p.notes, p.version, p.archived_at, p.created_at, \
             p.updated_at, \
             (SELECT count(DISTINCT i.order_id) FROM order_items i \
              JOIN product_options o ON o.id = i.product_option_id \
              WHERE o.product_id = p.id) AS order_count \
             FROM products p LEFT JOIN models md ON md.id = p.model_id \
             WHERE p.owner_id = $1{one} ORDER BY lower(p.name), p.id"
        )))
        .await?;
    let options: Vec<OptionRow> = tx
        .all(ask(format!(
            "SELECT o.id, o.product_id, o.name, o.sku, o.filament_id, b.name AS brand_name, \
             m.code AS material_code, f.color_name, f.color_hex, \
             o.price, (SELECT sum(s.pieces) FROM product_stock s WHERE s.option_id = o.id) AS stock \
             FROM product_options o JOIN products p ON p.id = o.product_id \
             LEFT JOIN filaments f ON f.id = o.filament_id LEFT JOIN brands b ON b.id = f.brand_id \
             LEFT JOIN materials m ON m.id = f.material_id \
             WHERE p.owner_id = $1{one} ORDER BY o.sort_order, o.id"
        )))
        .await?;
    let prices: Vec<PriceRow> = tx
        .all(ask(format!(
            "SELECT b.option_id, b.from_quantity, b.price FROM product_prices b \
             JOIN product_options o ON o.id = b.option_id JOIN products p ON p.id = o.product_id \
             WHERE p.owner_id = $1{one} ORDER BY b.from_quantity"
        )))
        .await?;
    let mut breaks: HashMap<Uuid, Vec<QuantityPrice>> = HashMap::new();
    for b in prices {
        breaks.entry(b.option_id).or_default().push(QuantityPrice {
            from: b.from_quantity,
            price: b.price,
        });
    }
    let mut by_product: HashMap<Uuid, Vec<ProductOption>> = HashMap::new();
    for o in options {
        by_product
            .entry(o.product_id)
            .or_default()
            .push(ProductOption {
                quantity_prices: breaks.remove(&o.id).unwrap_or_default(),
                id: o.id,
                name: o.name,
                sku: o.sku,
                filament_id: o.filament_id,
                filament_name: match (o.brand_name, o.material_code, o.color_name) {
                    (Some(b), Some(m), Some(c)) => Some(format!("{b} {m} {c}")),
                    _ => None,
                },
                color_hex: o.color_hex,
                price: o.price,
                stock: o.stock.and_then(|n| n.0.to_i32()).unwrap_or(0),
            });
    }
    Ok(rows
        .into_iter()
        .map(|p| Product {
            options: by_product.remove(&p.id).unwrap_or_default(),
            id: p.id,
            name: p.name,
            model_id: p.model_id,
            model_name: p.model_name,
            plates: p.plates,
            pieces_per_plate: p.pieces_per_plate,
            currency: p.currency.trim().to_string(),
            packaging: p.packaging,
            labor_minutes: p.labor_minutes,
            weight_oz: p.weight_oz,
            notes: p.notes,
            archived_at: p.archived_at,
            created_at: p.created_at,
            updated_at: p.updated_at,
            version: p.version,
            order_count: p.order_count,
        })
        .collect())
}

/// The shop's products by name, archived ones too.
pub async fn products(pool: &Db, me: Uuid) -> AppResult<Vec<Product>> {
    let mut tx = pool.begin().await?;
    read(&mut tx, me, None).await
}

pub async fn product(pool: &Db, me: Uuid, id: Uuid) -> AppResult<Product> {
    let mut tx = pool.begin().await?;
    read(&mut tx, me, Some(id))
        .await?
        .pop()
        .ok_or(AppError::NotFound("product"))
}

struct CleanOption {
    id: Option<Uuid>,
    name: Option<String>,
    sku: Option<String>,
    filament_id: Option<Uuid>,
    price: Decimal,
    breaks: Vec<QuantityPrice>,
}

/// A SKU as it's told apart from the shop's others.
fn sku_key(sku: &str) -> String {
    sku.to_lowercase()
}

fn clean_option(o: &NewProductOption) -> AppResult<CleanOption> {
    let mut breaks = Vec::with_capacity(o.quantity_prices.len());
    for b in &o.quantity_prices {
        if !(2..=MAX_QUANTITY).contains(&b.from) {
            return Err(AppError::BadRequest(format!(
                "a quantity price starts at 2 to {MAX_QUANTITY} pieces"
            )));
        }
        breaks.push(QuantityPrice {
            from: b.from,
            price: money(b.price, "a quantity price")?,
        });
    }
    breaks.sort_by_key(|b| b.from);
    if breaks.windows(2).any(|w| w[0].from == w[1].from) {
        return Err(AppError::BadRequest(
            "an option has two prices for the same quantity".into(),
        ));
    }
    if breaks.len() > MAX_BREAKS {
        return Err(AppError::BadRequest(format!(
            "an option has at most {MAX_BREAKS} quantity prices"
        )));
    }
    Ok(CleanOption {
        id: o.id,
        name: text(o.name.as_deref(), "an option's name", 100)?,
        sku: text(o.sku.as_deref(), "a SKU", 100)?,
        filament_id: o.filament_id,
        price: money(o.price, "a price")?,
        breaks,
    })
}

fn clean_options(input: &NewProduct) -> AppResult<Vec<CleanOption>> {
    if input.options.is_empty() || input.options.len() > MAX_OPTIONS {
        return Err(AppError::BadRequest(format!(
            "a product has 1 to {MAX_OPTIONS} options"
        )));
    }
    let options: Vec<CleanOption> = input
        .options
        .iter()
        .map(clean_option)
        .collect::<AppResult<_>>()?;
    let (mut names, mut skus, mut ids) = (HashSet::new(), HashSet::new(), HashSet::new());
    for o in &options {
        match &o.name {
            None if options.len() > 1 => {
                return Err(AppError::BadRequest(
                    "each option needs a name, such as its color".into(),
                ));
            }
            Some(n) if !names.insert(n.to_lowercase()) => {
                return Err(AppError::BadRequest(format!(
                    "two options are called \"{n}\""
                )));
            }
            _ => {}
        }
        if let Some(s) = &o.sku
            && !skus.insert(sku_key(s))
        {
            return Err(AppError::BadRequest(format!(
                "two options have the SKU {s}"
            )));
        }
        if let Some(id) = o.id
            && !ids.insert(id)
        {
            return Err(AppError::BadRequest("an option is there twice".into()));
        }
    }
    Ok(options)
}

/// Another product's option with one of these SKUs: the SKU and the
/// product's name.
async fn sku_taken(
    tx: &mut Tx,
    me: Uuid,
    product: Uuid,
    options: &[CleanOption],
) -> AppResult<Option<(String, String)>> {
    let keys: Vec<String> = options
        .iter()
        .filter_map(|o| o.sku.as_deref().map(sku_key))
        .collect();
    if keys.is_empty() {
        return Ok(None);
    }
    let query = q(format!(
        "SELECT o.sku, p.name FROM product_options o JOIN products p ON p.id = o.product_id \
         WHERE o.owner_id = $1 AND o.product_id <> $2 AND o.sku_key IN ({}) \
         ORDER BY o.sku_key LIMIT 1",
        marks(3, keys.len())
    ))
    .bind(me)
    .bind(product);
    Ok(tx
        .opt(keys.into_iter().fold(query, |query, k| query.bind(k)))
        .await?)
}

/// Adds a product, or changes the one `id` names.
pub async fn save_product(
    pool: &Db,
    me: Uuid,
    id: Option<Uuid>,
    input: &NewProduct,
) -> AppResult<Product> {
    let name = text(Some(&input.name), "a product's name", 200)?
        .ok_or_else(|| AppError::BadRequest("a product needs a name".into()))?;
    let notes = text(input.notes.as_deref(), "notes", 5000)?;
    if !(1..=MAX_PLATES).contains(&input.plates) {
        return Err(AppError::BadRequest(format!(
            "a piece is printed on 1 to {MAX_PLATES} plates"
        )));
    }
    if !(1..=MAX_PIECES).contains(&input.pieces_per_plate) {
        return Err(AppError::BadRequest(format!(
            "a plate makes 1 to {MAX_PIECES} pieces"
        )));
    }
    if input.plates > 1 && input.pieces_per_plate > 1 {
        return Err(AppError::BadRequest(
            "a piece printed on several plates can't also be one of several on a plate".into(),
        ));
    }
    let packaging = input
        .packaging
        .map(|p| money(p, "packing a piece"))
        .transpose()?;
    let weight_oz = input
        .weight_oz
        .map(|w| Weight::Piece.check(w))
        .transpose()?;
    let labor_minutes = input.labor_minutes.map(|m| m.round_dp(2));
    if labor_minutes.is_some_and(|m| m < Decimal::ZERO || m > Decimal::from(MAX_MINUTES)) {
        return Err(AppError::BadRequest(format!(
            "a piece takes 0 to {MAX_MINUTES} minutes of your time"
        )));
    }
    let options = clean_options(input)?;
    let mut tx = pool.begin().await?;
    // One save at a time in a shop, so two can't take the same SKU.
    lock_account(&mut tx, me).await?;
    if let Some(id) = id {
        let version: Option<i32> = tx
            .scalar_opt(
                q("SELECT version FROM products WHERE id = $1 AND owner_id = $2")
                    .bind(id)
                    .bind(me),
            )
            .await?;
        let version = version.ok_or(AppError::NotFound("product"))?;
        if input.version.is_some_and(|v| v != version) {
            return Err(AppError::Conflict(
                "This product changed after you opened it. Reload it to see the changes, \
                 then make yours again."
                    .into(),
            ));
        }
    }
    if let Some(m) = input.model_id {
        yours(&mut tx, "models", me, m, "model").await?;
    }
    for f in options.iter().filter_map(|o| o.filament_id) {
        yours(&mut tx, "filaments", me, f, "filament").await?;
    }
    let money_in = match input.currency.as_deref().filter(|c| !c.trim().is_empty()) {
        Some(c) => Some(currency(c)?),
        None if id.is_none() => Some(default_currency(&mut tx, me).await?),
        None => None,
    };
    let at = now();
    let product_id = match id {
        Some(id) => {
            tx.run(
                q(
                    "UPDATE products SET name = $2, model_id = $3, plates = $4, \
                   pieces_per_plate = $5, currency = coalesce($6, currency), notes = $7, \
                   version = version + 1, updated_at = $8, packaging = $9, \
                   labor_minutes = $10, weight_oz = $11 WHERE id = $1",
                )
                .bind(id)
                .bind(name)
                .bind(input.model_id)
                .bind(input.plates)
                .bind(input.pieces_per_plate)
                .bind(money_in)
                .bind(notes)
                .bind(at)
                .bind(packaging)
                .bind(labor_minutes)
                .bind(weight_oz),
            )
            .await?;
            id
        }
        None => {
            let id = new_id();
            tx.run(
                q(
                    "INSERT INTO products (id, owner_id, name, model_id, plates, \
                   pieces_per_plate, currency, notes, version, created_at, updated_at, packaging, \
                   labor_minutes, weight_oz) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, 1, $9, $9, $10, $11, $12)",
                )
                .bind(id)
                .bind(me)
                .bind(name)
                .bind(input.model_id)
                .bind(input.plates)
                .bind(input.pieces_per_plate)
                .bind(money_in)
                .bind(notes)
                .bind(at)
                .bind(packaging)
                .bind(labor_minutes)
                .bind(weight_oz),
            )
            .await?;
            id
        }
    };
    if let Some((sku, other)) = sku_taken(&mut tx, me, product_id, &options).await? {
        return Err(AppError::Conflict(format!(
            "{sku} is already the SKU of {other}. A SKU is used once in a shop."
        )));
    }
    write_options(&mut tx, me, product_id, options).await?;
    tx.commit().await?;
    product(pool, me, product_id).await
}

/// Writes a product's options in place of the ones it had. One sent with its
/// id keeps it.
async fn write_options(
    tx: &mut Tx,
    me: Uuid,
    product_id: Uuid,
    options: Vec<CleanOption>,
) -> AppResult<()> {
    let had: Vec<(Uuid,)> = tx
        .all(q("SELECT id FROM product_options WHERE product_id = $1").bind(product_id))
        .await?;
    let had: HashSet<Uuid> = had.into_iter().map(|(id,)| id).collect();
    let kept: HashSet<Uuid> = options.iter().filter_map(|o| o.id).collect();
    if !kept.is_subset(&had) {
        return Err(AppError::BadRequest("no such option".into()));
    }
    for id in &had {
        if !kept.contains(id) {
            let stock: Option<Dec> = tx
                .scalar(q("SELECT sum(pieces) FROM product_stock WHERE option_id = $1").bind(*id))
                .await?;
            if stock.is_some_and(|n| n.0 > Decimal::ZERO) {
                return Err(AppError::Conflict(
                    "An option with pieces in stock can't be removed. Set its stock to 0 first."
                        .into(),
                ));
            }
            tx.run(q("DELETE FROM product_options WHERE id = $1").bind(*id))
                .await?;
        }
        tx.run(q("DELETE FROM product_prices WHERE option_id = $1").bind(*id))
            .await?;
    }
    // Two options can trade SKUs, so all let go of theirs first.
    tx.run(q("UPDATE product_options SET sku_key = NULL WHERE product_id = $1").bind(product_id))
        .await?;
    for (i, o) in options.into_iter().enumerate() {
        let key = o.sku.as_deref().map(sku_key);
        let id = o.id.unwrap_or_else(new_id);
        let sql = if o.id.is_some() {
            "UPDATE product_options SET sort_order = $4, name = $5, sku = $6, sku_key = $7, \
             filament_id = $8, price = $9 WHERE id = $1 AND owner_id = $2 AND product_id = $3"
        } else {
            "INSERT INTO product_options (id, owner_id, product_id, sort_order, name, sku, \
             sku_key, filament_id, price) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)"
        };
        tx.run(
            q(sql)
                .bind(id)
                .bind(me)
                .bind(product_id)
                .bind(i as i32)
                .bind(o.name)
                .bind(o.sku)
                .bind(key)
                .bind(o.filament_id)
                .bind(o.price),
        )
        .await?;
        for b in o.breaks {
            tx.run(
                q(
                    "INSERT INTO product_prices (option_id, from_quantity, price) \
                   VALUES ($1, $2, $3)",
                )
                .bind(id)
                .bind(b.from)
                .bind(b.price),
            )
            .await?;
        }
    }
    Ok(())
}

/// Archives a product, leaving it out of the lists and pickers, or brings
/// it back.
pub async fn set_product_archived(
    pool: &Db,
    me: Uuid,
    id: Uuid,
    archived: bool,
) -> AppResult<Product> {
    let n = pool
        .run(
            q(
                "UPDATE products SET version = version + 1, updated_at = $4, \
               archived_at = CASE WHEN $3 THEN coalesce(archived_at, $4) END \
               WHERE id = $1 AND owner_id = $2",
            )
            .bind(id)
            .bind(me)
            .bind(archived)
            .bind(now()),
        )
        .await?;
    if n == 0 {
        return Err(AppError::NotFound("product"));
    }
    product(pool, me, id).await
}

/// Only a product no order has: one that was sold is archived instead.
pub async fn delete_product(pool: &Db, me: Uuid, id: Uuid) -> AppResult<()> {
    let mut tx = pool.begin().await?;
    let used: i64 = tx
        .scalar(
            q("SELECT count(*) FROM order_items i JOIN product_options o \
               ON o.id = i.product_option_id WHERE o.product_id = $1 AND o.owner_id = $2")
            .bind(id)
            .bind(me),
        )
        .await?;
    if used > 0 {
        return Err(AppError::Conflict(
            "Orders have this product, so it can't be deleted. Archive it instead.".into(),
        ));
    }
    let n = tx
        .run(
            q("DELETE FROM products WHERE id = $1 AND owner_id = $2")
                .bind(id)
                .bind(me),
        )
        .await?;
    if n == 0 {
        return Err(AppError::NotFound("product"));
    }
    tx.commit().await?;
    Ok(())
}

/// The product option an item sold elsewhere is, and how it's printed.
#[derive(sqlx::FromRow)]
pub struct SoldAs {
    pub option_id: Uuid,
    pub sku: Option<String>,
    pub filament_id: Option<Uuid>,
    pub model_id: Option<Uuid>,
    pub plates: i32,
}

/// What an item sold elsewhere is here: the option remembered for its
/// listing, since someone picked that, else the one with its SKU.
pub async fn sold_as(
    pool: &Db,
    me: Uuid,
    source_item: Option<&str>,
    sku: Option<&str>,
) -> AppResult<Option<SoldAs>> {
    let find = |by: &str, value: String| {
        q(format!(
            "SELECT o.id AS option_id, o.sku, o.filament_id, p.model_id, p.plates \
             FROM product_options o JOIN products p ON p.id = o.product_id \
             WHERE o.owner_id = $1 AND {by}"
        ))
        .bind(me)
        .bind(value)
    };
    if let Some(s) = source_item {
        let remembered = "o.id = (SELECT s.option_id FROM product_sources s \
                          WHERE s.owner_id = $1 AND s.source_item = $2)";
        if let Some(found) = pool.opt(find(remembered, s.to_string())).await? {
            return Ok(Some(found));
        }
    }
    match sku {
        Some(s) => Ok(pool.opt(find("o.sku_key = $2", sku_key(s))).await?),
        None => Ok(None),
    }
}

/// Keeps a saved item's product for the next orders of its listing, or
/// forgets it when `on` is false.
pub(super) async fn remember(tx: &mut Tx, me: Uuid, item: Uuid, on: bool) -> AppResult<()> {
    let (source, option): (Option<String>, Option<Uuid>) = tx
        .one(q("SELECT source_item, product_option_id FROM order_items WHERE id = $1").bind(item))
        .await?;
    let Some(source) = source else {
        return Err(AppError::BadRequest(
            "this item doesn't say which listing it was, so its product can't be remembered".into(),
        ));
    };
    if on && option.is_none() {
        return Err(AppError::BadRequest(
            "pick the item's product before remembering it".into(),
        ));
    }
    tx.run(
        q("DELETE FROM product_sources WHERE owner_id = $1 AND source_item = $2")
            .bind(me)
            .bind(source.clone()),
    )
    .await?;
    if on {
        tx.run(
            q(
                "INSERT INTO product_sources (owner_id, source_item, option_id) \
               VALUES ($1, $2, $3)",
            )
            .bind(me)
            .bind(source)
            .bind(option),
        )
        .await?;
    }
    Ok(())
}
