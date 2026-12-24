//! Reading spools: the query every list is built from, its filters and search,
//! the order lists come in, and one spool or several by id.

use super::{per_spool, spools_left};
use crate::repo::{contains_pattern, spool_access, spool_visible};
use crate::{
    db::{Arg, Backend, Db, ilike, now, q},
    error::{AppError, AppResult},
    models::{Access, SpoolFilter, SpoolStatus, SpoolView},
};
use chrono::{DateTime, Utc};
use rust_decimal::{Decimal, RoundingStrategy};
use uuid::Uuid;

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

/// The order the database is asked for: by brand, material, color and
/// status. It is a first pass only. [`ListKey`] sorts every list again once
/// the rows are read, because the database's order can't be relied on here:
/// MariaDB 10.11 was seen to drop the brand, material and color from this
/// `ORDER BY` for good on a connection, once the statement had run there
/// with a filament to match (it takes the joined tables for constants and
/// keeps that for the prepared statement's later runs).
const SPOOL_ORDER: &str = r#"
        ORDER BY
            lower(b.name), m.code, lower(f.color_name),
            CASE s.status WHEN 'active' THEN 0 WHEN 'drying' THEN 1 WHEN 'sealed' THEN 2
                          WHEN 'empty' THEN 3 ELSE 4 END,
            s.created_at, s.id
"#;

/// Where a spool comes in every spool list: yours first, then each other
/// owner's (by name), and within one owner's by brand, material and color,
/// then status (open, drying, sealed, used up, archived). The id last makes
/// it the same order every time, which the list's pages count on.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
pub(in crate::repo) struct ListKey {
    theirs: Option<(String, String)>,
    brand: String,
    material: String,
    color: String,
    status: u8,
    created_at: DateTime<Utc>,
    id: Uuid,
}

impl ListKey {
    /// `theirs` is the owner's name, for a spool that isn't yours.
    pub(in crate::repo) fn new(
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
pub(in crate::repo) fn yours_first<T>(rows: &mut [T], theirs: impl Fn(&T) -> Option<&str>) {
    rows.sort_by_cached_key(|r| theirs(r).map(|name| (name.to_lowercase(), name.to_string())));
}

/// [`SPOOL_FROM`] and [`SPOOL_ORDER`], for the paged list.
pub(in crate::repo) const SPOOL_FROM_ORDERED: (&str, &str) = (SPOOL_FROM, SPOOL_ORDER);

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
pub(in crate::repo) async fn spool_where(
    pool: &Db,
    me: Uuid,
    id: Option<Uuid>,
    among: Option<&[Uuid]>,
    f: &SpoolFilter,
) -> AppResult<(String, Vec<Arg>)> {
    let backend = pool.backend();
    let terms = search_terms(backend, f.q.as_deref());
    let color = f
        .color
        .as_deref()
        .and_then(|t| contains_pattern(backend, t));
    // The spools `me` can see, in a form the indexes serve; the access
    // itself is in the SELECT list.
    let visible = spool_visible("s.owner_id", "s.location_id", "$10");
    // $1 to $13 are fixed; the search words, the custom field filters, the
    // ids and the locations follow, numbered as they are added.
    let mut args: Vec<Arg> = vec![
        id.into(),
        // $2, $3, $4 and $12 are kept as empty slots: the lists of
        // materials, brands and finishes follow the fixed values.
        Option::<&str>::None.into(),
        Option::<&str>::None.into(),
        Option::<Uuid>::None.into(),
        f.filament_id.into(),
        (!f.status.is_empty()).into(),
        color.into(),
        f.low_stock.into(),
        f.include_empty.into(),
        me.into(),
        f.favorite.into(),
        Option::<&str>::None.into(),
    ];
    let mut sql = format!(
        r#"
        {visible}
          AND ($1 IS NULL OR s.id = $1)
          AND ($2 IS NULL OR m.code = upper($2))
          AND ($3 IS NULL OR m.family = upper($3) OR m.code = upper($3))
          AND ($4 IS NULL OR f.brand_id = $4)
          AND ($5 IS NULL OR s.filament_id = $5)
          AND ($7 IS NULL OR {color_like})
          AND (NOT $8 OR {low})
          AND ($9 OR $1 IS NOT NULL OR $6
               OR s.status NOT IN ('empty', 'archived'))
          AND (NOT $11 OR s.favorite)
          AND ($12 IS NULL OR f.finish = $12)
        "#,
        color_like = ilike(backend, "f.color_name", "$7"),
        low = crate::repo::LOW_STOCK,
    );
    for term in terms {
        args.push(term.into());
        sql.push_str(&term_sql(backend, &format!("${}", args.len()), "$10"));
    }
    let (custom_sql, custom_binds) =
        crate::repo::custom::filter_sql(pool, me, &f.fields, args.len() + 1).await?;
    sql.push_str(&custom_sql);
    for (field, value) in custom_binds {
        args.push(field.into());
        args.push(value.into());
    }
    // As `unpriced_spools` counts them in the stats.
    if f.no_price {
        sql.push_str(
            " AND s.owner_id = $10 AND (s.purchase_price IS NULL OR s.initial_weight_g <= 0)",
        );
    }
    // Not seen in a stocktake or weighed within your months; one never
    // checked counts from when it was added. With the setting off, none.
    if f.not_checked {
        match not_checked_since(pool, me).await? {
            Some(since) => {
                args.push(since.into());
                sql.push_str(&format!(
                    " AND s.status NOT IN ('empty', 'archived') \
                     AND coalesce(s.last_checked_at, s.created_at) < ${}",
                    args.len()
                ));
            }
            None => sql.push_str(" AND 1 = 0"),
        }
    }
    if let Some(ids) = among {
        let marks = push_marks(&mut args, ids);
        sql.push_str(&if marks.is_empty() {
            " AND 1 = 0".to_string()
        } else {
            format!(" AND s.id IN ({marks})")
        });
    }
    // A spool in a printer slot is at that printer, not at its location
    // (where it goes back to): a location keeps the entries with a roll
    // that isn't in a slot, and a location and a printer together keep
    // what is in either.
    let mut places = Vec::new();
    if !f.location_id.is_empty() {
        let mut inside = Vec::new();
        for location in &f.location_id {
            inside.extend(locations_inside(pool, *location).await?);
        }
        inside.sort_unstable();
        inside.dedup();
        let marks = push_marks(&mut args, &inside);
        places.push(if marks.is_empty() {
            "1 = 0".to_string()
        } else {
            format!("(s.location_id IN ({marks}) AND {})", at_its_location())
        });
    }
    if !f.printer_id.is_empty() {
        let marks = push_marks(&mut args, &f.printer_id);
        places.push(in_printer_slot(&marks));
    }
    if f.no_location {
        places.push(format!("(s.location_id IS NULL AND {})", at_its_location()));
    }
    if !places.is_empty() {
        sql.push_str(&format!(" AND ({})", places.join(" OR ")));
    }
    // Each list keeps the spools that match any one of its values.
    let mut one_of = |values: Vec<Arg>, test: &dyn Fn(&str) -> String| {
        if values.is_empty() {
            return;
        }
        let tests: Vec<String> = values
            .into_iter()
            .map(|v| {
                args.push(v);
                test(&format!("${}", args.len()))
            })
            .collect();
        sql.push_str(&format!(" AND ({})", tests.join(" OR ")));
    };
    one_of(f.material.iter().map(Arg::from).collect(), &|p| {
        format!("m.code = upper({p})")
    });
    one_of(f.material_family.iter().map(Arg::from).collect(), &|p| {
        format!("m.family = upper({p}) OR m.code = upper({p})")
    });
    one_of(f.brand_id.iter().map(|&b| b.into()).collect(), &|p| {
        format!("f.brand_id = {p}")
    });
    one_of(f.status.iter().map(|&v| v.into()).collect(), &|p| {
        format!("s.status = {p}")
    });
    one_of(f.finish.iter().map(|&v| v.into()).collect(), &|p| {
        format!("f.finish = {p}")
    });
    Ok((sql, args))
}

/// The time before which a spool last checked (or, never checked, added)
/// is flagged, from your setting; None when nothing is flagged.
async fn not_checked_since(pool: &Db, me: Uuid) -> AppResult<Option<DateTime<Utc>>> {
    let Some(months) = crate::repo::settings::stocktake_months(pool, me).await? else {
        return Ok(None);
    };
    // chrono clamps to the month's last day (31 December less 6 months is
    // 30 June); the browser's hint rolls over to 1 July. A day apart at most.
    let months = chrono::Months::new(u32::try_from(months).unwrap_or(6));
    Ok(now().checked_sub_months(months))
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
    let low = crate::repo::LOW_STOCK;
    let sql = format!(
        r#"
        SELECT
            s.id, s.label_code, s.status,
            s.initial_weight_g, s.remaining_weight_g, s.tare_weight_g, s.is_refill, s.spool_count,
            s.favorite,
            {low} AS is_low_stock,
            s.purchase_price, s.currency, s.purchase_date, s.vendor,
            s.acquisition, s.discounted, s.discount_note,
            s.lot_number, s.printer_tag,
            s.opened_at, s.last_dried_at, s.emptied_at, s.last_checked_at,
            s.notes, s.created_at, s.updated_at,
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
    crate::repo::custom::attach(pool, &mut rows).await?;
    attach_printers(pool, &mut rows).await?;
    crate::repo::spool_tags::attach(pool, &mut rows).await?;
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

/// Fills in the printer slots each spool is in, in one read of the slots
/// of the printers of the spools' owners.
async fn attach_printers(pool: &Db, rows: &mut [SpoolView]) -> AppResult<()> {
    if rows.is_empty() {
        return Ok(());
    }
    let mut owners: Vec<Uuid> = rows.iter().map(|s| s.owner_id).collect();
    owners.sort_unstable();
    owners.dedup();
    let mut by_spool: std::collections::HashMap<Uuid, Vec<crate::models::SpoolInPrinter>> =
        std::collections::HashMap::new();
    for owner in owners {
        let slots: Vec<(Uuid, Uuid, String, i16)> = pool
            .all(
                q(
                    "SELECT ps.spool_id, p.id, p.name, ps.slot FROM printer_slots ps \
                   JOIN printers p ON p.id = ps.printer_id \
                   WHERE p.owner_id = $1 ORDER BY lower(p.name), ps.slot",
                )
                .bind(owner),
            )
            .await?;
        for (spool_id, printer_id, printer_name, slot) in slots {
            by_spool
                .entry(spool_id)
                .or_default()
                .push(crate::models::SpoolInPrinter {
                    printer_id,
                    printer_name,
                    slot,
                });
        }
    }
    for s in rows.iter_mut() {
        if let Some(v) = by_spool.remove(&s.id) {
            s.in_printers = v;
        }
    }
    Ok(())
}

/// Binds `ids` and returns their placeholders, comma-separated ("" for none).
fn push_marks(args: &mut Vec<Arg>, ids: &[Uuid]) -> String {
    let marks: Vec<String> = ids
        .iter()
        .map(|id| {
            args.push((*id).into());
            format!("${}", args.len())
        })
        .collect();
    marks.join(", ")
}

/// How many rolls of the entry `s` are in slots of its owner's printers:
/// the slots its `in_printers` shows. Slots of other people's printers
/// don't take a spool from its location.
pub(in crate::repo) const ROLLS_IN_SLOTS: &str = "(SELECT count(*) FROM printer_slots ps \
     JOIN printers p ON p.id = ps.printer_id \
     WHERE ps.spool_id = s.id AND p.owner_id = s.owner_id)";

/// Whether a roll of the entry `s` is still at its location, not in one of
/// its owner's printer slots.
pub(in crate::repo) fn at_its_location() -> String {
    format!("{ROLLS_IN_SLOTS} < s.spool_count")
}

/// Whether the spool `s` is in a slot of one of the printers whose
/// placeholders `among` lists, and that printer is its owner's.
fn in_printer_slot(among: &str) -> String {
    format!(
        "EXISTS (SELECT 1 FROM printer_slots ps JOIN printers p ON p.id = ps.printer_id \
         WHERE ps.spool_id = s.id AND p.owner_id = s.owner_id AND ps.printer_id IN ({among}))"
    )
}

/// The most words of a search that count. Each adds a condition over every
/// searched column, and nobody types more to find a spool.
const MAX_SEARCH_TERMS: usize = 8;

/// A search as `LIKE` patterns, one for each word: a spool matches when
/// every word is somewhere in it, in any order ("red petg", "bambu red").
fn search_terms(backend: Backend, q: Option<&str>) -> Vec<String> {
    q.unwrap_or_default()
        .split_whitespace()
        .filter_map(|t| contains_pattern(backend, t))
        .take(MAX_SEARCH_TERMS)
        .collect()
}

/// The condition for one search word, bound as `term`: it is in the brand,
/// material (code or name), color, product, label code, lot number, notes,
/// location or the name of a printer it's loaded in. For the account's own
/// spools (`me`) the two locations above count too ("garage" finds what's in a box on a shelf there); for
/// shared ones they don't, since those may not be shared with the account.
fn term_sql(backend: Backend, term: &str, me: &str) -> String {
    let any = |columns: &[&str]| -> String {
        let likes: Vec<String> = columns.iter().map(|c| ilike(backend, c, term)).collect();
        likes.join(" OR ")
    };
    format!(
        " AND ({} OR {} OR (s.owner_id = {me} AND ({})))",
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
        printer_named(backend, term),
        any(&["coalesce(lp.name, '')", "coalesce(lpp.name, '')"]),
    )
}

/// Whether the spool `s` is in a slot of one of its owner's printers whose
/// name has `term` in it.
fn printer_named(backend: Backend, term: &str) -> String {
    format!(
        "EXISTS (SELECT 1 FROM printer_slots pt JOIN printers pn ON pn.id = pt.printer_id \
         WHERE pt.spool_id = s.id AND pn.owner_id = s.owner_id AND {})",
        ilike(backend, "pn.name", term)
    )
}

/// When an open spool is due for drying: its material's days after it was
/// last dried, or opened if it hasn't been.
pub(in crate::repo) fn dry_by(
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
/// in pages instead: see [`crate::repo::spool_page`].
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

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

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

    #[test]
    fn a_search_is_split_into_words() {
        let pg = Backend::Postgres;
        assert_eq!(search_terms(pg, Some("  Red   PETG ")), ["%red%", "%petg%"]);
        assert_eq!(search_terms(pg, Some("50%_off!")), ["%50!%!_off!!%"]);
        assert!(search_terms(pg, Some("   ")).is_empty());
        assert!(search_terms(pg, None).is_empty());
        let many = "a b c d e f g h i j k";
        assert_eq!(search_terms(pg, Some(many)).len(), MAX_SEARCH_TERMS);
        // SQLite: a regex that ignores case, with what's typed taken as is.
        assert_eq!(
            search_terms(Backend::Sqlite, Some("Écru 1.75mm (pla)")),
            ["(?i)Écru", r"(?i)1\.75mm", r"(?i)\(pla\)"]
        );
        let sql = term_sql(Backend::Sqlite, "$12", "$10");
        assert!(sql.contains("b.name REGEXP $12"), "{sql}");
        // Each word gets its own placeholder, and parents count for `me` only.
        let sql = term_sql(pg, "$12", "$10");
        assert!(sql.contains("lower(b.name) LIKE $12 ESCAPE '!'"), "{sql}");
        assert!(
            sql.contains("s.owner_id = $10 AND (lower(coalesce(lp.name, ''))"),
            "{sql}"
        );
    }
}
