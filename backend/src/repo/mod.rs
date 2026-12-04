//! All SQL lives here. Queries are written once in SQL that PostgreSQL,
//! SQLite and MySQL/MariaDB all run (see `crate::db`); the API tests run
//! against each of them.

pub mod accounts;
pub mod activity;
pub mod ai;
pub mod barcodes;
pub mod connections;
pub mod custom;
pub mod equipment;
pub mod filaments;
pub mod hueforge;
pub mod humidity;
pub mod labels;
pub mod library;
pub mod lookups;
pub mod notifications;
pub mod photos;
pub mod power;
pub mod prints;
pub mod projects;
pub mod reorder;
pub mod scale;
pub mod settings;
pub mod spool_csv;
pub mod spools;
pub mod stats;
pub mod tuned;

/// Turns user text into a lowercase `LIKE` pattern for [`crate::db::ilike`],
/// escaping the wildcards it contains with `!`.
pub(crate) fn contains_pattern(input: &str) -> Option<String> {
    let t = input.trim();
    if t.is_empty() {
        return None;
    }
    let escaped = t
        .to_lowercase()
        .replace('!', "!!")
        .replace('%', "!%")
        .replace('_', "!_");
    Some(format!("%{escaped}%"))
}

/// SQL for what account `me` may do with a spool: 'owner', 'edit', 'view',
/// or NULL when it can't see the spool.
pub(crate) fn spool_access(owner: &str, location: &str, me: &str) -> String {
    format!(
        "(CASE WHEN {owner} = {me} THEN 'owner' ELSE \
         (SELECT ls.access FROM location_shares ls \
          WHERE ls.location_id = {location} AND ls.user_id = {me}) END)"
    )
}
