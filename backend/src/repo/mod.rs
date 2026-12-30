//! All SQL lives here. Queries are written once in SQL that PostgreSQL,
//! SQLite and MySQL/MariaDB all run (see `crate::db`); the API tests run
//! against each of them.

pub mod accounts;
pub mod activity;
pub mod ai;
pub mod barcodes;
pub mod connections;
pub mod custom;
pub mod dryers;
pub mod drying;
pub mod equipment;
pub mod etsy;
pub mod filaments;
pub mod helpers;
pub mod hueforge;
pub mod humidity;
pub mod jobs;
pub mod labels;
pub mod library;
pub mod logging;
pub mod lookups;
pub mod maintenance;
pub mod metrics;
pub mod mqtt_inputs;
pub mod notifications;
pub mod orders;
pub mod page;
pub mod photos;
pub mod power;
pub mod prices;
pub mod prints;
pub mod projects;
pub mod queue;
pub mod rates;
pub mod reorder;
pub mod retention;
pub mod scale;
pub mod settings;
pub mod snapshots;
pub mod spool_csv;
pub mod spool_page;
pub mod spool_tags;
pub mod spoolman;
pub mod spools;
pub mod stats;
pub mod storage;
pub mod stripe;
pub mod tuned;
pub mod wear;
pub mod woo;

/// Asks the database for nothing, to learn whether it answers: for the
/// health check.
pub async fn ping(pool: &crate::db::Db) -> Result<(), sqlx::Error> {
    pool.run(crate::db::q("SELECT 1")).await.map(|_| ())
}

/// The database server's own version, for Settings › About. None when it
/// won't say.
pub async fn database_version(pool: &crate::db::Db) -> Option<String> {
    use crate::db::Backend;
    let sql = match pool.backend() {
        Backend::Postgres => "SHOW server_version",
        Backend::Sqlite => "SELECT sqlite_version()",
        Backend::MySql => "SELECT VERSION()",
    };
    pool.scalar::<String>(crate::db::q(sql))
        .await
        .ok()
        .map(|v| v.split_whitespace().next().unwrap_or(&v).to_string())
}

/// The longest search text, in characters, that [`contains_pattern`] uses.
pub(crate) const SEARCH_CHARS: usize = 100;

/// Turns user text into the pattern [`crate::db::ilike`] takes on
/// `backend`: on SQLite a case-blind regular expression, elsewhere a
/// lowercase `LIKE` pattern. Either way the text is matched as typed:
/// `LIKE`'s wildcards are escaped with `!`, a regex's special characters
/// with a backslash. Only the first [`SEARCH_CHARS`] characters count: on
/// SQLite each pattern is a regex compiled for every place it is used, and
/// a long one costs time or fails to compile.
pub(crate) fn contains_pattern(backend: crate::db::Backend, input: &str) -> Option<String> {
    let t = input.trim();
    if t.is_empty() {
        return None;
    }
    let t = match t.char_indices().nth(SEARCH_CHARS) {
        Some((end, _)) => &t[..end],
        None => t,
    };
    if backend == crate::db::Backend::Sqlite {
        return Some(format!("(?i){}", regex::escape(t)));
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
///
/// `owner` and `location` are the spool's columns and must carry the spool
/// table's alias (`s.owner_id`, `s.location_id`). A bare `location_id`
/// would bind to `location_shares` inside the subquery and compare the
/// share with itself, so every share the account holds would match every
/// spool; that is refused here rather than left to review.
///
/// The subquery returns at most one row: `location_shares` has the primary
/// key `(location_id, user_id)` and both are fixed by the comparison.
pub fn spool_access(owner: &str, location: &str, me: &str) -> String {
    assert!(
        is_qualified(owner) && is_qualified(location),
        "spool_access needs table-qualified columns, got {owner:?} and {location:?}"
    );
    format!(
        "(CASE WHEN {owner} = {me} THEN 'owner' ELSE \
         (SELECT ls.access FROM location_shares ls \
          WHERE ls.location_id = {location} AND ls.user_id = {me}) END)"
    )
}

/// SQL that is true for the spools account `me` can see: its own, and those
/// in locations shared with it. The same spools `spool_access` gives an
/// access for, but in a form the indexes on `spools.owner_id`,
/// `spools.location_id` and `location_shares.user_id` serve, so a list
/// doesn't read every account's spools. Columns as for `spool_access`.
pub fn spool_visible(owner: &str, location: &str, me: &str) -> String {
    shared_with(owner, location, me, "")
}

/// SQL that is true for the spools account `me` may change: its own, and
/// those in locations shared with it to edit. `spool_access` in
/// `('owner', 'edit')`, in a form the indexes serve.
pub fn spool_editable(owner: &str, location: &str, me: &str) -> String {
    shared_with(owner, location, me, " AND ls.access = 'edit'")
}

fn shared_with(owner: &str, location: &str, me: &str, and: &str) -> String {
    assert!(
        is_qualified(owner) && is_qualified(location),
        "spool filters need table-qualified columns, got {owner:?} and {location:?}"
    );
    format!(
        "({owner} = {me} OR {location} IN \
         (SELECT ls.location_id FROM location_shares ls WHERE ls.user_id = {me}{and}))"
    )
}

/// Whether the spool `s` is low on stock, with the owner's settings joined as
/// `st`. It goes by everything its owner has left of that filament, so a spool
/// taken out of a group, or one of several entries of the same filament,
/// isn't low while the others make up the weight.
pub(crate) const LOW_STOCK: &str = "(s.status NOT IN ('empty', 'archived') \
     AND (SELECT sum(lo.remaining_weight_g) FROM spools lo \
          WHERE lo.owner_id = s.owner_id AND lo.filament_id = s.filament_id \
            AND lo.status NOT IN ('empty', 'archived')) < st.low_stock_threshold_g)";

/// `alias.column`, where the alias isn't the one the share subquery uses.
fn is_qualified(column: &str) -> bool {
    column
        .split_once('.')
        .is_some_and(|(table, name)| !table.is_empty() && table != "ls" && !name.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_search_word_is_cut_to_its_first_characters() {
        let long = "é".repeat(SEARCH_CHARS + 50);
        let sqlite = contains_pattern(crate::db::Backend::Sqlite, &long).unwrap();
        assert_eq!(sqlite, format!("(?i){}", "é".repeat(SEARCH_CHARS)));
        let like = contains_pattern(crate::db::Backend::Postgres, &long).unwrap();
        assert_eq!(like, format!("%{}%", "é".repeat(SEARCH_CHARS)));
        let short = contains_pattern(crate::db::Backend::MySql, " PLA+ ").unwrap();
        assert_eq!(short, "%pla+%");
    }

    #[test]
    fn spool_access_compares_the_share_with_the_spool() {
        let sql = spool_access("s.owner_id", "s.location_id", "$2");
        assert!(sql.contains("ls.location_id = s.location_id AND ls.user_id = $2"));
        assert!(sql.contains("WHEN s.owner_id = $2 THEN 'owner'"));
    }

    #[test]
    #[should_panic(expected = "table-qualified")]
    fn spool_access_refuses_a_bare_location_column() {
        spool_access("s.owner_id", "location_id", "$2");
    }

    #[test]
    #[should_panic(expected = "table-qualified")]
    fn spool_access_refuses_the_share_tables_own_alias() {
        spool_access("s.owner_id", "ls.location_id", "$2");
    }
}
