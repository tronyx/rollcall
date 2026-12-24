use crate::{
    db::{Db, Tx, insert_ignore, new_id, now, q, upsert},
    error::{AppError, AppResult},
    materials,
    models::{
        Brand, KnownSpool, Location, LocationKind, LocationShare, Material, NewLocation,
        NewLocations, NewReusableSpool, ReusableSpool, ShareLocation,
    },
};
use uuid::Uuid;

pub async fn list_brands(pool: &Db) -> AppResult<Vec<Brand>> {
    Ok(pool
        .all(q(
            "SELECT id, name, website FROM brands ORDER BY lower(name)",
        ))
        .await?)
}

/// The brands of the spools you can see: your own, empty and archived ones
/// too, and the ones in locations shared with you. Driven from those spools,
/// so the work grows with what you can see, not with every account's
/// filaments.
pub async fn brands_in_use(pool: &Db, me: Uuid) -> AppResult<Vec<Brand>> {
    let seen = super::spool_visible("s.owner_id", "s.location_id", "$1");
    Ok(pool
        .all(
            q(format!(
                "SELECT b.id, b.name, b.website FROM brands b \
                 WHERE b.id IN (SELECT f.brand_id FROM spools s \
                                JOIN filaments f ON f.id = s.filament_id WHERE {seen}) \
                 ORDER BY lower(b.name)"
            ))
            .bind(me),
        )
        .await?)
}

/// Finds a brand by case-insensitive name, creating it if needed.
pub async fn upsert_brand(tx: &mut Tx, name: &str) -> AppResult<Uuid> {
    let name = name.trim();
    if name.is_empty() {
        return Err(AppError::BadRequest("brand_name is required".into()));
    }
    let sql = insert_ignore(
        tx.backend(),
        "INSERT INTO brands (id, name, created_at, updated_at) VALUES ($1, $2, $3, $3)",
    );
    tx.run(q(sql).bind(new_id()).bind(name).bind(now())).await?;
    Ok(tx
        .scalar(q("SELECT id FROM brands WHERE lower(name) = lower($1)").bind(name))
        .await?)
}

pub(crate) const MATERIAL_SELECT: &str = "SELECT id, code, display_name, family, \
    density_g_cm3, default_drying_temp_c, default_drying_time_min, is_abrasive, \
    default_nozzle_temp_min_c, default_nozzle_temp_max_c, default_bed_temp_min_c, \
    default_bed_temp_max_c, dry_after_days, \
    (SELECT count(*) FROM filaments f WHERE f.material_id = materials.id) AS filament_count \
    FROM materials";

pub async fn list_materials(pool: &Db) -> AppResult<Vec<Material>> {
    Ok(pool
        .all(q(format!("{MATERIAL_SELECT} ORDER BY family, code")))
        .await?)
}

/// Every material's code, for reading a page or a file against the list.
pub async fn material_codes(pool: &Db) -> AppResult<Vec<String>> {
    Ok(pool
        .column(q("SELECT code FROM materials ORDER BY family, code"))
        .await?)
}

async fn get_material(pool: &Db, id: Uuid) -> AppResult<Material> {
    pool.opt(q(format!("{MATERIAL_SELECT} WHERE id = $1")).bind(id))
        .await?
        .ok_or(AppError::NotFound("material"))
}

/// A material code as it is stored, or why it can't be one.
fn material_code(input: &str) -> AppResult<String> {
    materials::normalize_code(input).ok_or_else(|| {
        AppError::BadRequest(format!(
            "'{}' can't be a material code: use up to {} letters, digits, + and -, like PETG-CF",
            input.trim(),
            materials::MAX_CODE_LEN
        ))
    })
}

/// A family as it is stored: written like a code.
fn material_family(input: &str) -> AppResult<String> {
    materials::normalize_code(input).ok_or_else(|| {
        AppError::BadRequest(format!(
            "'{}' can't be a material family: use letters, digits, + and -, like PETG",
            input.trim()
        ))
    })
}

/// A minimum temperature isn't above its maximum. The database checks the
/// rest of a material's numbers.
fn check_ranges(
    nozzle: (Option<i16>, Option<i16>),
    bed: (Option<i16>, Option<i16>),
) -> AppResult<()> {
    let ordered = |(min, max): (Option<i16>, Option<i16>)| min.zip(max).is_none_or(|(a, b)| a <= b);
    if !ordered(nozzle) || !ordered(bed) {
        return Err(AppError::BadRequest(
            "a minimum temperature is above its maximum".into(),
        ));
    }
    Ok(())
}

/// Adds a material (admins only, checked by the route). What `m` leaves
/// out comes from its code, as for one added by being used.
pub async fn create_material(pool: &Db, m: &crate::models::NewMaterial) -> AppResult<Material> {
    let code = material_code(&m.code)?;
    let family = m
        .family
        .as_deref()
        .filter(|f| !f.trim().is_empty())
        .map(material_family)
        .transpose()?;
    let name = m.display_name.as_deref().map(str::trim).unwrap_or_default();
    if name.chars().count() > 200 {
        return Err(AppError::BadRequest("the name is too long".into()));
    }
    check_ranges(
        (m.default_nozzle_temp_min_c, m.default_nozzle_temp_max_c),
        (m.default_bed_temp_min_c, m.default_bed_temp_max_c),
    )?;
    let mut tx = pool.begin().await?;
    let taken: Option<Uuid> = tx
        .scalar_opt(q("SELECT id FROM materials WHERE code = $1").bind(&code))
        .await?;
    if taken.is_some() {
        return Err(AppError::Conflict(format!(
            "There's already a material with the code {code}."
        )));
    }
    let mut new = start_material(&mut tx, &code, family).await?;
    if !name.is_empty() {
        new.display_name = name.to_string();
    }
    // What was sent wins over what the code suggests.
    new.density_g_cm3 = m.density_g_cm3.or(new.density_g_cm3);
    new.is_abrasive = m.is_abrasive.unwrap_or(new.is_abrasive);
    if m.default_drying_temp_c.is_some() || m.default_drying_time_min.is_some() {
        new.default_drying_temp_c = m.default_drying_temp_c;
        new.default_drying_time_min = m.default_drying_time_min;
    }
    if m.default_nozzle_temp_min_c.is_some() || m.default_nozzle_temp_max_c.is_some() {
        new.default_nozzle_temp_min_c = m.default_nozzle_temp_min_c;
        new.default_nozzle_temp_max_c = m.default_nozzle_temp_max_c;
    }
    if m.default_bed_temp_min_c.is_some() || m.default_bed_temp_max_c.is_some() {
        new.default_bed_temp_min_c = m.default_bed_temp_min_c;
        new.default_bed_temp_max_c = m.default_bed_temp_max_c;
    }
    new.dry_after_days = m.dry_after_days.or(new.dry_after_days);
    insert_material(&mut tx, &new, false).await?;
    tx.commit().await?;
    get_material(pool, new.id).await
}

/// A new material for `code`, not saved yet: named after its code, in the
/// family given or the one its code suggests, and with the defaults of the
/// material that family is named after (a new PLA-WOOD starts from PLA's).
async fn start_material(tx: &mut Tx, code: &str, family: Option<String>) -> AppResult<Material> {
    let family = family.unwrap_or_else(|| materials::guess_family(code));
    let like: Option<Material> = tx
        .opt(q(format!("{MATERIAL_SELECT} WHERE code = $1")).bind(&family))
        .await?;
    let abrasive = materials::guess_abrasive(code);
    Ok(match like {
        Some(like) => Material {
            id: new_id(),
            code: code.to_string(),
            display_name: code.to_string(),
            family,
            is_abrasive: abrasive || like.is_abrasive,
            filament_count: 0,
            ..like
        },
        None => Material {
            id: new_id(),
            code: code.to_string(),
            display_name: code.to_string(),
            density_g_cm3: materials::typical_density(&family),
            family,
            default_drying_temp_c: None,
            default_drying_time_min: None,
            is_abrasive: abrasive,
            default_nozzle_temp_min_c: None,
            default_nozzle_temp_max_c: None,
            default_bed_temp_min_c: None,
            default_bed_temp_max_c: None,
            dry_after_days: None,
            filament_count: 0,
        },
    })
}

/// Saves a new material. With `or_keep`, another request having just added
/// the same code is fine.
async fn insert_material(tx: &mut Tx, m: &Material, or_keep: bool) -> AppResult<()> {
    let insert = "INSERT INTO materials (id, code, display_name, family, density_g_cm3, \
         default_drying_temp_c, default_drying_time_min, is_abrasive, \
         default_nozzle_temp_min_c, default_nozzle_temp_max_c, default_bed_temp_min_c, \
         default_bed_temp_max_c, dry_after_days, created_at, updated_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $14)";
    // "Or keep" is for a material made on first use, where someone else may
    // have just made the same one. A material an admin types in is a plain
    // insert: MySQL and MariaDB turn a failed CHECK into a warning under
    // INSERT IGNORE and skip the row, so a bad value would look like success.
    let sql = if or_keep {
        insert_ignore(tx.backend(), insert)
    } else {
        insert.to_string()
    };
    tx.run(
        q(sql)
            .bind(m.id)
            .bind(&m.code)
            .bind(&m.display_name)
            .bind(&m.family)
            .bind(m.density_g_cm3)
            .bind(m.default_drying_temp_c)
            .bind(m.default_drying_time_min)
            .bind(m.is_abrasive)
            .bind(m.default_nozzle_temp_min_c)
            .bind(m.default_nozzle_temp_max_c)
            .bind(m.default_bed_temp_min_c)
            .bind(m.default_bed_temp_max_c)
            .bind(m.dry_after_days)
            .bind(now()),
    )
    .await?;
    Ok(())
}

/// Changes a material's name and defaults, and its code or family when
/// they're sent (admins only, checked by the route).
pub async fn update_material(
    pool: &Db,
    id: Uuid,
    d: &crate::models::MaterialDefaults,
) -> AppResult<Material> {
    let name = d.display_name.trim();
    if name.is_empty() {
        return Err(AppError::BadRequest("the name can't be empty".into()));
    }
    if name.chars().count() > 200 {
        return Err(AppError::BadRequest("the name is too long".into()));
    }
    check_ranges(
        (d.default_nozzle_temp_min_c, d.default_nozzle_temp_max_c),
        (d.default_bed_temp_min_c, d.default_bed_temp_max_c),
    )?;
    let current = get_material(pool, id).await?;
    let code = match d.code.as_deref() {
        Some(code) => material_code(code)?,
        None => current.code,
    };
    let family = match d.family.as_deref() {
        Some(family) => material_family(family)?,
        None => current.family,
    };
    let taken: Option<Uuid> = pool
        .scalar_opt(
            q("SELECT id FROM materials WHERE code = $1 AND id <> $2")
                .bind(&code)
                .bind(id),
        )
        .await?;
    if taken.is_some() {
        return Err(AppError::Conflict(format!(
            "There's already a material with the code {code}."
        )));
    }
    let n = pool
        .run(
            q(r#"
        UPDATE materials SET display_name = $2, density_g_cm3 = $3,
            default_drying_temp_c = $4, default_drying_time_min = $5, is_abrasive = $6,
            default_nozzle_temp_min_c = $7, default_nozzle_temp_max_c = $8,
            default_bed_temp_min_c = $9, default_bed_temp_max_c = $10,
            dry_after_days = $11, updated_at = $12, code = $13, family = $14
        WHERE id = $1
        "#)
            .bind(id)
            .bind(name)
            .bind(d.density_g_cm3)
            .bind(d.default_drying_temp_c)
            .bind(d.default_drying_time_min)
            .bind(d.is_abrasive)
            .bind(d.default_nozzle_temp_min_c)
            .bind(d.default_nozzle_temp_max_c)
            .bind(d.default_bed_temp_min_c)
            .bind(d.default_bed_temp_max_c)
            .bind(d.dry_after_days)
            .bind(now())
            .bind(&code)
            .bind(&family),
        )
        .await?;
    if n == 0 {
        return Err(AppError::NotFound("material"));
    }
    get_material(pool, id).await
}

/// Removes a material no filament is of (admins only, checked by the
/// route). One in use stays: its filaments, in any account, need it.
pub async fn delete_material(pool: &Db, id: Uuid) -> AppResult<()> {
    let m = get_material(pool, id).await?;
    let in_use = |count: i64| {
        AppError::Conflict(format!(
            "{} can't be removed: {count} {} of it. Change {} to another material first.",
            m.code,
            if count == 1 {
                "filament is"
            } else {
                "filaments are"
            },
            if count == 1 { "it" } else { "them" },
        ))
    };
    if m.filament_count > 0 {
        return Err(in_use(m.filament_count));
    }
    // A filament added since the count is caught by the foreign key.
    match pool
        .run(q("DELETE FROM materials WHERE id = $1").bind(id))
        .await
    {
        Ok(0) => Err(AppError::NotFound("material")),
        Ok(_) => Ok(()),
        Err(sqlx::Error::Database(e)) if e.is_foreign_key_violation() => Err(in_use(1)),
        Err(e) => Err(e.into()),
    }
}

/// The material with this code, added if the list doesn't have it: anyone
/// adds a material by using it, as with brands. A new one starts from what
/// its code says ([`start_material`]); an admin can change it afterwards.
pub async fn material_id_by_code(tx: &mut Tx, code: &str) -> AppResult<Uuid> {
    let code = material_code(code)?;
    let find = || q("SELECT id FROM materials WHERE code = $1").bind(&code);
    if let Some(id) = tx.scalar_opt(find()).await? {
        return Ok(id);
    }
    let new = start_material(tx, &code, None).await?;
    insert_material(tx, &new, true).await?;
    Ok(tx.scalar(find()).await?)
}

/// Your locations, then the ones shared with you.
pub async fn list_locations(pool: &Db, me: Uuid) -> AppResult<Vec<Location>> {
    let mut locations: Vec<Location> = pool
        .all(
            q(r#"
        SELECT l.id, l.name, l.kind, l.description, l.sort_order,
               CASE WHEN l.owner_id = $1 THEN 'owner' ELSE ls.access END AS access,
               CASE WHEN l.owner_id = $1 THEN NULL ELSE u.username END AS owner_username,
               (SELECT count(*) FROM location_shares x WHERE x.location_id = l.id
                  AND l.owner_id = $1) AS share_count,
               l.parent_id, l.capacity
        FROM locations l
        LEFT JOIN location_shares ls ON ls.location_id = l.id AND ls.user_id = $1
        LEFT JOIN users u ON u.id = l.owner_id
        WHERE l.owner_id = $1 OR ls.user_id IS NOT NULL
        ORDER BY CASE WHEN l.owner_id = $1 THEN 0 ELSE 1 END, u.username, l.sort_order,
                 lower(l.name)
        "#)
            .bind(me),
        )
        .await?;
    // A shared location's parent may not be shared with you: show it at the top.
    let ids: std::collections::HashSet<Uuid> = locations.iter().map(|l| l.id).collect();
    for l in &mut locations {
        if l.parent_id.is_some_and(|p| !ids.contains(&p)) {
            l.parent_id = None;
        }
    }
    // Rolls in each location, as the dashboard counts them: a roll in a
    // printer slot is at the printer, not at its location, and is counted
    // apart.
    let held = format!(
        r#"
        SELECT s.location_id, s.spool_count, s.remaining_weight_g, s.initial_weight_g,
               {} AS in_slots
        FROM spools s JOIN locations l ON l.id = s.location_id
        LEFT JOIN location_shares ls ON ls.location_id = l.id AND ls.user_id = $1
        WHERE (l.owner_id = $1 OR ls.user_id IS NOT NULL)
          AND s.status NOT IN ('empty', 'archived')
        "#,
        super::spools::ROLLS_IN_SLOTS
    );
    let rows: Vec<Held> = pool.all(q(held).bind(me)).await?;
    // For each location: the rolls there, and those of its spools loaded
    // in a printer.
    let mut here: std::collections::HashMap<Uuid, (u32, u32)> = std::collections::HashMap::new();
    for h in rows {
        let count = u32::try_from(h.spool_count).unwrap_or(1).max(1);
        let per = super::spools::per_spool(h.initial_weight_g, count);
        let left = super::spools::spools_left(h.remaining_weight_g, per, count);
        let loaded = u32::try_from(h.in_slots).unwrap_or(0).min(count);
        let at = here.entry(h.location_id).or_default();
        at.0 += left.saturating_sub(loaded);
        at.1 += loaded;
    }
    let shelf: Option<Uuid> = pool.scalar_opt(q(FIND_SHELF).bind(me)).await?;
    for l in &mut locations {
        (l.spools_here, l.spools_in_printers) = here.get(&l.id).copied().unwrap_or_default();
        l.is_shelf = shelf == Some(l.id);
    }
    Ok(locations)
}

/// A spool entry in a location, for counting what it holds.
#[derive(sqlx::FromRow)]
struct Held {
    location_id: Uuid,
    spool_count: i32,
    #[sqlx(try_from = "crate::db::Dec")]
    remaining_weight_g: rust_decimal::Decimal,
    #[sqlx(try_from = "crate::db::Dec")]
    initial_weight_g: rust_decimal::Decimal,
    /// Its rolls in its owner's printer slots.
    in_slots: i64,
}

/// The deepest a location can sit inside others.
const MAX_DEPTH: usize = 8;

/// Checks a new parent for `id` (None for a new location): yours, and not the
/// location itself or one inside it.
async fn check_parent(pool: &Db, me: Uuid, id: Option<Uuid>, parent: Uuid) -> AppResult<()> {
    let mine: Vec<(Uuid, Option<Uuid>)> = pool
        .all(q("SELECT id, parent_id FROM locations WHERE owner_id = $1").bind(me))
        .await?;
    let parents: std::collections::HashMap<Uuid, Option<Uuid>> = mine.into_iter().collect();
    if !parents.contains_key(&parent) {
        return Err(AppError::BadRequest(
            "Pick one of your own locations to put it in.".into(),
        ));
    }
    let mut at = Some(parent);
    let mut depth = 1;
    while let Some(p) = at {
        if Some(p) == id {
            return Err(AppError::BadRequest(
                "A location can't go inside itself or a location inside it.".into(),
            ));
        }
        depth += 1;
        if depth > MAX_DEPTH {
            return Err(AppError::BadRequest(format!(
                "Locations go at most {MAX_DEPTH} deep."
            )));
        }
        at = parents.get(&p).copied().flatten();
    }
    Ok(())
}

fn check_capacity(capacity: Option<i32>) -> AppResult<()> {
    if capacity.is_some_and(|c| !(1..=10_000).contains(&c)) {
        return Err(AppError::BadRequest(
            "A location holds between 1 and 10000 spools, or leave it empty.".into(),
        ));
    }
    Ok(())
}

pub async fn get_location(pool: &Db, me: Uuid, id: Uuid) -> AppResult<Location> {
    list_locations(pool, me)
        .await?
        .into_iter()
        .find(|l| l.id == id)
        .ok_or(AppError::NotFound("location"))
}

/// The owner of a location you can add spools to: your own, or one shared
/// with you to edit.
pub async fn editable_location_owner(pool: &Db, me: Uuid, id: Uuid) -> AppResult<Uuid> {
    pool.scalar_opt(
        q(r#"
        SELECT l.owner_id FROM locations l
        WHERE l.id = $1 AND l.owner_id IS NOT NULL AND (l.owner_id = $2 OR EXISTS (
            SELECT 1 FROM location_shares s
            WHERE s.location_id = l.id AND s.user_id = $2 AND s.access = 'edit'))
        "#)
        .bind(id)
        .bind(me),
    )
    .await?
    .ok_or_else(|| AppError::BadRequest("You can't put spools in that location.".into()))
}

pub async fn create_location(pool: &Db, me: Uuid, input: NewLocation) -> AppResult<Location> {
    let name = input.name.trim();
    if name.is_empty() {
        return Err(AppError::BadRequest("name is required".into()));
    }
    check_capacity(input.capacity)?;
    if let Some(parent) = input.parent_id {
        check_parent(pool, me, None, parent).await?;
    }
    let id = new_id();
    let mut tx = pool.begin_write().await?;
    let shelf = find_shelf(&mut tx, me).await?;
    tx.run(
        insert_location(id, me, name, input.kind)
            .bind(input.description)
            .bind(input.sort_order)
            .bind(input.parent_id)
            .bind(input.capacity),
    )
    .await?;
    keep_shelf(&mut tx, me, shelf, "Adding it").await?;
    tx.commit().await?;
    get_location(pool, me, id).await
}

/// The start of the statement that adds a location: bind its description,
/// sort order, parent and capacity next.
fn insert_location(id: Uuid, me: Uuid, name: &str, kind: LocationKind) -> crate::db::Query {
    q(r#"
        INSERT INTO locations
            (id, owner_id, name, kind, created_at, updated_at, description, sort_order,
             parent_id, capacity)
        VALUES ($1, $2, $3, $4, $5, $5, $6, $7, $8, $9)
        "#)
    .bind(id)
    .bind(me)
    .bind(name)
    .bind(kind)
    .bind(now())
}

/// Picks your shelf (see `shelf_in`): bind the owner.
const FIND_SHELF: &str = "SELECT id FROM locations WHERE owner_id = $1 \
     AND ((kind = 'shelf' AND parent_id IS NULL) OR lower(name) = 'shelf') \
     ORDER BY CASE WHEN kind = 'shelf' AND parent_id IS NULL THEN 0 ELSE 1 END, \
              created_at, id LIMIT 1";

/// The shelf: where a new spool goes when it's given no location, and where
/// one taken out of a printer goes back to. It's your oldest top-level
/// location of the shelf kind, else the one named "Shelf", else a new
/// "Shelf". Everything that isn't in a printer slot is "on the shelf",
/// dry boxes included, wherever it is. Every account gets one when it's
/// made, and it can't be deleted.
pub(crate) async fn shelf_in(tx: &mut Tx, me: Uuid) -> AppResult<Uuid> {
    if let Some(id) = find_shelf(tx, me).await? {
        return Ok(id);
    }
    let id = new_id();
    tx.run(
        insert_location(id, me, SHELF, LocationKind::Shelf)
            .bind(Some(
                "Where new spools go, and spools out of a printer go back to.",
            ))
            .bind(0i32)
            .bind(None::<Uuid>)
            .bind(None::<i32>),
    )
    .await?;
    Ok(id)
}

/// Your shelf as `shelf_in` picks it, without making one.
async fn find_shelf(tx: &mut Tx, me: Uuid) -> AppResult<Option<Uuid>> {
    Ok(tx.scalar_opt(q(FIND_SHELF).bind(me)).await?)
}

/// Refuses a change, made in `tx` but not committed, that would make
/// another location your Shelf in place of `before`, the one picked before
/// it. `what` names the change, such as "Deleting it".
async fn keep_shelf(tx: &mut Tx, me: Uuid, before: Option<Uuid>, what: &str) -> AppResult<()> {
    let Some(before) = before else {
        return Ok(());
    };
    if find_shelf(tx, me).await? == Some(before) {
        return Ok(());
    }
    let name: Option<String> = tx
        .scalar_opt(q("SELECT name FROM locations WHERE id = $1").bind(before))
        .await?;
    let name = name.unwrap_or_else(|| SHELF.to_string());
    Err(AppError::BadRequest(format!(
        "{what} would put a location of the shelf kind at the top, older than {name}, \
         and make it the Shelf in place of {name}. Keep it inside another location, \
         or give it another kind."
    )))
}

/// Gives every account without a shelf its own, by `shelf_in`'s rule, so
/// one that has a renamed shelf or a location named "Shelf" keeps it.
/// Safe to run at every start; answers how many it made. An account that
/// fails is logged and skipped, and the next start tries it again.
pub async fn make_shelves(pool: &Db) -> AppResult<u64> {
    let users: Vec<Uuid> = pool.column(q("SELECT id FROM users ORDER BY id")).await?;
    let mut made = 0;
    for me in users {
        let one = async {
            let mut tx = pool.begin_write().await?;
            let new = find_shelf(&mut tx, me).await?.is_none();
            if new {
                shelf_in(&mut tx, me).await?;
            }
            tx.commit().await?;
            AppResult::Ok(new)
        };
        match one.await {
            Ok(true) => made += 1,
            Ok(false) => {}
            Err(e) => tracing::warn!("could not make a shelf for account {me}: {e}"),
        }
    }
    Ok(made)
}

/// `make_shelves` inside the caller's transaction, such as a restore:
/// any failure fails it.
pub(crate) async fn make_shelves_in(tx: &mut Tx) -> AppResult<u64> {
    let users: Vec<Uuid> = tx.column(q("SELECT id FROM users ORDER BY id")).await?;
    let mut made = 0;
    for me in users {
        if find_shelf(tx, me).await?.is_none() {
            shelf_in(tx, me).await?;
            made += 1;
        }
    }
    Ok(made)
}

/// The name of the shelf Rollcall makes when you have none.
pub const SHELF: &str = "Shelf";

/// Adds a plain location of yours by name inside the caller's transaction
/// (an import names ones you don't have yet), and returns its id.
pub(crate) async fn create_location_in(tx: &mut Tx, me: Uuid, name: &str) -> AppResult<Uuid> {
    let name = name.trim();
    if name.is_empty() {
        return Err(AppError::BadRequest("name is required".into()));
    }
    let id = new_id();
    tx.run(
        insert_location(id, me, name, LocationKind::Other)
            .bind(None::<String>)
            .bind(0i32)
            .bind(None::<Uuid>)
            .bind(None::<i32>),
    )
    .await?;
    Ok(id)
}

/// The most locations one batch adds.
pub const MAX_BATCH: i32 = 100;

/// The names a batch gives its locations, in order.
pub fn batch_names(name: &str, start: i32, count: i32) -> Vec<String> {
    (0..count)
        .map(|i| format!("{name} {}", start + i))
        .collect()
}

/// Adds numbered locations ("Dry box 1", "Dry box 2" and so on) in one go,
/// all or none, skipping a name you already have. Each comes after the one
/// before it in the order.
pub async fn create_locations(
    pool: &Db,
    me: Uuid,
    input: NewLocations,
) -> AppResult<Vec<Location>> {
    let base = input.location;
    let name = base.name.trim();
    if name.is_empty() {
        return Err(AppError::BadRequest("name is required".into()));
    }
    if !(1..=MAX_BATCH).contains(&input.count) {
        return Err(AppError::BadRequest(format!(
            "Add between 1 and {MAX_BATCH} locations at a time."
        )));
    }
    let start = input.start.unwrap_or(1);
    if !(0..=1_000_000).contains(&start) {
        return Err(AppError::BadRequest("Start at a number from 0 up.".into()));
    }
    check_capacity(base.capacity)?;
    if let Some(parent) = base.parent_id {
        check_parent(pool, me, None, parent).await?;
    }
    let taken: std::collections::HashSet<String> = pool
        .column::<String>(q("SELECT name FROM locations WHERE owner_id = $1").bind(me))
        .await?
        .into_iter()
        .map(|n| n.to_lowercase())
        .collect();
    let description = base
        .description
        .as_deref()
        .map(str::trim)
        .filter(|d| !d.is_empty());
    let mut ids = Vec::new();
    let at = now();
    let mut tx = pool.begin_write().await?;
    let shelf = find_shelf(&mut tx, me).await?;
    for (i, n) in batch_names(name, start, input.count)
        .into_iter()
        .enumerate()
    {
        if taken.contains(&n.to_lowercase()) {
            continue;
        }
        let id = new_id();
        tx.run(
            q(r#"
            INSERT INTO locations
                (id, owner_id, name, kind, description, sort_order, created_at, updated_at,
                 parent_id, capacity)
            VALUES ($1, $2, $3, $4, $5, $6, $7, $7, $8, $9)
            "#)
            .bind(id)
            .bind(me)
            .bind(&n)
            .bind(base.kind)
            .bind(description)
            .bind(base.sort_order.saturating_add(i as i32))
            .bind(at)
            .bind(base.parent_id)
            .bind(base.capacity),
        )
        .await?;
        ids.push(id);
    }
    if ids.is_empty() {
        return Err(AppError::Conflict(
            "You already have locations with all of those names.".into(),
        ));
    }
    keep_shelf(&mut tx, me, shelf, "Adding them").await?;
    tx.commit().await?;
    // One read for all of them, in the order they were added.
    let mut made: std::collections::HashMap<Uuid, Location> = list_locations(pool, me)
        .await?
        .into_iter()
        .map(|l| (l.id, l))
        .collect();
    Ok(ids.iter().filter_map(|id| made.remove(id)).collect())
}

/// Puts your locations in the order given: each gets its place in the
/// list as its sort order. All of them must be yours; none changes otherwise.
pub async fn order_locations(pool: &Db, me: Uuid, ids: &[Uuid]) -> AppResult<Vec<Location>> {
    if ids.is_empty() || ids.len() > 1000 {
        return Err(AppError::BadRequest(
            "Give between 1 and 1000 locations to order.".into(),
        ));
    }
    let mut seen = std::collections::HashSet::new();
    if !ids.iter().all(|id| seen.insert(*id)) {
        return Err(AppError::BadRequest(
            "A location is in the list twice.".into(),
        ));
    }
    let at = now();
    let mut tx = pool.begin().await?;
    for (i, id) in ids.iter().enumerate() {
        let n = tx
            .run(
                q("UPDATE locations SET sort_order = $3, updated_at = $4 \
                   WHERE id = $1 AND owner_id = $2")
                .bind(*id)
                .bind(me)
                .bind(i32::try_from(i + 1).unwrap_or(i32::MAX))
                .bind(at),
            )
            .await?;
        if n == 0 {
            return Err(AppError::NotFound("location"));
        }
    }
    tx.commit().await?;
    list_locations(pool, me).await
}

pub async fn delete_location(pool: &Db, me: Uuid, id: Uuid) -> AppResult<()> {
    own_location(pool, me, id).await?;
    let mut tx = pool.begin_write().await?;
    let shelf = find_shelf(&mut tx, me).await?;
    if shelf == Some(id) {
        return Err(AppError::BadRequest(
            "The Shelf can't be deleted: it's where new spools and spools out of a printer go. \
             Rename it if you like."
                .into(),
        ));
    }
    // What was inside moves up to where the location was.
    let parent: Option<Uuid> = tx
        .scalar(q("SELECT parent_id FROM locations WHERE id = $1").bind(id))
        .await?;
    tx.run(
        q("UPDATE locations SET parent_id = $2 WHERE parent_id = $1 AND owner_id = $3")
            .bind(id)
            .bind(parent)
            .bind(me),
    )
    .await?;
    tx.run(
        q("DELETE FROM locations WHERE id = $1 AND owner_id = $2")
            .bind(id)
            .bind(me),
    )
    .await?;
    // A location lifted to the top mustn't take the Shelf's place.
    keep_shelf(&mut tx, me, shelf, "Deleting it").await?;
    tx.commit().await?;
    Ok(())
}

pub async fn update_location(
    pool: &Db,
    me: Uuid,
    id: Uuid,
    input: NewLocation,
) -> AppResult<Location> {
    let name = input.name.trim();
    if name.is_empty() {
        return Err(AppError::BadRequest("name is required".into()));
    }
    check_capacity(input.capacity)?;
    if let Some(parent) = input.parent_id {
        check_parent(pool, me, Some(id), parent).await?;
    }
    let mut tx = pool.begin_write().await?;
    let shelf = find_shelf(&mut tx, me).await?;
    if shelf == Some(id) {
        let (kind, parent): (LocationKind, Option<Uuid>) = tx
            .one(q("SELECT kind, parent_id FROM locations WHERE id = $1").bind(id))
            .await?;
        // At the top it stays there; one known by its name that is already
        // inside a location may move to another.
        if parent.is_none() && input.parent_id.is_some() {
            return Err(AppError::BadRequest(
                "The Shelf can't go inside another location: it stays at the top.".into(),
            ));
        }
        // A shelf known by its kind keeps it; one known by its name may
        // take it.
        if kind == LocationKind::Shelf && input.kind != LocationKind::Shelf {
            return Err(AppError::BadRequest(
                "The Shelf stays of the shelf kind: it's where new spools and spools \
                 out of a printer go."
                    .into(),
            ));
        }
    }
    let n = tx
        .run(
            q(r#"
        UPDATE locations SET name = $3, kind = $4, description = $5, sort_order = $6,
                             updated_at = $7, parent_id = $8, capacity = $9
        WHERE id = $1 AND owner_id = $2
        "#)
            .bind(id)
            .bind(me)
            .bind(name)
            .bind(input.kind)
            .bind(crate::models::trim_opt(input.description))
            .bind(input.sort_order)
            .bind(now())
            .bind(input.parent_id)
            .bind(input.capacity),
        )
        .await?;
    if n == 0 {
        return Err(AppError::NotFound("location"));
    }
    // The shelf can be renamed, but not changed so it stops being the
    // shelf, and no other location can take its place.
    if shelf == Some(id) {
        if find_shelf(&mut tx, me).await? != Some(id) {
            return Err(AppError::BadRequest(
                "That would stop it being the Shelf. Keep it at the top and of the shelf \
                 kind, or keep the name Shelf."
                    .into(),
            ));
        }
    } else {
        keep_shelf(&mut tx, me, shelf, "That change").await?;
    }
    tx.commit().await?;
    get_location(pool, me, id).await
}

async fn own_location(pool: &Db, me: Uuid, id: Uuid) -> AppResult<()> {
    let mine: bool = pool
        .scalar(
            q("SELECT EXISTS (SELECT 1 FROM locations WHERE id = $1 AND owner_id = $2)")
                .bind(id)
                .bind(me),
        )
        .await?;
    if !mine {
        return Err(AppError::NotFound("location"));
    }
    Ok(())
}

/// Who your location is shared with.
pub async fn list_shares(pool: &Db, me: Uuid, id: Uuid) -> AppResult<Vec<LocationShare>> {
    own_location(pool, me, id).await?;
    Ok(pool
        .all(
            q(r#"
        SELECT s.user_id, u.username, s.access
        FROM location_shares s JOIN users u ON u.id = s.user_id
        WHERE s.location_id = $1
        ORDER BY lower(u.username)
        "#)
            .bind(id),
        )
        .await?)
}

/// Shares your location with an account, or changes its access.
pub async fn share(
    pool: &Db,
    me: Uuid,
    id: Uuid,
    input: ShareLocation,
) -> AppResult<Vec<LocationShare>> {
    own_location(pool, me, id).await?;
    let user: Uuid = pool
        .scalar_opt(
            q("SELECT id FROM users WHERE lower(username) = lower($1)").bind(input.username.trim()),
        )
        .await?
        .ok_or_else(|| {
            AppError::BadRequest(format!(
                "There's no account called {}.",
                input.username.trim()
            ))
        })?;
    if user == me {
        return Err(AppError::BadRequest("That's your own account.".into()));
    }
    let sql = upsert(
        pool.backend(),
        "INSERT INTO location_shares (location_id, user_id, access, created_at) \
         VALUES ($1, $2, $3, $4)",
        "location_id, user_id",
        &["access"],
    );
    pool.run(q(sql).bind(id).bind(user).bind(input.access).bind(now()))
        .await?;
    list_shares(pool, me, id).await
}

/// Stops sharing your location with an account. The account can also
/// leave a location shared with it (`user` = itself).
pub async fn unshare(pool: &Db, me: Uuid, id: Uuid, user: Uuid) -> AppResult<()> {
    let n = pool
        .run(
            q(r#"
        DELETE FROM location_shares
        WHERE location_id = $1 AND user_id = $2
          AND ($2 = $3 OR EXISTS (SELECT 1 FROM locations l
                                   WHERE l.id = $1 AND l.owner_id = $3))
        "#)
            .bind(id)
            .bind(user)
            .bind(me),
        )
        .await?;
    if n == 0 {
        return Err(AppError::NotFound("share"));
    }
    Ok(())
}

/// Shares every location you own with an account at once, or changes its
/// access to all of them: how a view-only account gets to see a whole
/// inventory. Locations you add later aren't shared by this, and spools
/// with no location stay yours alone. Returns how many locations it covers.
pub async fn share_all(
    pool: &Db,
    me: Uuid,
    input: crate::models::ShareAllLocations,
) -> AppResult<crate::models::SharedAll> {
    let username = input.username.trim();
    let user: Uuid = pool
        .scalar_opt(q("SELECT id FROM users WHERE lower(username) = lower($1)").bind(username))
        .await?
        .ok_or_else(|| AppError::BadRequest(format!("There's no account called {username}.")))?;
    if user == me {
        return Err(AppError::BadRequest("That's your own account.".into()));
    }
    let access = input.access.unwrap_or(crate::models::ShareAccess::View);
    let mut tx = pool.begin().await?;
    let mine: Vec<Uuid> = tx
        .column(q("SELECT id FROM locations WHERE owner_id = $1").bind(me))
        .await?;
    if mine.is_empty() {
        return Err(AppError::BadRequest(
            "You have no locations to share yet. Add one, and put your spools in it.".into(),
        ));
    }
    let sql = upsert(
        tx.backend(),
        "INSERT INTO location_shares (location_id, user_id, access, created_at) \
         VALUES ($1, $2, $3, $4)",
        "location_id, user_id",
        &["access"],
    );
    let at = now();
    for id in &mine {
        tx.run(q(sql.clone()).bind(*id).bind(user).bind(access).bind(at))
            .await?;
    }
    tx.commit().await?;
    Ok(crate::models::SharedAll {
        locations: mine.len() as i64,
    })
}

/// Stops sharing every location you own with an account, named by its id
/// or its username.
pub async fn unshare_all(pool: &Db, me: Uuid, user: &str) -> AppResult<()> {
    let user: Uuid = match user.parse() {
        Ok(id) => id,
        Err(_) => pool
            .scalar_opt(
                q("SELECT id FROM users WHERE lower(username) = lower($1)").bind(user.trim()),
            )
            .await?
            .ok_or(AppError::NotFound("share"))?,
    };
    let n = pool
        .run(
            q(r#"
        DELETE FROM location_shares
        WHERE user_id = $1
          AND location_id IN (SELECT l.id FROM locations l WHERE l.owner_id = $2)
        "#)
            .bind(user)
            .bind(me),
        )
        .await?;
    if n == 0 {
        return Err(AppError::NotFound("share"));
    }
    Ok(())
}

// -----------------------------------------------------------------------------
// Reusable spools
// -----------------------------------------------------------------------------

pub async fn list_reusable_spools(pool: &Db) -> AppResult<Vec<ReusableSpool>> {
    Ok(pool
        .all(q(
            "SELECT id, name, weight_g FROM reusable_spools ORDER BY lower(name)",
        ))
        .await?)
}

fn check_reusable(r: &NewReusableSpool) -> AppResult<(String, rust_decimal::Decimal)> {
    let name = r.name.trim();
    if name.is_empty() {
        return Err(AppError::BadRequest("the name can't be empty".into()));
    }
    if name.chars().count() > 200 {
        return Err(AppError::BadRequest("the name is too long".into()));
    }
    if r.weight_g.is_sign_negative() || r.weight_g > rust_decimal::Decimal::from(10_000) {
        return Err(AppError::BadRequest(
            "the weight must be between 0 and 10,000 g".into(),
        ));
    }
    Ok((name.to_string(), r.weight_g.round_dp(1)))
}

async fn name_taken(pool: &Db, name: &str, other_than: Option<Uuid>) -> AppResult<()> {
    let taken: bool = pool
        .scalar(
            q(
                "SELECT EXISTS (SELECT 1 FROM reusable_spools WHERE lower(name) = lower($1) \
               AND ($2 IS NULL OR id <> $2))",
            )
            .bind(name)
            .bind(other_than),
        )
        .await?;
    if taken {
        return Err(AppError::Conflict(format!(
            "There's already a reusable spool called {name}."
        )));
    }
    Ok(())
}

pub async fn create_reusable_spool(pool: &Db, r: &NewReusableSpool) -> AppResult<ReusableSpool> {
    let (name, weight) = check_reusable(r)?;
    name_taken(pool, &name, None).await?;
    let id = new_id();
    pool.run(
        q(
            "INSERT INTO reusable_spools (id, name, weight_g, created_at, updated_at) \
           VALUES ($1, $2, $3, $4, $4)",
        )
        .bind(id)
        .bind(&name)
        .bind(weight)
        .bind(now()),
    )
    .await?;
    Ok(ReusableSpool {
        id,
        name,
        weight_g: weight,
    })
}

pub async fn update_reusable_spool(
    pool: &Db,
    id: Uuid,
    r: &NewReusableSpool,
) -> AppResult<ReusableSpool> {
    let (name, weight) = check_reusable(r)?;
    name_taken(pool, &name, Some(id)).await?;
    let n = pool
        .run(
            q("UPDATE reusable_spools SET name = $2, weight_g = $3, updated_at = $4 WHERE id = $1")
                .bind(id)
                .bind(&name)
                .bind(weight)
                .bind(now()),
        )
        .await?;
    if n == 0 {
        return Err(AppError::NotFound("reusable spool"));
    }
    Ok(ReusableSpool {
        id,
        name,
        weight_g: weight,
    })
}

pub async fn delete_reusable_spool(pool: &Db, id: Uuid) -> AppResult<()> {
    let n = pool
        .run(q("DELETE FROM reusable_spools WHERE id = $1").bind(id))
        .await?;
    if n == 0 {
        return Err(AppError::NotFound("reusable spool"));
    }
    Ok(())
}

/// Empty spool weights by brand and product, from spoolz
/// (github.com/jtrmal/spoolz, public domain). `scripts/spoolz.py` rebuilds
/// `data/spoolz.json` from a spoolz checkout.
pub fn known_spools() -> &'static [KnownSpool] {
    static KNOWN: std::sync::LazyLock<Vec<KnownSpool>> = std::sync::LazyLock::new(|| {
        serde_json::from_str(include_str!("../../data/spoolz.json")).unwrap_or_default()
    });
    &KNOWN
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal::Decimal;

    #[test]
    fn spoolz_list_is_built_in() {
        let all = known_spools();
        assert!(all.len() > 50, "only {} spools", all.len());
        assert!(
            all.iter()
                .all(|s| s.weight_g > Decimal::ZERO && !s.name.is_empty())
        );
    }
}
