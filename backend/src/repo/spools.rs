use super::{contains_pattern, filaments, lookups, spool_access};
use crate::{
    db::{Arg, Db, Dec, OptDec, Tx, ilike, new_id, now, q},
    error::{AppError, AppResult},
    models::{
        Access, CreateSpool, MAX_SPOOL_COUNT, Measured, MoveSpool, MovedSpools, Occupants,
        SpoolFilter, SpoolStatus, SpoolView, UpdateSpool, WeightAdjustment, WeightEvent,
        WeightEventKind, trim_opt,
    },
};
use chrono::{DateTime, Utc};
use rust_decimal::{Decimal, RoundingStrategy, prelude::ToPrimitive};
use uuid::Uuid;

/// Weigh-ins may read a little over the label weight; matches the DB check.
const MAX_OVERFILL: Decimal = Decimal::from_parts(110, 0, 0, false, 2); // 1.10

async fn query_spools(
    pool: &Db,
    me: Uuid,
    id: Option<Uuid>,
    f: &SpoolFilter,
) -> AppResult<Vec<SpoolView>> {
    query_spools_among(pool, me, id, None, f).await
}

/// The tables a spool query reads, with the names its conditions use.
const SPOOL_FROM: &str = r#"
        FROM spools s
        JOIN users u          ON u.id = s.owner_id
        JOIN filaments f      ON f.id = s.filament_id
        JOIN brands b         ON b.id = f.brand_id
        JOIN materials m      ON m.id = f.material_id
        LEFT JOIN locations l ON l.id = s.location_id
        LEFT JOIN locations lp  ON lp.id = l.parent_id
        LEFT JOIN locations lpp ON lpp.id = lp.parent_id
        JOIN user_settings st ON st.user_id = s.owner_id
"#;

/// The order the database is asked for: by status, brand, material and
/// color. It is a first pass only. [`ListKey`] sorts every list again once
/// the rows are read, because the database's order can't be relied on here:
/// MariaDB 10.11 was seen to drop the brand, material and color from this
/// `ORDER BY` for good on a connection, once the statement had run there
/// with a filament to match (it takes the joined tables for constants and
/// keeps that for the prepared statement's later runs).
const SPOOL_ORDER: &str = r#"
        ORDER BY
            CASE s.status WHEN 'active' THEN 0 WHEN 'drying' THEN 1 WHEN 'sealed' THEN 2
                          WHEN 'empty' THEN 3 ELSE 4 END,
            lower(b.name), m.code, lower(f.color_name), s.created_at, s.id
"#;

/// Where a spool comes in every spool list: yours first, then each other
/// owner's (by name), and within one owner's by status (open, drying,
/// sealed, used up, archived), brand, material and color. The id last makes
/// it the same order every time, which the list's pages count on.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct ListKey {
    theirs: Option<(String, String)>,
    status: u8,
    brand: String,
    material: String,
    color: String,
    created_at: DateTime<Utc>,
    id: Uuid,
}

impl ListKey {
    /// `theirs` is the owner's name, for a spool that isn't yours.
    pub(super) fn new(
        theirs: Option<&str>,
        status: SpoolStatus,
        brand: &str,
        material: &str,
        color: &str,
        created_at: DateTime<Utc>,
        id: Uuid,
    ) -> Self {
        Self {
            theirs: theirs.map(|name| (name.to_lowercase(), name.to_string())),
            status: match status {
                SpoolStatus::Active => 0,
                SpoolStatus::Drying => 1,
                SpoolStatus::Sealed => 2,
                SpoolStatus::Empty => 3,
                SpoolStatus::Archived => 4,
            },
            brand: brand.to_lowercase(),
            material: material.to_string(),
            color: color.to_lowercase(),
            created_at,
            id,
        }
    }
}

/// Puts your spools first, then each other owner's (by name), keeping the
/// order within one owner's. `theirs` is the owner's name for a spool that
/// isn't yours.
pub(super) fn yours_first<T>(rows: &mut [T], theirs: impl Fn(&T) -> Option<&str>) {
    rows.sort_by_cached_key(|r| theirs(r).map(|name| (name.to_lowercase(), name.to_string())));
}

/// [`SPOOL_FROM`] and [`SPOOL_ORDER`], for the paged list.
pub(super) const SPOOL_FROM_ORDERED: (&str, &str) = (SPOOL_FROM, SPOOL_ORDER);

/// The locations inside `location`, itself included: a location's spools
/// are also those of the boxes and shelves in it.
async fn locations_inside(pool: &Db, location: Uuid) -> AppResult<Vec<Uuid>> {
    let pairs: Vec<(Uuid, Option<Uuid>)> = pool
        .all(q(
            "SELECT id, parent_id FROM locations WHERE parent_id IS NOT NULL",
        ))
        .await?;
    let mut inside = std::collections::HashSet::from([location]);
    let mut grew = true;
    while grew {
        grew = false;
        for (id, parent) in &pairs {
            if parent.is_some_and(|p| inside.contains(&p)) && inside.insert(*id) {
                grew = true;
            }
        }
    }
    let mut inside: Vec<Uuid> = inside.into_iter().collect();
    inside.sort_unstable();
    Ok(inside)
}

/// The conditions of a spool query over [`SPOOL_FROM`] and their values,
/// in the order they are bound: every filter is applied by the database.
/// `id` keeps one spool and `among` only those with these ids. `$10` is
/// the account.
pub(super) async fn spool_where(
    pool: &Db,
    me: Uuid,
    id: Option<Uuid>,
    among: Option<&[Uuid]>,
    f: &SpoolFilter,
) -> AppResult<(String, Vec<Arg>)> {
    let terms = search_terms(f.q.as_deref());
    let color = f.color.as_deref().and_then(contains_pattern);
    let access = spool_access("s.owner_id", "s.location_id", "$10");
    // $1 to $13 are fixed; the search words, the custom field filters, the
    // ids and the locations follow, numbered as they are added.
    let mut args: Vec<Arg> = vec![
        id.into(),
        f.material.as_deref().into(),
        f.material_family.as_deref().into(),
        f.brand_id.into(),
        f.filament_id.into(),
        f.status.into(),
        color.into(),
        f.low_stock.into(),
        f.include_empty.into(),
        me.into(),
        f.favorite.into(),
        f.finish.into(),
    ];
    let mut sql = format!(
        r#"
        {access} IS NOT NULL
          AND ($1 IS NULL OR s.id = $1)
          AND ($2 IS NULL OR m.code = upper($2))
          AND ($3 IS NULL OR m.family = upper($3) OR m.code = upper($3))
          AND ($4 IS NULL OR f.brand_id = $4)
          AND ($5 IS NULL OR s.filament_id = $5)
          AND ($6 IS NULL OR s.status = $6)
          AND ($7 IS NULL OR {color_like})
          AND (NOT $8 OR (s.status NOT IN ('empty', 'archived')
                          AND s.remaining_weight_g < st.low_stock_threshold_g))
          AND ($9 OR $1 IS NOT NULL OR $6 IS NOT NULL
               OR s.status NOT IN ('empty', 'archived'))
          AND (NOT $11 OR s.favorite)
          AND ($12 IS NULL OR f.finish = $12)
        "#,
        color_like = ilike("f.color_name", "$7"),
    );
    for term in terms {
        args.push(term.into());
        sql.push_str(&term_sql(&format!("${}", args.len()), "$10"));
    }
    let (custom_sql, custom_binds) =
        super::custom::filter_sql(pool, me, &f.fields, args.len() + 1).await?;
    sql.push_str(&custom_sql);
    for (field, value) in custom_binds {
        args.push(field.into());
        args.push(value.into());
    }
    let mut any_of = |column: &str, ids: &[Uuid]| {
        if ids.is_empty() {
            sql.push_str(" AND 1 = 0");
            return;
        }
        let marks: Vec<String> = ids
            .iter()
            .map(|id| {
                args.push((*id).into());
                format!("${}", args.len())
            })
            .collect();
        sql.push_str(&format!(" AND {column} IN ({})", marks.join(", ")));
    };
    if let Some(ids) = among {
        any_of("s.id", ids);
    }
    if let Some(location) = f.location_id {
        any_of("s.location_id", &locations_inside(pool, location).await?);
    }
    Ok((sql, args))
}

/// `among`, when given, keeps only the spools with those ids.
async fn query_spools_among(
    pool: &Db,
    me: Uuid,
    id: Option<Uuid>,
    among: Option<&[Uuid]>,
    f: &SpoolFilter,
) -> AppResult<Vec<SpoolView>> {
    let (conditions, args) = spool_where(pool, me, id, among, f).await?;
    let access = spool_access("s.owner_id", "s.location_id", "$10");
    let sql = format!(
        r#"
        SELECT
            s.id, s.label_code, s.status,
            s.initial_weight_g, s.remaining_weight_g, s.tare_weight_g, s.is_refill, s.spool_count,
            s.favorite,
            (s.status NOT IN ('empty', 'archived')
                AND s.remaining_weight_g < st.low_stock_threshold_g) AS is_low_stock,
            s.purchase_price, s.currency, s.purchase_date, s.vendor,
            s.acquisition, s.discounted, s.discount_note,
            s.lot_number, s.printer_tag,
            s.opened_at, s.last_dried_at, s.emptied_at, s.notes, s.created_at, s.updated_at,
            f.id AS filament_id, f.product_name, f.color_name, f.color_hex, f.color_hex_secondary,
            f.extra_color_hexes, f.multi_color, f.finish, f.td_value,
            f.diameter_mm, f.image_url,
            b.id AS brand_id, b.name AS brand_name,
            m.id AS material_id, m.code AS material_code,
            l.id AS location_id, l.name AS location_name,
            l.kind AS location_kind,
            {access} AS access,
            CASE WHEN s.owner_id = $10 THEN NULL ELSE u.username END AS owner_username,
            s.owner_id,
            coalesce(f.is_abrasive, m.is_abrasive) AS is_abrasive,
            m.dry_after_days,
            coalesce(f.density_g_cm3, m.density_g_cm3) AS density_g_cm3
        {SPOOL_FROM}
        WHERE {conditions}
        {SPOOL_ORDER}
        "#
    );
    let mut query = q(sql);
    for arg in args {
        query = query.bind(arg);
    }
    let mut rows: Vec<SpoolView> = pool.all(query).await?;
    rows.sort_by_cached_key(|s| {
        ListKey::new(
            s.owner_username.as_deref(),
            s.status,
            &s.brand_name,
            &s.material_code,
            &s.color_name,
            s.created_at,
            s.id,
        )
    });
    super::custom::attach(pool, &mut rows).await?;
    Ok(rows
        .into_iter()
        .map(|mut s| {
            // What the owner paid is the owner's business: someone who may
            // only look at a spool doesn't get its price. Someone who may
            // edit it does, since an edit sends the price back.
            if s.access == Access::View.as_str() {
                s.purchase_price = None;
                s.discounted = false;
                s.discount_note = None;
            }
            // Here rather than in SQL, so it rounds the same on every backend.
            s.remaining_pct = (Decimal::ONE_HUNDRED * s.remaining_weight_g / s.initial_weight_g)
                .round_dp_with_strategy(1, RoundingStrategy::MidpointAwayFromZero);
            s.spool_weight_g = per_spool(s.initial_weight_g, s.spool_count);
            s.spools_left = spools_left(s.remaining_weight_g, s.spool_weight_g, s.spool_count);
            s.dry_by = dry_by(s.status, s.dry_after_days, s.last_dried_at, s.opened_at);
            s.needs_drying = s.dry_by.is_some_and(|d| d <= now());
            s.remaining_length_m = s
                .density_g_cm3
                .and_then(|d| length_m(s.remaining_weight_g, d, s.diameter_mm));
            s.color_hexes = crate::models::color_list(
                s.color_hex.as_ref(),
                s.color_hex_secondary.as_ref(),
                &s.extra_color_hexes,
            );
            s
        })
        .collect())
}

/// The most words of a search that count. Each adds a condition over every
/// searched column, and nobody types more to find a spool.
const MAX_SEARCH_TERMS: usize = 8;

/// A search as `LIKE` patterns, one for each word: a spool matches when
/// every word is somewhere in it, in any order ("red petg", "bambu red").
fn search_terms(q: Option<&str>) -> Vec<String> {
    q.unwrap_or_default()
        .split_whitespace()
        .filter_map(contains_pattern)
        .take(MAX_SEARCH_TERMS)
        .collect()
}

/// The condition for one search word, bound as `term`: it is in the brand,
/// material (code or name), color, product, label code, lot number, notes
/// or location. For the account's own spools (`me`) the two locations
/// above count too ("garage" finds what's in a box on a shelf there); for
/// shared ones they don't, since those may not be shared with the account.
fn term_sql(term: &str, me: &str) -> String {
    let any = |columns: &[&str]| -> String {
        let likes: Vec<String> = columns.iter().map(|c| ilike(c, term)).collect();
        likes.join(" OR ")
    };
    format!(
        " AND ({} OR (s.owner_id = {me} AND ({})))",
        any(&[
            "b.name",
            "m.code",
            "m.display_name",
            "f.color_name",
            "coalesce(f.product_name, '')",
            "coalesce(s.label_code, '')",
            "coalesce(s.lot_number, '')",
            "coalesce(s.notes, '')",
            "coalesce(l.name, '')",
        ]),
        any(&["coalesce(lp.name, '')", "coalesce(lpp.name, '')"]),
    )
}

/// When an open spool is due for drying: its material's days after it was
/// last dried, or opened if it hasn't been.
pub(super) fn dry_by(
    status: SpoolStatus,
    dry_after_days: Option<i32>,
    last_dried_at: Option<DateTime<Utc>>,
    opened_at: Option<DateTime<Utc>>,
) -> Option<DateTime<Utc>> {
    if !matches!(status, SpoolStatus::Active) {
        return None;
    }
    let days = dry_after_days?;
    let since = match (last_dried_at, opened_at) {
        (Some(d), Some(o)) => d.max(o),
        (d, o) => d.or(o)?,
    };
    Some(since + chrono::Duration::days(days.into()))
}

/// Metres of filament in `grams`, to 0.1 m: mass over density times the
/// filament's cross-section.
fn length_m(grams: Decimal, density_g_cm3: Decimal, diameter_mm: Decimal) -> Option<Decimal> {
    if density_g_cm3 <= Decimal::ZERO || diameter_mm <= Decimal::ZERO {
        return None;
    }
    // Cross-section in cm²: π r², with the radius in cm.
    let r_cm = diameter_mm / Decimal::from(20);
    let area = Decimal::new(314_159_265, 8) * r_cm * r_cm;
    let cm = grams.max(Decimal::ZERO) / (density_g_cm3 * area);
    Some((cm / Decimal::ONE_HUNDRED).round_dp(1))
}

/// Every spool you can see that matches, in one read: for the callers
/// inside Rollcall that need them all (the CSV export, the reorder list).
/// A location includes the locations inside it. `GET /api/spools` answers
/// in pages instead: see [`super::spool_page`].
pub async fn list_spools(pool: &Db, me: Uuid, filter: &SpoolFilter) -> AppResult<Vec<SpoolView>> {
    query_spools(pool, me, None, filter).await
}

pub async fn get_spool(pool: &Db, me: Uuid, id: Uuid) -> AppResult<SpoolView> {
    query_spools(pool, me, Some(id), &SpoolFilter::default())
        .await?
        .into_iter()
        .next()
        .ok_or(AppError::NotFound("spool"))
}

/// The spools with these ids that you can see, in one read, in the order of
/// `ids`. Ones you can't see, or that are gone, are left out.
pub async fn get_spools(pool: &Db, me: Uuid, ids: &[Uuid]) -> AppResult<Vec<SpoolView>> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let mut unique = ids.to_vec();
    unique.sort_unstable();
    unique.dedup();
    let all = SpoolFilter {
        include_empty: true,
        ..SpoolFilter::default()
    };
    let mut found: std::collections::HashMap<Uuid, SpoolView> =
        query_spools_among(pool, me, None, Some(&unique), &all)
            .await?
            .into_iter()
            .map(|s| (s.id, s))
            .collect();
    Ok(ids.iter().filter_map(|id| found.remove(id)).collect())
}

/// What you may do with a spool, and who owns it. Not found if you can't see it.
pub async fn access(pool: &Db, me: Uuid, id: Uuid) -> AppResult<(Access, Uuid)> {
    let (access, owner): (Option<String>, Uuid) = pool
        .opt(
            q(format!(
                "SELECT {} AS access, s.owner_id FROM spools s \
                 WHERE s.id = $1 AND s.owner_id IS NOT NULL",
                spool_access("s.owner_id", "s.location_id", "$2")
            ))
            .bind(id)
            .bind(me),
        )
        .await?
        .ok_or(AppError::NotFound("spool"))?;
    let access = Access::parse(access.as_deref()).ok_or(AppError::NotFound("spool"))?;
    Ok((access, owner))
}

/// The spool's owner, if you may change the spool.
pub async fn require_edit(pool: &Db, me: Uuid, id: Uuid) -> AppResult<Uuid> {
    let (access, owner) = access(pool, me, id).await?;
    if !access.can_edit() {
        return Err(AppError::Forbidden(
            "This spool is shared with you to view only.".into(),
        ));
    }
    Ok(owner)
}

/// A filament must belong to the spool's owner.
async fn check_filament_owner(pool: &Db, filament_id: Uuid, owner: Uuid) -> AppResult<()> {
    let ok: bool = pool
        .scalar(
            q("SELECT EXISTS (SELECT 1 FROM filaments WHERE id = $1 AND owner_id = $2)")
                .bind(filament_id)
                .bind(owner),
        )
        .await?;
    if !ok {
        return Err(AppError::NotFound("filament"));
    }
    Ok(())
}

/// The label codes on an account's spools, in lower case (they are unique
/// whatever their case).
pub(crate) async fn label_codes(pool: &Db, owner: Uuid) -> AppResult<Vec<String>> {
    let codes: Vec<String> = pool
        .column(
            q("SELECT label_code FROM spools WHERE owner_id = $1 AND label_code IS NOT NULL")
                .bind(owner),
        )
        .await?;
    Ok(codes.iter().map(|c| c.to_lowercase()).collect())
}

/// What a new spool must have whatever else is checked.
fn check_new_spool(input: &CreateSpool) -> AppResult<()> {
    if input.initial_weight_g <= Decimal::ZERO {
        return Err(AppError::BadRequest(
            "initial_weight_g must be positive".into(),
        ));
    }
    check_spool_count(input.spool_count)
}

/// A spool in a location shared with you to edit belongs to the location's
/// owner; any other new spool is yours.
pub async fn create_spool(pool: &Db, me: Uuid, input: CreateSpool) -> AppResult<SpoolView> {
    check_new_spool(&input)?;
    let owner = match input.location_id {
        Some(loc) => lookups::editable_location_owner(pool, me, loc).await?,
        None => me,
    };
    if let Some(id) = input.filament_id {
        check_filament_owner(pool, id, owner).await?;
    }

    let mut tx = pool.begin().await?;
    let spool_id = create_spool_in(&mut tx, owner, input).await?;
    tx.commit().await?;
    get_spool(pool, me, spool_id).await
}

/// Adds a spool for `owner` inside the caller's transaction, so several can
/// be added together or not at all, and returns its id. The caller has
/// checked that the account may add to the spool's location for that
/// owner, and that a `filament_id` given is the owner's.
pub(crate) async fn create_spool_in(
    tx: &mut Tx,
    owner: Uuid,
    input: CreateSpool,
) -> AppResult<Uuid> {
    check_new_spool(&input)?;
    let remaining = input.remaining_weight_g.unwrap_or(input.initial_weight_g);
    let currency = input
        .currency
        .map(|c| c.trim().to_ascii_uppercase())
        .filter(|c| !c.is_empty());

    let filament_id = match (input.filament_id, input.filament) {
        (Some(id), None) => id,
        (None, Some(new)) => filaments::find_or_create(tx, owner, new).await?,
        _ => {
            return Err(AppError::BadRequest(
                "provide exactly one of filament_id or filament".into(),
            ));
        }
    };

    let spool_id = new_id();
    tx.run(
        q(r#"
        INSERT INTO spools (
            filament_id, label_code, location_id, status, initial_weight_g, remaining_weight_g,
            tare_weight_g, purchase_price, currency, purchase_date, vendor, lot_number, notes,
            acquisition, discounted, discount_note, opened_at, emptied_at, owner_id,
            id, created_at, updated_at, is_refill, spool_count
        ) VALUES (
            $1, $2, $3, $4, $5, $6, $7, $8,
            coalesce($9, (SELECT default_currency FROM user_settings WHERE user_id = $17)),
            $10, $11, $12, $13, $14, $15, CASE WHEN $15 THEN $16 END,
            CASE WHEN $4 IN ('active', 'drying') THEN $19 END,
            CASE WHEN $4 = 'empty' THEN $19 END,
            $17, $18, $19, $19, $20, $21
        )
        "#)
        .bind(filament_id)
        .bind(trim_opt(input.label_code))
        .bind(input.location_id)
        .bind(input.status)
        .bind(input.initial_weight_g)
        .bind(remaining)
        .bind(input.tare_weight_g)
        .bind(input.purchase_price)
        .bind(currency)
        .bind(input.purchase_date)
        .bind(trim_opt(input.vendor))
        .bind(trim_opt(input.lot_number))
        .bind(trim_opt(input.notes))
        .bind(input.acquisition)
        .bind(input.discounted)
        .bind(trim_opt(input.discount_note))
        .bind(owner)
        .bind(spool_id)
        .bind(now())
        .bind(input.is_refill)
        .bind(input.spool_count as i32),
    )
    .await?;

    tx.run(
        q(r#"
        INSERT INTO spool_weight_events (spool_id, kind, delta_g, weight_after_g, created_at)
        VALUES ($1, 'initial', $2, $2, $3)
        "#)
        .bind(spool_id)
        .bind(remaining)
        .bind(now()),
    )
    .await?;
    Ok(spool_id)
}

/// Whether the account may put a spool of `owner`'s in a location, or in
/// none: someone with edit access can move a spool only between the
/// owner's locations that are shared with them to edit.
async fn check_place(pool: &Db, me: Uuid, owner: Uuid, location: Option<Uuid>) -> AppResult<()> {
    match location {
        Some(loc) => {
            if lookups::editable_location_owner(pool, me, loc).await? != owner {
                return Err(AppError::BadRequest(
                    "A spool can only move between its owner's locations.".into(),
                ));
            }
        }
        None if owner != me => {
            return Err(AppError::BadRequest(
                "Only the owner can take a spool out of a shared location.".into(),
            ));
        }
        None => {}
    }
    Ok(())
}

/// Moves a spool into a location and, with `occupants` set, moves the
/// spools already there out of its way in the same transaction: to where
/// it came from (a swap) or to another location. Either every spool moves
/// or none does. Spools that are used up or archived aren't in the way and
/// stay. Returns the spool and the ones that moved out, as they are now,
/// with each one as it was before (for the activity feed).
pub async fn move_spool(
    pool: &Db,
    me: Uuid,
    id: Uuid,
    input: MoveSpool,
) -> AppResult<(MovedSpools, Vec<SpoolView>)> {
    let owner = require_edit(pool, me, id).await?;
    check_place(pool, me, owner, input.location_id).await?;
    let before = get_spool(pool, me, id).await?;
    let came_from = before.location_id;

    // Who is in the way, and where they go.
    let mut out: Vec<SpoolView> = Vec::new();
    let mut out_to = None;
    if let (Some(to), true) = (
        input.location_id,
        input.occupants != Occupants::Leave && input.location_id != came_from,
    ) {
        out_to = match input.occupants {
            Occupants::Swap => came_from,
            _ => input.occupants_to,
        };
        if out_to == Some(to) {
            return Err(AppError::BadRequest(
                "Pick another location for the spool that's there now.".into(),
            ));
        }
        let ids: Vec<(Uuid,)> = pool
            .all(
                q(r#"
                SELECT id FROM spools
                WHERE location_id = $1 AND id <> $2 AND status NOT IN ('empty', 'archived')
                ORDER BY id
                "#)
                .bind(to)
                .bind(id),
            )
            .await?;
        for (other,) in ids {
            let other_owner = require_edit(pool, me, other).await?;
            check_place(pool, me, other_owner, out_to).await?;
            out.push(get_spool(pool, me, other).await?);
        }
    }

    let mut tx = pool.begin().await?;
    // Every row in one order, so two swaps of the same spools can't wait on
    // each other.
    let mut all: Vec<(Uuid, Option<Uuid>, Option<Uuid>)> =
        out.iter().map(|s| (s.id, s.location_id, out_to)).collect();
    all.push((id, came_from, input.location_id));
    all.sort_by_key(|m| m.0);
    let at = now();
    for (spool, from, to) in all {
        // Only from where it was read: a spool someone moved in the meantime
        // is left where they put it, and the whole move is called off.
        let n = tx
            .run(
                q(r#"
                UPDATE spools SET location_id = $2, updated_at = $3
                WHERE id = $1 AND coalesce(location_id, $1) = coalesce($4, $1)
                "#)
                .bind(spool)
                .bind(to)
                .bind(at)
                .bind(from),
            )
            .await?;
        if n == 0 {
            return Err(AppError::Conflict(
                "A spool was just moved from somewhere else; reload and try again.".into(),
            ));
        }
    }
    tx.commit().await?;

    let mut befores = vec![before];
    let mut moved_out = Vec::with_capacity(out.len());
    for s in out {
        moved_out.push(get_spool(pool, me, s.id).await?);
        befores.push(s);
    }
    Ok((
        MovedSpools {
            spool: get_spool(pool, me, id).await?,
            moved_out,
        },
        befores,
    ))
}

/// Someone with edit access can move a spool only between the owner's
/// locations that are shared with them to edit.
pub async fn update_spool(
    pool: &Db,
    me: Uuid,
    id: Uuid,
    mut input: UpdateSpool,
) -> AppResult<SpoolView> {
    let owner = require_edit(pool, me, id).await?;
    check_filament_owner(pool, input.filament_id, owner).await?;
    check_place(pool, me, owner, input.location_id).await?;
    check_spool_count(input.spool_count)?;

    let mut tx = pool.begin().await?;
    let mut target = id;
    // Opening (or drying) a spool of a sealed entry of several takes that
    // spool out into its own entry, which gets the changes; the rest stay
    // sealed where they were. The view returned is the new entry's. Taking
    // it out and changing it are one transaction: if the changes are
    // refused, the entry is left whole.
    if matches!(input.status, SpoolStatus::Active | SpoolStatus::Drying) {
        lock(&mut tx, id).await?;
        let cur: (SpoolStatus, i32) = tx
            .one(q("SELECT status, spool_count FROM spools WHERE id = $1").bind(id))
            .await?;
        if cur.0 == SpoolStatus::Sealed
            && cur.1 > 1
            && input.spool_count == cur.1 as u32
            && let Some(new) = split_off(&mut tx, id, Take::Unopened, None).await?
        {
            let made: (Dec, OptDec) = tx
                .one(
                    q("SELECT initial_weight_g, purchase_price FROM spools WHERE id = $1")
                        .bind(new),
                )
                .await?;
            input.spool_count = 1;
            input.initial_weight_g = made.0.0;
            input.purchase_price = made.1.0;
            input.label_code = None;
            target = new;
        }
    }
    let priced = input.purchase_price.is_some();
    apply_update(&mut tx, target, input).await?;
    tx.commit().await?;
    if priced {
        // Prints logged while the spool had no price get their cost now
        // that it has one. Ones that have a cost keep it, whatever the
        // price is changed to.
        super::snapshots::fill_slots(pool, Some(target)).await?;
    }
    get_spool(pool, me, target).await
}

/// Writes an update inside the caller's transaction. The caller has checked
/// that the account may make it.
async fn apply_update(tx: &mut Tx, id: Uuid, input: UpdateSpool) -> AppResult<()> {
    let at = now();
    // Writing the row first locks it until the transaction ends.
    let n = tx
        .run(
            q("UPDATE spools SET updated_at = $2 WHERE id = $1")
                .bind(id)
                .bind(at),
        )
        .await?;
    if n == 0 {
        return Err(AppError::NotFound("spool"));
    }
    let cur: CurrentWeight = tx
        .one(
            q(r#"
        SELECT remaining_weight_g, initial_weight_g, tare_weight_g, status, spool_count
        FROM spools WHERE id = $1
        "#)
            .bind(id),
        )
        .await?;
    // More or fewer spools add or take off whole spools of filament. What's
    // left can't stay above what the entry now holds (with the 10% the
    // database allows for overfill), so a smaller entry is cut down to full.
    let mut target = cur.remaining_weight_g;
    let mut notes = Vec::new();
    if input.spool_count != cur.spool_count {
        let change = per_spool(input.initial_weight_g, input.spool_count)
            * (Decimal::from(input.spool_count) - Decimal::from(cur.spool_count));
        target = (target + change).max(Decimal::ZERO);
        notes.push(format!(
            "Spools: {} → {}",
            cur.spool_count, input.spool_count
        ));
    }
    if target > input.initial_weight_g * MAX_OVERFILL {
        target = input.initial_weight_g;
        notes.push("cut down to the new net weight".into());
    }
    let delta = target - cur.remaining_weight_g;
    // Whole spools coming or going don't open a sealed one.
    let status = match input.status {
        _ if delta.is_zero() => input.status,
        _ if target.is_zero() => SpoolStatus::Empty,
        SpoolStatus::Empty => SpoolStatus::Active,
        other => other,
    };
    // Coming out of the dryer is when it was last dried, unless the update
    // says when itself, or the time was already set while it was drying.
    let mut last_dried_at = input.last_dried_at;
    if cur.status == SpoolStatus::Drying && status != SpoolStatus::Drying {
        let (stored,): (Option<DateTime<Utc>>,) = tx
            .one(q("SELECT last_dried_at FROM spools WHERE id = $1").bind(id))
            .await?;
        let began = super::activity::status_since(tx, id, SpoolStatus::Drying).await?;
        if stamp_dried(stored, input.last_dried_at, began) {
            last_dried_at = Some(at);
        }
    }
    tx.run(
        q(r#"
        UPDATE spools SET
            filament_id      = $2,
            label_code       = $3,
            location_id      = $4,
            status           = $5,
            initial_weight_g = $6,
            tare_weight_g    = $7,
            purchase_price   = $8,
            currency         = upper($9),
            purchase_date    = $10,
            vendor           = $11,
            lot_number       = $12,
            last_dried_at    = $13,
            notes            = $14,
            acquisition      = $15,
            discounted       = $16,
            discount_note    = CASE WHEN $16 THEN $17 END,
            opened_at  = CASE WHEN $5 IN ('active', 'drying', 'empty')
                              THEN coalesce(opened_at, $18) ELSE opened_at END,
            emptied_at = CASE WHEN $5 = 'empty' THEN coalesce(emptied_at, $18) END,
            updated_at = $18,
            is_refill  = $19,
            spool_count = $20,
            remaining_weight_g = $21
        WHERE id = $1
        "#)
        .bind(id)
        .bind(input.filament_id)
        .bind(trim_opt(input.label_code))
        .bind(input.location_id)
        .bind(status)
        .bind(input.initial_weight_g)
        .bind(input.tare_weight_g)
        .bind(input.purchase_price)
        .bind(input.currency.trim())
        .bind(input.purchase_date)
        .bind(trim_opt(input.vendor))
        .bind(trim_opt(input.lot_number))
        .bind(last_dried_at)
        .bind(trim_opt(input.notes))
        .bind(input.acquisition)
        .bind(input.discounted)
        .bind(trim_opt(input.discount_note))
        .bind(at)
        .bind(input.is_refill)
        .bind(input.spool_count as i32)
        .bind(target),
    )
    .await?;

    if !delta.is_zero() {
        let mut note = notes.join(", ");
        if let Some(first) = note.get_mut(0..1) {
            first.make_ascii_uppercase();
        }
        log_event(
            tx,
            id,
            WeightEventKind::Correction,
            delta,
            target,
            None,
            None,
            Some(note),
        )
        .await?;
    }
    Ok(())
}

/// Whether a spool leaving the dryer gets "last dried" set to now. Not when
/// the update gives another time than the one `stored` (compared to the
/// minute, which is all the edit form sends), and not when the stored time
/// was set after the drying `began`, as far as the activity feed knows.
fn stamp_dried(
    stored: Option<DateTime<Utc>>,
    sent: Option<DateTime<Utc>>,
    began: Option<DateTime<Utc>>,
) -> bool {
    let minute = |t: Option<DateTime<Utc>>| t.map(|t| t.timestamp().div_euclid(60));
    if minute(sent) != minute(stored) {
        return false;
    }
    !matches!((stored, began), (Some(dried), Some(began)) if dried > began)
}

/// Stars a spool, or takes its star off.
pub async fn set_favorite(pool: &Db, me: Uuid, id: Uuid, favorite: bool) -> AppResult<SpoolView> {
    require_edit(pool, me, id).await?;
    pool.run(
        q("UPDATE spools SET favorite = $2 WHERE id = $1")
            .bind(id)
            .bind(favorite),
    )
    .await?;
    get_spool(pool, me, id).await
}

/// The spool as it is, as an update, to change one thing about it.
pub fn as_update(s: &SpoolView) -> UpdateSpool {
    UpdateSpool {
        filament_id: s.filament_id,
        label_code: s.label_code.clone(),
        location_id: s.location_id,
        status: s.status,
        initial_weight_g: s.initial_weight_g,
        tare_weight_g: s.tare_weight_g,
        is_refill: s.is_refill,
        spool_count: s.spool_count,
        purchase_price: s.purchase_price,
        currency: s.currency.clone(),
        purchase_date: s.purchase_date,
        vendor: s.vendor.clone(),
        acquisition: s.acquisition,
        discounted: s.discounted,
        discount_note: s.discount_note.clone(),
        lot_number: s.lot_number.clone(),
        last_dried_at: s.last_dried_at,
        notes: s.notes.clone(),
    }
}

pub async fn unlink_printer_tag(pool: &Db, me: Uuid, id: Uuid) -> AppResult<()> {
    require_edit(pool, me, id).await?;
    pool.run(q("UPDATE spools SET printer_tag = NULL WHERE id = $1").bind(id))
        .await?;
    Ok(())
}

/// Only the owner can delete a spool.
pub async fn delete_spool(pool: &Db, me: Uuid, id: Uuid) -> AppResult<()> {
    if access(pool, me, id).await?.0 != Access::Owner {
        return Err(AppError::Forbidden(
            "Only the spool's owner can delete it.".into(),
        ));
    }
    let n = pool
        .run(q("DELETE FROM spools WHERE id = $1").bind(id))
        .await?;
    if n == 0 {
        return Err(AppError::NotFound("spool"));
    }
    Ok(())
}

/// Result of a weight change: the updated spool and the logged event.
#[derive(Debug, serde::Serialize)]
pub struct WeightChange {
    pub spool: SpoolView,
    pub event: WeightEvent,
}

#[derive(sqlx::FromRow)]
struct CurrentWeight {
    #[sqlx(try_from = "Dec")]
    remaining_weight_g: Decimal,
    #[sqlx(try_from = "Dec")]
    initial_weight_g: Decimal,
    #[sqlx(try_from = "OptDec")]
    tare_weight_g: Option<Decimal>,
    status: SpoolStatus,
    #[sqlx(try_from = "i32")]
    spool_count: u32,
}

const EVENT_COLUMNS: &str = "id, spool_id, kind, delta_g, weight_after_g, gross_reading_g, \
                             print_name, note, created_at";

/// Applies a deduction, correction or scale reading in one transaction,
/// logging the event and moving the status along (sealed → active → empty).
pub async fn adjust_weight(
    pool: &Db,
    me: Uuid,
    spool_id: Uuid,
    input: WeightAdjustment,
) -> AppResult<WeightChange> {
    require_edit(pool, me, spool_id).await?;
    let mut tx = pool.begin().await?;
    let event = adjust_weight_in(&mut tx, spool_id, input).await?;
    // No print explains this change, so the usage stats count it as
    // filament used some other way. (A print's own changes go through
    // `adjust_weight_in` and are counted on the print.)
    super::snapshots::other_use(&mut tx, &event).await?;
    tx.commit().await?;
    Ok(WeightChange {
        spool: get_spool(pool, me, spool_id).await?,
        event,
    })
}

/// Locks a spool's row until the transaction ends, by writing it. A
/// transaction that changes a spool and something that points at it (a
/// print's slot) takes this lock first and the other row second, always in
/// that order, so two of them can't wait on each other. On SQLite it also
/// makes the transaction a writer from its first statement, so it queues
/// behind another writer rather than failing when it tries to become one.
pub(crate) async fn lock(tx: &mut Tx, spool_id: Uuid) -> AppResult<()> {
    let n = tx
        .run(
            q("UPDATE spools SET updated_at = $2 WHERE id = $1")
                .bind(spool_id)
                .bind(now()),
        )
        .await?;
    if n == 0 {
        return Err(AppError::NotFound("spool"));
    }
    Ok(())
}

/// [`adjust_weight`] inside the caller's transaction, so the weight changes
/// together with whatever else the caller writes, or not at all. The caller
/// checks that the account may change the spool, commits, and reads the
/// spool afterwards. Returns the logged event.
pub(crate) async fn adjust_weight_in(
    tx: &mut Tx,
    spool_id: Uuid,
    input: WeightAdjustment,
) -> AppResult<WeightEvent> {
    let at = now();
    // Writing the row first locks it until the transaction ends.
    tx.run(
        q("UPDATE spools SET updated_at = $2 WHERE id = $1")
            .bind(spool_id)
            .bind(at),
    )
    .await?;
    let cur: CurrentWeight = tx
        .opt(
            q(r#"
        SELECT remaining_weight_g, initial_weight_g, tare_weight_g, status, spool_count
        FROM spools WHERE id = $1
        "#)
            .bind(spool_id),
        )
        .await?
        .ok_or(AppError::NotFound("spool"))?;
    check_adjustment(&input, &cur)?;

    let mut target = compute_new_weight(
        input.kind,
        cur.remaining_weight_g,
        cur.tare_weight_g,
        input.delta_g,
        input.gross_reading_g,
    )?;
    if input.kind == WeightEventKind::WeighIn {
        // The scale holds the spool in use; the unopened ones are still full.
        target += unopened_weight(
            cur.remaining_weight_g,
            per_spool(cur.initial_weight_g, cur.spool_count),
            cur.spool_count,
        );
    }
    let max = (cur.initial_weight_g * MAX_OVERFILL).round_dp(2);
    if target > max {
        return Err(AppError::BadRequest(format!(
            "remaining weight {target} g would exceed {max} g (initial weight + 10%); \
             fix the initial weight first"
        )));
    }
    let delta = target - cur.remaining_weight_g;
    let new_status = next_status(cur.status, target, delta);

    tx.run(
        q(r#"
        UPDATE spools SET
            remaining_weight_g = $2,
            status     = $3,
            opened_at  = CASE WHEN $3 IN ('active', 'drying', 'empty')
                              THEN coalesce(opened_at, $4) ELSE opened_at END,
            emptied_at = CASE WHEN $3 = 'empty' THEN coalesce(emptied_at, $4) END,
            updated_at = $4
        WHERE id = $1
        "#)
        .bind(spool_id)
        .bind(target)
        .bind(new_status)
        .bind(at),
    )
    .await?;

    let event_id = log_event(
        tx,
        spool_id,
        input.kind,
        delta,
        target,
        input.gross_reading_g,
        trim_opt(input.print_name),
        trim_opt(input.note),
    )
    .await?;
    Ok(tx
        .one(
            q(format!(
                "SELECT {EVENT_COLUMNS} FROM spool_weight_events WHERE id = $1"
            ))
            .bind(event_id),
        )
        .await?)
}

/// Refuses what can't be right, and asks before a spool is used up when the
/// request says to (`WeightAdjustment::allow_empty`). Checked with the
/// spool's row locked, so it holds against a change from somewhere else.
fn check_adjustment(input: &WeightAdjustment, cur: &CurrentWeight) -> AppResult<()> {
    let ask = input.allow_empty == Some(false);
    let whole = |g: Decimal| g.round_dp(1).normalize();
    match input.kind {
        WeightEventKind::WeighIn => {
            let Some(gross) = input.gross_reading_g else {
                return Ok(());
            };
            if gross < Decimal::ZERO {
                return Err(AppError::BadRequest(
                    "A scale reading can't be less than 0 g.".into(),
                ));
            }
            if let Some(tare) = cur.tare_weight_g
                && ask
                && gross <= tare
            {
                return Err(would_empty(
                    format!(
                        "{} g is no more than the empty spool weighs ({} g), so this would \
                         mark the spool as used up.",
                        whole(gross),
                        whole(tare)
                    ),
                    cur.remaining_weight_g,
                ));
            }
        }
        WeightEventKind::Print | WeightEventKind::QuickAdjust | WeightEventKind::Correction => {
            let Some(delta) = input.delta_g.filter(|d| *d < Decimal::ZERO) else {
                return Ok(());
            };
            let ever = (cur.initial_weight_g * MAX_OVERFILL).round_dp(2);
            if input.measured == Measured::ByHand && -delta > ever {
                return Err(AppError::BadRequest(format!(
                    "{} g is more than this spool ever held ({} g). Check the number.",
                    whole(-delta),
                    whole(cur.initial_weight_g)
                )));
            }
            if ask && input.kind != WeightEventKind::Correction && -delta > cur.remaining_weight_g {
                return Err(would_empty(
                    format!(
                        "Only {} g is left on this spool, less than the {} g to take.",
                        whole(cur.remaining_weight_g),
                        whole(-delta)
                    ),
                    cur.remaining_weight_g,
                ));
            }
        }
        WeightEventKind::Initial => {}
    }
    Ok(())
}

/// The answer to a change that would use a spool up, when the request
/// asked to be told first.
fn would_empty(message: String, remaining: Decimal) -> AppError {
    AppError::Ask {
        code: "would_empty",
        message,
        data: serde_json::json!({ "remaining_g": remaining }),
    }
}

/// Adds a row to the weight log and returns its id. Call inside the
/// transaction that changed the spool, which keeps the spool row locked.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn log_event(
    tx: &mut Tx,
    spool_id: Uuid,
    kind: WeightEventKind,
    delta: Decimal,
    weight_after: Decimal,
    gross_reading: Option<Decimal>,
    print_name: Option<String>,
    note: Option<String>,
) -> AppResult<i64> {
    tx.run(
        q(r#"
        INSERT INTO spool_weight_events
            (spool_id, kind, delta_g, weight_after_g, gross_reading_g, print_name, note, created_at)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
        "#)
        .bind(spool_id)
        .bind(kind)
        .bind(delta)
        .bind(weight_after)
        .bind(gross_reading)
        .bind(print_name)
        .bind(note)
        .bind(now()),
    )
    .await?;
    Ok(tx
        .scalar(q("SELECT max(id) FROM spool_weight_events WHERE spool_id = $1").bind(spool_id))
        .await?)
}

/// One row of the weight log.
pub(crate) async fn weight_event(pool: &Db, id: i64) -> AppResult<Option<WeightEvent>> {
    Ok(pool
        .opt(
            q(format!(
                "SELECT {EVENT_COLUMNS} FROM spool_weight_events WHERE id = $1"
            ))
            .bind(id),
        )
        .await?)
}

pub async fn weight_history(
    pool: &Db,
    me: Uuid,
    spool_id: Uuid,
    limit: i64,
) -> AppResult<Vec<WeightEvent>> {
    access(pool, me, spool_id).await?;
    Ok(pool
        .all(
            q(format!(
                r#"
        SELECT {EVENT_COLUMNS}
        FROM spool_weight_events
        WHERE spool_id = $1
        ORDER BY created_at DESC, id DESC
        LIMIT $2
        "#
            ))
            .bind(spool_id)
            .bind(limit.clamp(1, 500)),
        )
        .await?)
}

fn check_spool_count(n: u32) -> AppResult<()> {
    if (1..=MAX_SPOOL_COUNT).contains(&n) {
        Ok(())
    } else {
        Err(AppError::BadRequest(format!(
            "spool_count must be between 1 and {MAX_SPOOL_COUNT}"
        )))
    }
}

/// One spool's net weight, out of an entry's total.
pub fn per_spool(total: Decimal, count: u32) -> Decimal {
    (total / Decimal::from(count.max(1))).round_dp(2)
}

/// Spools not used up yet, counting a started one, out of `count` spools of
/// `per_spool` grams each.
pub fn spools_left(remaining: Decimal, per_spool: Decimal, count: u32) -> u32 {
    if remaining <= Decimal::ZERO || per_spool <= Decimal::ZERO {
        return 0;
    }
    (remaining / per_spool)
        .ceil()
        .to_u32()
        .unwrap_or(u32::MAX)
        .clamp(1, count.max(1))
}

/// What the spools besides the one in use hold: full ones, untouched.
pub fn unopened_weight(remaining: Decimal, per_spool: Decimal, count: u32) -> Decimal {
    let others = spools_left(remaining, per_spool, count).saturating_sub(1);
    per_spool * Decimal::from(others)
}

/// Your other sealed entries of the same filament, kind (spool or refill)
/// and spool size: candidates to merge into this one, when it's sealed too.
/// An open spool is tracked by itself, so it's never offered.
pub async fn duplicates(pool: &Db, me: Uuid, id: Uuid) -> AppResult<Vec<SpoolView>> {
    let this = get_spool(pool, me, id).await?;
    if this.access != Access::Owner.as_str() || this.status != SpoolStatus::Sealed {
        return Ok(Vec::new());
    }
    let ids: Vec<Uuid> = pool
        .column(
            q(r#"
        SELECT id FROM spools
        WHERE owner_id = $1 AND filament_id = $2 AND id <> $3
          AND is_refill = $4 AND status = 'sealed'
        ORDER BY created_at
        "#)
            .bind(me)
            .bind(this.filament_id)
            .bind(id)
            .bind(this.is_refill),
        )
        .await?;
    Ok(get_spools(pool, me, &ids)
        .await?
        .into_iter()
        .filter(|s| (s.spool_weight_g - this.spool_weight_g).abs() <= Decimal::ONE)
        .collect())
}

#[derive(sqlx::FromRow)]
struct MergeRow {
    owner_id: Uuid,
    filament_id: Uuid,
    is_refill: bool,
    status: SpoolStatus,
    #[sqlx(try_from = "Dec")]
    initial_weight_g: Decimal,
    #[sqlx(try_from = "Dec")]
    remaining_weight_g: Decimal,
    #[sqlx(try_from = "i32")]
    spool_count: u32,
    #[sqlx(try_from = "OptDec")]
    purchase_price: Option<Decimal>,
    label_code: Option<String>,
    lot_number: Option<String>,
    notes: Option<String>,
    opened_at: Option<chrono::DateTime<chrono::Utc>>,
}

const MERGE_COLUMNS: &str = "owner_id, filament_id, is_refill, status, initial_weight_g, \
    remaining_weight_g, spool_count, purchase_price, label_code, lot_number, notes, opened_at";

/// How far along a spool is, to keep the furthest status when merging.
fn status_rank(s: SpoolStatus) -> u8 {
    match s {
        SpoolStatus::Drying => 4,
        SpoolStatus::Active => 3,
        SpoolStatus::Sealed => 2,
        SpoolStatus::Empty => 1,
        SpoolStatus::Archived => 0,
    }
}

/// Folds other entries of the same filament into `id`: their spools,
/// weights and prices add up, and their photos, humidity readings, custom
/// values it lacks, and prints move over. Their own weight history is
/// summed into one logged correction, and the entries are deleted. Only
/// the owner can merge.
pub async fn merge_spools(pool: &Db, me: Uuid, id: Uuid, from: &[Uuid]) -> AppResult<SpoolView> {
    if from.is_empty() {
        return Err(AppError::BadRequest(
            "pick at least one spool to merge in".into(),
        ));
    }
    if from.contains(&id) {
        return Err(AppError::BadRequest(
            "a spool can't be merged into itself".into(),
        ));
    }
    for s in std::iter::once(&id).chain(from) {
        if access(pool, me, *s).await?.0 != Access::Owner {
            return Err(AppError::Forbidden(
                "Only the spools' owner can merge them.".into(),
            ));
        }
    }

    let mut tx = pool.begin().await?;
    let at = now();
    let load = |sid: Uuid| q(format!("SELECT {MERGE_COLUMNS} FROM spools WHERE id = $1")).bind(sid);
    // Writing the row first locks it until the transaction ends.
    tx.run(
        q("UPDATE spools SET updated_at = $2 WHERE id = $1")
            .bind(id)
            .bind(at),
    )
    .await?;
    let mut t: MergeRow = tx.one(load(id)).await?;
    let mut merged_in = 0u32;
    let mut added = Decimal::ZERO;
    let mut notes: Vec<String> = t.notes.iter().cloned().collect();

    for &sid in from {
        let s: MergeRow = tx.one(load(sid)).await?;
        if s.owner_id != t.owner_id || s.filament_id != t.filament_id {
            return Err(AppError::BadRequest(
                "only entries of the same filament can be merged".into(),
            ));
        }
        if s.is_refill != t.is_refill {
            return Err(AppError::BadRequest(
                "a spool and a refill can't be merged".into(),
            ));
        }
        let (tp, sp) = (
            per_spool(t.initial_weight_g, t.spool_count),
            per_spool(s.initial_weight_g, s.spool_count),
        );
        if (tp - sp).abs() > Decimal::ONE {
            return Err(AppError::BadRequest(format!(
                "spools of different sizes ({tp} g and {sp} g) can't be merged"
            )));
        }

        t.spool_count += s.spool_count;
        t.initial_weight_g += s.initial_weight_g;
        t.remaining_weight_g += s.remaining_weight_g;
        added += s.remaining_weight_g;
        merged_in += s.spool_count;
        t.purchase_price = match (t.purchase_price, s.purchase_price) {
            (Some(a), Some(b)) => Some(a + b),
            (a, b) => a.or(b),
        };
        if status_rank(s.status) > status_rank(t.status) {
            t.status = s.status;
        }
        t.opened_at = match (t.opened_at, s.opened_at) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        t.lot_number = t.lot_number.take().or(s.lot_number);
        if let Some(n) = s.notes
            && !notes.contains(&n)
        {
            notes.push(n);
        }
        // The merged entry's label code moves over when this one has none.
        if t.label_code.is_none() && s.label_code.is_some() {
            tx.run(q("UPDATE spools SET label_code = NULL WHERE id = $1").bind(sid))
                .await?;
            t.label_code = s.label_code;
        }

        for table in [
            "photos",
            "humidity_readings",
            "print_slots",
            "drying_sessions",
        ] {
            tx.run(
                q(format!(
                    "UPDATE {table} SET spool_id = $1 WHERE spool_id = $2"
                ))
                .bind(id)
                .bind(sid),
            )
            .await?;
        }
        tx.run(
            q(r#"
            UPDATE spool_custom_values SET spool_id = $1
            WHERE spool_id = $2
              AND field_id NOT IN (SELECT field_id FROM (
                  SELECT field_id FROM spool_custom_values WHERE spool_id = $1) AS mine)
            "#)
            .bind(id)
            .bind(sid),
        )
        .await?;
        tx.run(q("DELETE FROM spools WHERE id = $1").bind(sid))
            .await?;
    }

    if t.remaining_weight_g > Decimal::ZERO && t.status == SpoolStatus::Empty {
        t.status = SpoolStatus::Sealed;
    }
    let notes = (!notes.is_empty()).then(|| notes.join("\n\n"));
    tx.run(
        q(r#"
        UPDATE spools SET
            spool_count = $2, initial_weight_g = $3, remaining_weight_g = $4,
            purchase_price = $5, status = $6, opened_at = $7, lot_number = $8,
            notes = $9, label_code = $10,
            emptied_at = CASE WHEN $6 = 'empty' THEN emptied_at END,
            updated_at = $11
        WHERE id = $1
        "#)
        .bind(id)
        .bind(t.spool_count as i32)
        .bind(t.initial_weight_g)
        .bind(t.remaining_weight_g)
        .bind(t.purchase_price)
        .bind(t.status)
        .bind(t.opened_at)
        .bind(t.lot_number)
        .bind(notes)
        .bind(t.label_code)
        .bind(at),
    )
    .await?;
    log_event(
        &mut tx,
        id,
        WeightEventKind::Correction,
        added,
        t.remaining_weight_g,
        None,
        None,
        Some(format!(
            "Merged in {merged_in} spool{}",
            if merged_in == 1 { "" } else { "s" }
        )),
    )
    .await?;
    tx.commit().await?;
    get_spool(pool, me, id).await
}

#[derive(sqlx::FromRow)]
struct SplitRow {
    status: SpoolStatus,
    #[sqlx(try_from = "Dec")]
    initial_weight_g: Decimal,
    #[sqlx(try_from = "Dec")]
    remaining_weight_g: Decimal,
    #[sqlx(try_from = "i32")]
    spool_count: u32,
    #[sqlx(try_from = "OptDec")]
    purchase_price: Option<Decimal>,
}

/// Which spool [`split_off`] takes out of an entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Take {
    /// The one in use, when one is: what's left of it goes with it, and the
    /// rest stay sealed.
    InUse,
    /// A full, unopened one, being opened now: the entry keeps the rest as
    /// they were.
    Unopened,
}

/// How an entry of `count` spools splits: the grams the spool taken out
/// holds, and what the entry keeps. None when fewer than two spools still
/// hold filament.
pub fn split_weights(
    initial: Decimal,
    remaining: Decimal,
    count: u32,
    take: Take,
) -> Option<(Decimal, Decimal)> {
    let each = per_spool(initial, count);
    if count < 2 || spools_left(remaining, each, count) < 2 {
        return None;
    }
    let taken = match take {
        Take::InUse => remaining - unopened_weight(remaining, each, count),
        Take::Unopened => each,
    };
    let taken = taken.min(remaining).max(Decimal::ZERO);
    Some((taken, remaining - taken))
}

/// Takes one spool out of an entry of several into an entry of its own, for
/// the same filament and with the same details, so it can be opened, moved
/// or weighed by itself. The entry's weights, spool count and price go down
/// by that spool's share, and both weight histories say so. Its label code,
/// notes, tags, photos and printer slots stay with the entry; custom values
/// are copied. Returns the new entry, or None when fewer than two spools of
/// the entry still hold filament.
pub(crate) async fn split_off(
    tx: &mut Tx,
    id: Uuid,
    take: Take,
    status: Option<SpoolStatus>,
) -> AppResult<Option<Uuid>> {
    let at = now();
    // Writing the row first locks it until the transaction ends.
    let n = tx
        .run(
            q("UPDATE spools SET updated_at = $2 WHERE id = $1")
                .bind(id)
                .bind(at),
        )
        .await?;
    if n == 0 {
        return Err(AppError::NotFound("spool"));
    }
    let row: SplitRow = tx
        .one(
            q(
                "SELECT status, initial_weight_g, remaining_weight_g, spool_count, purchase_price \
               FROM spools WHERE id = $1",
            )
            .bind(id),
        )
        .await?;
    let Some((taken, kept)) = split_weights(
        row.initial_weight_g,
        row.remaining_weight_g,
        row.spool_count,
        take,
    ) else {
        return Ok(None);
    };
    let count = row.spool_count;
    let each = per_spool(row.initial_weight_g, count);
    let price = row
        .purchase_price
        .map(|p| (p / Decimal::from(count)).round_dp(2));
    let in_use = matches!(row.status, SpoolStatus::Active | SpoolStatus::Drying);
    // The one taken out: its status, else the entry's when the spool in use
    // goes, else sealed.
    let new_status = status.unwrap_or(match take {
        Take::InUse if in_use => row.status,
        _ => SpoolStatus::Sealed,
    });
    // What the entry keeps is untouched once the spool in use has gone.
    let (kept_status, kept_opened) = if take == Take::InUse && in_use {
        (SpoolStatus::Sealed, false)
    } else {
        (row.status, true)
    };

    let new = new_id();
    tx.run(
        q(r#"
        INSERT INTO spools (
            id, owner_id, filament_id, location_id, status, initial_weight_g,
            remaining_weight_g, tare_weight_g, purchase_price, currency, purchase_date,
            vendor, lot_number, acquisition, discounted, discount_note, opened_at,
            last_dried_at, created_at, updated_at, is_refill, spool_count
        )
        SELECT $2, owner_id, filament_id, location_id, $3, $4, $5, tare_weight_g, $6,
               currency, purchase_date, vendor, lot_number, acquisition, discounted,
               discount_note,
               CASE WHEN $3 IN ('active', 'drying') THEN coalesce(opened_at, $7) END,
               last_dried_at, $7, $7, is_refill, 1
        FROM spools WHERE id = $1
        "#)
        .bind(id)
        .bind(new)
        .bind(new_status)
        .bind(each)
        .bind(taken)
        .bind(price)
        .bind(at),
    )
    .await?;
    tx.run(
        q(r#"
        UPDATE spools SET
            spool_count = $2, initial_weight_g = $3, remaining_weight_g = $4,
            purchase_price = $5, status = $6,
            opened_at = CASE WHEN $7 THEN opened_at END,
            updated_at = $8
        WHERE id = $1
        "#)
        .bind(id)
        .bind((count - 1) as i32)
        .bind(row.initial_weight_g - each)
        .bind(kept)
        .bind(row.purchase_price.zip(price).map(|(p, q)| p - q))
        .bind(kept_status)
        .bind(kept_opened)
        .bind(at),
    )
    .await?;
    tx.run(
        q(r#"
        INSERT INTO spool_custom_values (field_id, spool_id, value)
        SELECT field_id, $2, value FROM spool_custom_values WHERE spool_id = $1
        "#)
        .bind(id)
        .bind(new),
    )
    .await?;
    log_event(
        tx,
        id,
        WeightEventKind::Correction,
        -taken,
        kept,
        None,
        None,
        Some("Took one spool out into its own entry".into()),
    )
    .await?;
    tx.run(
        q(r#"
        INSERT INTO spool_weight_events (spool_id, kind, delta_g, weight_after_g, created_at)
        VALUES ($1, 'initial', $2, $2, $3)
        "#)
        .bind(new)
        .bind(taken)
        .bind(at),
    )
    .await?;
    Ok(Some(new))
}

/// "Take one out": splits one spool, the one in use when there is one, out
/// of an entry of several. Returns the new entry.
pub async fn split_spool(pool: &Db, me: Uuid, id: Uuid) -> AppResult<SpoolView> {
    require_edit(pool, me, id).await?;
    let mut tx = pool.begin().await?;
    let Some(new) = split_off(&mut tx, id, Take::InUse, None).await? else {
        return Err(AppError::BadRequest(
            "This entry doesn't have two spools with filament left to split.".into(),
        ));
    };
    tx.commit().await?;
    get_spool(pool, me, new).await
}

/// Pure weight math, kept separate so it is unit-testable without a database.
pub fn compute_new_weight(
    kind: WeightEventKind,
    current: Decimal,
    tare: Option<Decimal>,
    delta: Option<Decimal>,
    gross: Option<Decimal>,
) -> AppResult<Decimal> {
    let raw = match kind {
        WeightEventKind::WeighIn => {
            let gross = gross.ok_or_else(|| {
                AppError::BadRequest("gross_reading_g is required for weigh_in".into())
            })?;
            let tare = tare.ok_or_else(|| {
                AppError::BadRequest("set the spool's tare weight before weighing in".into())
            })?;
            gross - tare
        }
        WeightEventKind::Initial => {
            return Err(AppError::BadRequest(
                "initial events are created automatically".into(),
            ));
        }
        WeightEventKind::Print | WeightEventKind::QuickAdjust | WeightEventKind::Correction => {
            let delta = delta
                .filter(|d| !d.is_zero())
                .ok_or_else(|| AppError::BadRequest("delta_g must be a non-zero number".into()))?;
            if kind != WeightEventKind::Correction && delta > Decimal::ZERO {
                return Err(AppError::BadRequest(
                    "print and quick_adjust deduct weight; send a negative delta_g".into(),
                ));
            }
            current + delta
        }
    };
    // Hundredths of a gram, as slicers show them.
    Ok(raw.max(Decimal::ZERO).round_dp(2))
}

fn next_status(current: SpoolStatus, new_weight: Decimal, delta: Decimal) -> SpoolStatus {
    if new_weight.is_zero() {
        return SpoolStatus::Empty;
    }
    match current {
        SpoolStatus::Sealed if delta < Decimal::ZERO => SpoolStatus::Active,
        SpoolStatus::Empty => SpoolStatus::Active,
        other => other,
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn split_weights_take_the_spool_in_use_or_a_sealed_one() {
        use super::{Take, split_weights};
        use rust_decimal::Decimal;
        let d = |n: i64| Decimal::from(n);
        // Four full spools: either way, one full one.
        assert_eq!(
            split_weights(d(4000), d(4000), 4, Take::InUse),
            Some((d(1000), d(3000)))
        );
        // One in use at 600 g: it goes with what's left of it, or a full one.
        assert_eq!(
            split_weights(d(2000), d(1600), 2, Take::InUse),
            Some((d(600), d(1000)))
        );
        assert_eq!(
            split_weights(d(2000), d(1600), 2, Take::Unopened),
            Some((d(1000), d(600)))
        );
        // Only one spool with filament left, or only one spool.
        assert_eq!(split_weights(d(2000), d(900), 2, Take::InUse), None);
        assert_eq!(split_weights(d(1000), d(1000), 1, Take::InUse), None);
    }

    #[test]
    fn metres_left() {
        // A kilogram of 1.75 mm PLA is about 335 m.
        assert_eq!(
            length_m(dec!(1000), dec!(1.24), dec!(1.75)),
            Some(dec!(335.3))
        );
        assert_eq!(length_m(dec!(0), dec!(1.24), dec!(1.75)), Some(dec!(0.0)));
        assert_eq!(length_m(dec!(10), dec!(0), dec!(1.75)), None);
    }

    use super::*;
    use rust_decimal_macros::dec;

    #[test]
    fn counts_spools_left() {
        assert_eq!(spools_left(dec!(2000), dec!(1000), 2), 2);
        assert_eq!(spools_left(dec!(1700), dec!(1000), 2), 2);
        assert_eq!(spools_left(dec!(1000), dec!(1000), 2), 1);
        assert_eq!(spools_left(dec!(0.5), dec!(1000), 2), 1);
        assert_eq!(spools_left(dec!(0), dec!(1000), 2), 0);
        // A little overfill doesn't count as another spool.
        assert_eq!(spools_left(dec!(1050), dec!(1000), 1), 1);
        assert_eq!(unopened_weight(dec!(1700), dec!(1000), 2), dec!(1000));
        assert_eq!(unopened_weight(dec!(700), dec!(1000), 2), dec!(0));
    }

    #[test]
    fn deduction_clamps_at_zero() {
        let w = compute_new_weight(
            WeightEventKind::QuickAdjust,
            dec!(30),
            None,
            Some(dec!(-50)),
            None,
        )
        .unwrap();
        assert_eq!(w, dec!(0));
    }

    #[test]
    fn weigh_in_subtracts_tare() {
        let w = compute_new_weight(
            WeightEventKind::WeighIn,
            dec!(900),
            Some(dec!(250)),
            None,
            Some(dec!(1012.4)),
        )
        .unwrap();
        assert_eq!(w, dec!(762.4));
    }

    #[test]
    fn weigh_in_needs_tare() {
        assert!(
            compute_new_weight(
                WeightEventKind::WeighIn,
                dec!(900),
                None,
                None,
                Some(dec!(1000))
            )
            .is_err()
        );
    }

    #[test]
    fn deductions_reject_positive_delta() {
        assert!(
            compute_new_weight(
                WeightEventKind::Print,
                dec!(900),
                None,
                Some(dec!(10)),
                None
            )
            .is_err()
        );
        assert!(
            compute_new_weight(
                WeightEventKind::QuickAdjust,
                dec!(900),
                None,
                Some(dec!(10)),
                None
            )
            .is_err()
        );
        assert!(
            compute_new_weight(
                WeightEventKind::Correction,
                dec!(900),
                None,
                Some(dec!(10)),
                None
            )
            .is_ok()
        );
    }

    #[test]
    fn a_search_is_split_into_words() {
        assert_eq!(search_terms(Some("  Red   PETG ")), ["%red%", "%petg%"]);
        assert_eq!(search_terms(Some("50%_off!")), ["%50!%!_off!!%"]);
        assert!(search_terms(Some("   ")).is_empty());
        assert!(search_terms(None).is_empty());
        let many = "a b c d e f g h i j k";
        assert_eq!(search_terms(Some(many)).len(), MAX_SEARCH_TERMS);
        // Each word gets its own placeholder, and parents count for `me` only.
        let sql = term_sql("$12", "$10");
        assert!(sql.contains("lower(b.name) LIKE $12 ESCAPE '!'"), "{sql}");
        assert!(
            sql.contains("s.owner_id = $10 AND (lower(coalesce(lp.name, ''))"),
            "{sql}"
        );
    }

    #[test]
    fn leaving_the_dryer_sets_last_dried() {
        let at = |h: u32| {
            Some(chrono::TimeZone::with_ymd_and_hms(&Utc, 2026, 12, 1, h, 30, 20).unwrap())
        };
        // Never dried, or dried before this drying began: now is the time.
        assert!(stamp_dried(None, None, None));
        assert!(stamp_dried(at(8), at(8), at(10)));
        assert!(stamp_dried(at(8), at(8), None));
        // The edit form sends the stored time back without its seconds.
        let to_the_minute = at(8).map(|t| t - chrono::Duration::seconds(20));
        assert!(stamp_dried(at(8), to_the_minute, at(10)));
        // The update names another time, or clears it: that's kept.
        assert!(!stamp_dried(at(8), at(12), at(10)));
        assert!(!stamp_dried(at(8), None, at(10)));
        // Set while it was drying: kept.
        assert!(!stamp_dried(at(11), at(11), at(10)));
    }

    #[test]
    fn status_transitions() {
        assert_eq!(
            next_status(SpoolStatus::Sealed, dec!(990), dec!(-10)),
            SpoolStatus::Active
        );
        assert_eq!(
            next_status(SpoolStatus::Active, dec!(0), dec!(-5)),
            SpoolStatus::Empty
        );
        assert_eq!(
            next_status(SpoolStatus::Empty, dec!(40), dec!(40)),
            SpoolStatus::Active
        );
        assert_eq!(
            next_status(SpoolStatus::Drying, dec!(500), dec!(-10)),
            SpoolStatus::Drying
        );
    }
}
