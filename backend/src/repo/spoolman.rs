//! The Spoolman-compatible API's side of the database (see
//! [`crate::spoolman`]): its tokens, the whole-number ids it shows for
//! spools, filaments and brands, the NFC tags a printer links, and the
//! filament a printer reports using.

use super::{snapshots, spool_tags, spool_visible, spools};
use crate::{
    db::{Db, OptDec, Tx, insert_ignore, new_id, now, q},
    error::{AppError, AppResult},
    models::{
        ExtraColors, Finish, Measured, MultiColor, SpoolmanClient, SpoolmanToken, User,
        WeightAdjustment, WeightEvent, WeightEventKind,
    },
};
use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use uuid::Uuid;

// ---------------------------------------------------------------------------
// Tokens
// ---------------------------------------------------------------------------

const TOKEN_COLUMNS: &str = "id, name, client, created_at, last_used_at, expires_at";

/// Marks the tokens that are past their last day.
fn with_expiry(mut tokens: Vec<SpoolmanToken>) -> Vec<SpoolmanToken> {
    let at = now();
    for t in &mut tokens {
        t.expired = t.expires_at.is_some_and(|end| end <= at);
    }
    tokens
}

/// How far a token's last use can lag before a request writes it again, as
/// for the API tokens: a printer calls every few seconds.
const TOKEN_USE: chrono::Duration = chrono::Duration::minutes(5);

pub async fn create_token(
    pool: &Db,
    user_id: Uuid,
    name: &str,
    client: Option<SpoolmanClient>,
    token_hash: &[u8],
    expires_at: Option<DateTime<Utc>>,
) -> AppResult<SpoolmanToken> {
    let id = new_id();
    pool.run(
        q("INSERT INTO spoolman_tokens \
             (id, user_id, name, client, token_hash, created_at, expires_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7)")
        .bind(id)
        .bind(user_id)
        .bind(name)
        .bind(client)
        .bind(token_hash)
        .bind(now())
        .bind(expires_at),
    )
    .await?;
    Ok(pool
        .one(
            q(format!(
                "SELECT {TOKEN_COLUMNS} FROM spoolman_tokens WHERE id = $1"
            ))
            .bind(id),
        )
        .await?)
}

pub async fn list_tokens(pool: &Db, user_id: Uuid) -> AppResult<Vec<SpoolmanToken>> {
    Ok(with_expiry(
        pool.all(
            q(format!(
                "SELECT {TOKEN_COLUMNS} FROM spoolman_tokens WHERE user_id = $1 \
                 ORDER BY created_at, id"
            ))
            .bind(user_id),
        )
        .await?,
    ))
}

pub async fn delete_token(pool: &Db, user_id: Uuid, id: Uuid) -> AppResult<()> {
    let n = pool
        .run(
            q("DELETE FROM spoolman_tokens WHERE id = $1 AND user_id = $2")
                .bind(id)
                .bind(user_id),
        )
        .await?;
    if n == 0 {
        return Err(AppError::NotFound("token"));
    }
    Ok(())
}

#[derive(sqlx::FromRow)]
struct TokenRow {
    #[sqlx(flatten)]
    user: User,
    token_hash: Vec<u8>,
    last_used_at: Option<DateTime<Utc>>,
    expires_at: Option<DateTime<Utc>>,
}

/// Whether two hashes are the same, in a time that doesn't depend on where
/// they first differ.
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// The account behind a Spoolman token, by the SHA-256 of its secret,
/// noting when it was used (to the nearest few minutes). None for a token
/// that doesn't exist, was deleted or is past its last day.
pub async fn token_user(pool: &Db, token_hash: &[u8]) -> AppResult<Option<User>> {
    let row: Option<TokenRow> = pool
        .opt(
            q(r#"
            SELECT u.id, u.username, u.role, u.is_admin, u.created_at,
                   t.token_hash, t.last_used_at, t.expires_at
            FROM spoolman_tokens t JOIN users u ON u.id = t.user_id
            WHERE t.token_hash = $1
            "#)
            .bind(token_hash),
        )
        .await?;
    // The row is found by the hash, which says nothing about the secret;
    // the hash is compared again here in constant time all the same.
    let Some(row) = row.filter(|r| same(&r.token_hash, token_hash)) else {
        return Ok(None);
    };
    let at = now();
    if row.expires_at.is_some_and(|end| end <= at) {
        return Ok(None);
    }
    if row.last_used_at.is_none_or(|used| used < at - TOKEN_USE) {
        pool.run(
            q("UPDATE spoolman_tokens SET last_used_at = $2 WHERE token_hash = $1")
                .bind(token_hash)
                .bind(at),
        )
        .await?;
    }
    Ok(Some(row.user))
}

// ---------------------------------------------------------------------------
// Whole-number ids
// ---------------------------------------------------------------------------

/// The tables of numbers, the column each numbers, and the table that column
/// points at.
const NUMBERED: [(&str, &str, &str); 3] = [
    ("spoolman_spool_ids", "spool_id", "spools"),
    ("spoolman_filament_ids", "filament_id", "filaments"),
    ("spoolman_vendor_ids", "brand_id", "brands"),
];

/// How many ids go in one `IN (...)`, well under every database's limit on
/// bound values.
pub(crate) const CHUNK: usize = 500;

/// `$first, $first+1, ...` for `n` values.
pub(crate) fn marks(first: usize, n: usize) -> String {
    (first..first + n)
        .map(|i| format!("${i}"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The numbers of these rows of one numbered table (0, 1 or 2 in
/// [`NUMBERED`]). Rows without one get the next ones first, oldest first.
/// Numbers are given when a row is first shown rather than when it's
/// added, so nothing else in Rollcall has to know about them; a number
/// never changes and is never given out again. When every row has its
/// number, as nearly always, this is one read.
async fn numbers_in(pool: &Db, which: usize, ids: &[Uuid]) -> AppResult<HashMap<Uuid, i64>> {
    let mut unique = ids.to_vec();
    unique.sort_unstable();
    unique.dedup();
    let mut out = read_numbers(pool, which, &unique).await?;
    let missing: Vec<Uuid> = unique
        .into_iter()
        .filter(|id| !out.contains_key(id))
        .collect();
    if !missing.is_empty() {
        let (table, column, source) = NUMBERED[which];
        for chunk in missing.chunks(CHUNK) {
            let mut query = q(insert_ignore(
                pool.backend(),
                &format!(
                    "INSERT INTO {table} ({column}) SELECT x.id FROM {source} x \
                     WHERE x.id IN ({}) \
                     AND NOT EXISTS (SELECT 1 FROM {table} n WHERE n.{column} = x.id) \
                     ORDER BY x.created_at, x.id",
                    marks(1, chunk.len())
                ),
            ));
            for id in chunk {
                query = query.bind(*id);
            }
            pool.run(query).await?;
        }
        out.extend(read_numbers(pool, which, &missing).await?);
    }
    Ok(out)
}

/// The numbers these rows have.
async fn read_numbers(pool: &Db, which: usize, unique: &[Uuid]) -> AppResult<HashMap<Uuid, i64>> {
    let (table, column, _) = NUMBERED[which];
    let mut out = HashMap::new();
    for chunk in unique.chunks(CHUNK) {
        let mut query = q(format!(
            "SELECT {column}, id FROM {table} WHERE {column} IN ({})",
            marks(1, chunk.len())
        ));
        for id in chunk {
            query = query.bind(*id);
        }
        let rows: Vec<(Uuid, i64)> = pool.all(query).await?;
        out.extend(rows);
    }
    Ok(out)
}

/// The numbers of spools, filaments and brands.
#[derive(Debug, Default)]
pub struct Numbers {
    pub spools: HashMap<Uuid, i64>,
    pub filaments: HashMap<Uuid, i64>,
    pub vendors: HashMap<Uuid, i64>,
}

pub async fn numbers(
    pool: &Db,
    spools: &[Uuid],
    filaments: &[Uuid],
    brands: &[Uuid],
) -> AppResult<Numbers> {
    Ok(Numbers {
        spools: numbers_in(pool, 0, spools).await?,
        filaments: numbers_in(pool, 1, filaments).await?,
        vendors: numbers_in(pool, 2, brands).await?,
    })
}

/// The filament a number stands for, if it still exists.
pub async fn filament_by_number(pool: &Db, number: i64) -> AppResult<Option<Uuid>> {
    Ok(pool
        .scalar_opt(q("SELECT filament_id FROM spoolman_filament_ids WHERE id = $1").bind(number))
        .await?)
}

/// The brand a number stands for, if it still exists.
pub async fn brand_by_number(pool: &Db, number: i64) -> AppResult<Option<Uuid>> {
    Ok(pool
        .scalar_opt(q("SELECT brand_id FROM spoolman_vendor_ids WHERE id = $1").bind(number))
        .await?)
}

/// The spool a number stands for, if it still exists.
pub async fn spool_by_number(pool: &Db, number: i64) -> AppResult<Option<Uuid>> {
    Ok(pool
        .scalar_opt(q("SELECT spool_id FROM spoolman_spool_ids WHERE id = $1").bind(number))
        .await?)
}

// ---------------------------------------------------------------------------
// What a spool's filament is, beyond the spool list
// ---------------------------------------------------------------------------

/// A filament's fields that Spoolman shows and the spool list doesn't have.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct FilamentExtra {
    pub id: Uuid,
    pub created_at: DateTime<Utc>,
    #[sqlx(try_from = "OptDec")]
    pub nominal_weight_g: Option<Decimal>,
    #[sqlx(try_from = "OptDec")]
    pub typical_tare_g: Option<Decimal>,
    pub nozzle_temp_min_c: Option<i16>,
    pub nozzle_temp_max_c: Option<i16>,
    pub bed_temp_min_c: Option<i16>,
    pub bed_temp_max_c: Option<i16>,
    pub brand_created_at: DateTime<Utc>,
}

pub async fn filament_extras(pool: &Db, ids: &[Uuid]) -> AppResult<HashMap<Uuid, FilamentExtra>> {
    let mut unique = ids.to_vec();
    unique.sort_unstable();
    unique.dedup();
    let mut out = HashMap::new();
    for chunk in unique.chunks(CHUNK) {
        let mut query = q(format!(
            "SELECT f.id, f.created_at, f.nominal_weight_g, f.typical_tare_g, \
                    f.nozzle_temp_min_c, f.nozzle_temp_max_c, f.bed_temp_min_c, \
                    f.bed_temp_max_c, b.created_at AS brand_created_at \
             FROM filaments f JOIN brands b ON b.id = f.brand_id WHERE f.id IN ({})",
            marks(1, chunk.len())
        ));
        for id in chunk {
            query = query.bind(*id);
        }
        let rows: Vec<FilamentExtra> = pool.all(query).await?;
        out.extend(rows.into_iter().map(|f| (f.id, f)));
    }
    Ok(out)
}

/// A filament as the Spoolman API lists it, with its brand.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct ListedFilament {
    pub id: Uuid,
    pub created_at: DateTime<Utc>,
    pub brand_id: Uuid,
    pub brand_name: String,
    pub brand_created_at: DateTime<Utc>,
    pub material_code: String,
    pub product_name: Option<String>,
    pub color_name: String,
    pub color_hex: Option<String>,
    pub color_hex_secondary: Option<String>,
    #[sqlx(try_from = "Option<String>")]
    pub extra_color_hexes: ExtraColors,
    pub multi_color: Option<MultiColor>,
    pub finish: Option<Finish>,
    #[sqlx(try_from = "crate::db::Dec")]
    pub diameter_mm: Decimal,
    /// The filament's density, else its material's.
    #[sqlx(try_from = "OptDec")]
    pub density_g_cm3: Option<Decimal>,
    #[sqlx(try_from = "OptDec")]
    pub nominal_weight_g: Option<Decimal>,
    #[sqlx(try_from = "OptDec")]
    pub typical_tare_g: Option<Decimal>,
    pub nozzle_temp_min_c: Option<i16>,
    pub nozzle_temp_max_c: Option<i16>,
    pub bed_temp_min_c: Option<i16>,
    pub bed_temp_max_c: Option<i16>,
}

/// The filaments `me` sees through the Spoolman API: their own, and those
/// of the spools shared with them. Only `id`, when given.
pub async fn listed_filaments(
    pool: &Db,
    me: Uuid,
    id: Option<Uuid>,
) -> AppResult<Vec<ListedFilament>> {
    let sql = format!(
        "SELECT f.id, f.created_at, f.brand_id, b.name AS brand_name, \
                b.created_at AS brand_created_at, m.code AS material_code, f.product_name, \
                f.color_name, f.color_hex, f.color_hex_secondary, f.extra_color_hexes, \
                f.multi_color, f.finish, f.diameter_mm, \
                coalesce(f.density_g_cm3, m.density_g_cm3) AS density_g_cm3, \
                f.nominal_weight_g, f.typical_tare_g, f.nozzle_temp_min_c, \
                f.nozzle_temp_max_c, f.bed_temp_min_c, f.bed_temp_max_c \
         FROM filaments f \
         JOIN brands b ON b.id = f.brand_id \
         JOIN materials m ON m.id = f.material_id \
         WHERE ($2 IS NULL OR f.id = $2) \
           AND (f.owner_id = $1 OR EXISTS (SELECT 1 FROM spools s \
                WHERE s.filament_id = f.id AND {})) \
         ORDER BY f.created_at, f.id",
        spool_visible("s.owner_id", "s.location_id", "$1")
    );
    Ok(pool.all(q(sql).bind(me).bind(id)).await?)
}

/// When filament last came off each spool (a print or a deduction).
pub async fn last_used(pool: &Db, spools: &[Uuid]) -> AppResult<HashMap<Uuid, DateTime<Utc>>> {
    let mut unique = spools.to_vec();
    unique.sort_unstable();
    unique.dedup();
    let mut out = HashMap::new();
    for chunk in unique.chunks(CHUNK) {
        let mut query = q(format!(
            "SELECT spool_id, max(created_at) FROM spool_weight_events \
             WHERE kind IN ('print', 'quick_adjust') AND delta_g < 0 AND spool_id IN ({}) \
             GROUP BY spool_id",
            marks(1, chunk.len())
        ));
        for id in chunk {
            query = query.bind(*id);
        }
        let rows: Vec<(Uuid, DateTime<Utc>)> = pool.all(query).await?;
        out.extend(rows);
    }
    Ok(out)
}

/// When each of the spools' tags was linked, by spool and UID: Spoolman's
/// tags say when they were added.
pub async fn tag_times(
    pool: &Db,
    spools: &[Uuid],
) -> AppResult<HashMap<(Uuid, String), DateTime<Utc>>> {
    let mut unique = spools.to_vec();
    unique.sort_unstable();
    unique.dedup();
    let mut out = HashMap::new();
    for chunk in unique.chunks(CHUNK) {
        let mut query = q(format!(
            "SELECT spool_id, uid, created_at FROM spool_tags WHERE spool_id IN ({})",
            marks(1, chunk.len())
        ));
        for id in chunk {
            query = query.bind(*id);
        }
        let rows: Vec<(Uuid, String, DateTime<Utc>)> = pool.all(query).await?;
        out.extend(rows.into_iter().map(|(s, u, t)| ((s, u), t)));
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// Filament a printer used
// ---------------------------------------------------------------------------

/// Whether the spool is in a slot of a printer that Rollcall follows (its
/// connection is on). Rollcall logs that printer's prints by itself, so
/// what the printer also reports through the Spoolman API would count the
/// same filament twice.
pub async fn in_followed_printer(pool: &Db, spool: Uuid) -> AppResult<bool> {
    Ok(pool
        .scalar(
            q("SELECT EXISTS (SELECT 1 FROM printer_slots ps \
                 JOIN printer_connections pc ON pc.printer_id = ps.printer_id \
                 WHERE ps.spool_id = $1 AND pc.enabled = $2)")
            .bind(spool)
            .bind(true),
        )
        .await?)
}

/// The note on the weight log's line for filament a printer reported.
pub const USED_NOTE: &str = "Used by a printer, as it reported through the Spoolman API";

/// Reports of one print come every few seconds. One that comes within this
/// long of the last is added to its line in the weight log, so a print
/// makes one line, not hundreds.
const SAME_RUN: chrono::Duration = chrono::Duration::minutes(15);

/// Weights are kept to hundredths of a gram, and a report every few
/// seconds is often less. What's under a hundredth waits here, per spool,
/// until the next report makes it up, so small reports aren't lost to
/// rounding. (A restart loses at most a hundredth of a gram a spool.)
static CARRY: LazyLock<Mutex<HashMap<Uuid, Decimal>>> = LazyLock::new(Mutex::default);

/// What to take now, in whole hundredths, out of `grams` and what was
/// carried for the spool; the rest is carried on.
fn with_carry(spool: Uuid, grams: Decimal) -> Decimal {
    let mut carry = CARRY.lock().unwrap_or_else(|p| p.into_inner());
    let total = grams + carry.get(&spool).copied().unwrap_or_default();
    let take = total.trunc_with_scale(2);
    let rest = total - take;
    if rest.is_zero() {
        carry.remove(&spool);
    } else {
        carry.insert(spool, rest);
    }
    take
}

#[derive(sqlx::FromRow)]
struct Remaining {
    #[sqlx(try_from = "crate::db::Dec")]
    remaining_weight_g: Decimal,
}

/// What [`use_filament`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Used {
    /// Nothing: the spool is in a printer Rollcall follows, which logs it.
    Skipped,
    /// Nothing yet: less than a hundredth of a gram, carried to the next.
    Carried,
    /// Nothing: the spool is used up already.
    Empty,
    /// Taken off, on a new line of the weight log.
    Started,
    /// Taken off, added to the line of the reports just before.
    Added,
}

/// Takes `grams` a printer reported using off the spool, never below 0,
/// and logs it as a deduction the usage stats count. `me` must be able to
/// change the spool.
pub async fn use_filament(pool: &Db, me: Uuid, spool: Uuid, grams: Decimal) -> AppResult<Used> {
    spools::require_edit(pool, me, spool).await?;
    if in_followed_printer(pool, spool).await? {
        return Ok(Used::Skipped);
    }
    let remaining: Option<Remaining> = pool
        .opt(q("SELECT remaining_weight_g FROM spools WHERE id = $1").bind(spool))
        .await?;
    if remaining.is_none_or(|r| r.remaining_weight_g <= Decimal::ZERO) {
        return Ok(Used::Empty);
    }
    let take = with_carry(spool, grams);
    if take.is_zero() {
        return Ok(Used::Carried);
    }
    let mut tx = pool.begin().await?;
    let event = spools::adjust_weight_in(
        &mut tx,
        spool,
        WeightAdjustment {
            kind: WeightEventKind::QuickAdjust,
            delta_g: Some(-take),
            gross_reading_g: None,
            print_name: None,
            note: Some(USED_NOTE.into()),
            undoes: None,
            allow_empty: None,
            measured: Measured::BySlicer,
        },
    )
    .await?;
    let used = match last_run(&mut tx, &event).await? {
        Some(run) => {
            add_to_run(&mut tx, run, &event).await?;
            Used::Added
        }
        None => {
            snapshots::other_use(&mut tx, &event).await?;
            Used::Started
        }
    };
    tx.commit().await?;
    Ok(used)
}

const EVENT_COLUMNS: &str = "id, spool_id, kind, delta_g, weight_after_g, gross_reading_g, \
                             print_name, note, created_at";

/// The spool's line just before `event`, when it's a printer's report from
/// less than [`SAME_RUN`] ago.
async fn last_run(tx: &mut Tx, event: &WeightEvent) -> AppResult<Option<i64>> {
    let before: Option<WeightEvent> = tx
        .opt(
            q(format!(
                "SELECT {EVENT_COLUMNS} FROM spool_weight_events \
                 WHERE spool_id = $1 AND id < $2 ORDER BY id DESC LIMIT 1"
            ))
            .bind(event.spool_id)
            .bind(event.id),
        )
        .await?;
    Ok(before
        .filter(|b| {
            b.kind == WeightEventKind::QuickAdjust
                && b.note.as_deref() == Some(USED_NOTE)
                && b.created_at > event.created_at - SAME_RUN
        })
        .map(|b| b.id))
}

/// Folds `event` into the line `run`: its grams are added, and the line
/// says what was left after it and when. The usage stats' row for the line
/// is written again with the new total.
async fn add_to_run(tx: &mut Tx, run: i64, event: &WeightEvent) -> AppResult<()> {
    tx.run(
        q(
            "UPDATE spool_weight_events SET delta_g = delta_g + $2, weight_after_g = $3, \
           created_at = $4 WHERE id = $1",
        )
        .bind(run)
        .bind(event.delta_g)
        .bind(event.weight_after_g)
        .bind(event.created_at),
    )
    .await?;
    tx.run(q("DELETE FROM spool_weight_events WHERE id = $1").bind(event.id))
        .await?;
    tx.run(q("DELETE FROM other_use WHERE weight_event_id = $1").bind(run))
        .await?;
    let merged: WeightEvent = tx
        .one(
            q(format!(
                "SELECT {EVENT_COLUMNS} FROM spool_weight_events WHERE id = $1"
            ))
            .bind(run),
        )
        .await?;
    snapshots::other_use(tx, &merged).await?;
    Ok(())
}

// ---------------------------------------------------------------------------
// NFC tags
// ---------------------------------------------------------------------------

/// Makes `uids` (normalized) the spool's NFC tags: each is put on it, taken
/// off another of the owner's spools if it's there (which `me` must be able
/// to change too), and the spool's other tags come off. All or nothing.
/// A change to a spool's tags through the Spoolman API's `PATCH`.
#[derive(Debug, Default)]
pub struct TagChange {
    /// `card_uids`: the whole list, which becomes the spool's tags.
    pub list: Option<Vec<String>>,
    /// `nfc_id`: one tag to link and make the newest (`Some(Some)`), or the
    /// newest to take off (`Some(None)`).
    pub newest: Option<Option<String>>,
}

/// Changes a spool's tags, all at once or not at all: a tag on a spool
/// `me` can't change (403), or more than `max` tags in the end (400),
/// leaves them as they were. `list` comes first, then `newest`.
pub async fn change_tags(
    pool: &Db,
    me: Uuid,
    spool: Uuid,
    change: &TagChange,
    max: usize,
) -> AppResult<()> {
    let owner = spools::require_edit(pool, me, spool).await?;
    // Written at the same moment by another request, the rows are there on
    // the second try.
    match try_change_tags(pool, me, owner, spool, change, max).await {
        Err(AppError::Database(sqlx::Error::Database(db)))
            if db.kind() == sqlx::error::ErrorKind::UniqueViolation =>
        {
            try_change_tags(pool, me, owner, spool, change, max).await
        }
        other => other,
    }
}

async fn try_change_tags(
    pool: &Db,
    me: Uuid,
    owner: Uuid,
    spool: Uuid,
    change: &TagChange,
    max: usize,
) -> AppResult<()> {
    // It reads the tags and then writes them: on SQLite it must hold the
    // write lock from the start, or a write by another request in between
    // makes it fail at once ("database is locked") instead of waiting.
    let mut tx = pool.begin_write().await?;
    if let Some(uids) = &change.list {
        for uid in uids {
            spool_tags::put(&mut tx, me, owner, spool, uid).await?;
        }
        let on: Vec<String> = tx
            .column(q("SELECT uid FROM spool_tags WHERE spool_id = $1").bind(spool))
            .await?;
        for uid in on.iter().filter(|u| !uids.contains(u)) {
            tx.run(
                q("DELETE FROM spool_tags WHERE spool_id = $1 AND uid = $2")
                    .bind(spool)
                    .bind(uid),
            )
            .await?;
        }
    }
    match &change.newest {
        Some(Some(uid)) => {
            spool_tags::put(&mut tx, me, owner, spool, uid).await?;
            // The newest, after every other tag of the spool's: tags are
            // read oldest first (by time, then UID), and a time can be the
            // same as another's when both were written together.
            let times = times_on(&mut tx, spool).await?;
            let mine = times.iter().find(|(u, _)| u == uid).map(|(_, t)| *t);
            let latest = times
                .iter()
                .filter(|(u, _)| u != uid)
                .map(|(_, t)| *t)
                .max();
            if let Some(latest) = latest
                && mine.is_none_or(|m| m <= latest)
            {
                let at = now().max(latest + chrono::Duration::milliseconds(1));
                tx.run(
                    q("UPDATE spool_tags SET created_at = $1 WHERE spool_id = $2 AND uid = $3")
                        .bind(at)
                        .bind(spool)
                        .bind(uid),
                )
                .await?;
            }
        }
        Some(None) => {
            let times = times_on(&mut tx, spool).await?;
            if let Some((uid, _)) = times.iter().max_by(|a, b| (a.1, &a.0).cmp(&(b.1, &b.0))) {
                tx.run(
                    q("DELETE FROM spool_tags WHERE spool_id = $1 AND uid = $2")
                        .bind(spool)
                        .bind(uid),
                )
                .await?;
            }
        }
        None => {}
    }
    if times_on(&mut tx, spool).await?.len() > max {
        return Err(AppError::BadRequest(format!(
            "A spool can have at most {max} NFC cards."
        )));
    }
    tx.commit().await?;
    Ok(())
}

/// The spool's tags, with when each was linked.
async fn times_on(tx: &mut Tx, spool: Uuid) -> AppResult<Vec<(String, DateTime<Utc>)>> {
    Ok(tx
        .all(q("SELECT uid, created_at FROM spool_tags WHERE spool_id = $1").bind(spool))
        .await?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    #[test]
    fn hashes_compare_whole() {
        assert!(same(b"abc", b"abc"));
        assert!(!same(b"abc", b"abd"));
        assert!(!same(b"abc", b"ab"));
    }

    #[test]
    fn what_rounds_away_is_carried_to_the_next_report() {
        let spool = Uuid::new_v4();
        assert_eq!(with_carry(spool, dec!(0.004)), dec!(0));
        assert_eq!(with_carry(spool, dec!(0.004)), dec!(0));
        // 0.012 in all: a hundredth now, 0.002 waits.
        assert_eq!(with_carry(spool, dec!(0.004)), dec!(0.01));
        assert_eq!(with_carry(spool, dec!(1.238)), dec!(1.24));
        assert!(!CARRY.lock().unwrap().contains_key(&spool));
    }
}
