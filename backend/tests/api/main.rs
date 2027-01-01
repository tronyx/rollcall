//! End-to-end API tests. Each test gets a fresh database with the migrations
//! applied, on the server `TEST_DATABASE_URL` (or `DATABASE_URL`) names:
//!
//! - `postgres://user:pass@host/` or `mysql://user:pass@host/`: a new database
//!   `rc_test_<random>` on that server, so the user needs CREATE DATABASE.
//! - `sqlite:` (anything after the colon is ignored): a new file in this
//!   run's folder (see [`run_dir`]).
//!
//! CI runs them once for each backend.

#[path = "../common/mod.rs"]
mod common;
pub(crate) use common::*;

mod auth;
mod backups;
mod bambu_pinning;
mod bambu_ran_out;
mod care;
mod connector_connections;
mod connector_slices;
mod connectors;
mod costs;
mod credits;
mod customer_import;
mod dialing;
mod discovery;
mod dryers;
mod duplicate;
mod equipment;
mod etsy;
mod filaments;
mod import_export;
mod invoice_numbers;
mod jobs;
mod library;
mod locations;
mod logging;
mod maintenance;
mod misc;
mod notifications;
mod openapi;
mod order_import;
mod order_lists;
mod order_skus;
mod orders;
mod paging;
mod parcels;
mod photos;
mod print_suggestions;
mod printers;
mod printers_bambu;
mod prints;
mod products;
mod promised;
mod queue;
mod queue_orders;
mod quote_links;
mod rates;
mod real_connector;
mod retention;
mod security;
mod sharing;
mod shelf;
mod ship_with_tracking;
mod shop_invites;
mod shop_members;
mod split_slots;
mod spool_tags;
mod spoolman;
mod spools;
mod stats;
mod stock;
mod stocktake;
mod tax;
mod tax_orders;
mod tax_report;
mod tunnel;

/// A copy of the MySQL template is the same as the template, which is a
/// database migrated the usual way: the same tables, each made the same way,
/// with the same rows. (Two databases migrated apart can't be compared row
/// for row: the seed rows get random ids and the time they were made.)
/// Elsewhere there's no template, and this has nothing to check.
#[tokio::test]
async fn a_copied_database_is_the_migrated_template() {
    use sqlx::Connection;
    let (copied, backend) = new_database(None).await;
    if backend != rollcall::db::Backend::MySql {
        return;
    }
    let template = MySqlTemplate::get().await;
    template.copy_to(&copied).await;
    let mut migrated = url::Url::parse(&copied).unwrap();
    migrated.set_path(&template.database);

    // Each table's definition, with the next AUTO_INCREMENT value left out,
    // and its rows' values, one hash a row, sorted. (Not CHECKSUM TABLE: it
    // reads how a row is stored, and a column added since a row was written
    // can be stored differently with the same value.)
    async fn describe(url: &str) -> Vec<(String, String, Vec<String>)> {
        let mut c = sqlx::MySqlConnection::connect(url).await.unwrap();
        let names: Vec<String> = sqlx::query_scalar(
            "SELECT table_name FROM information_schema.tables \
             WHERE table_schema = DATABASE() ORDER BY table_name",
        )
        .fetch_all(&mut c)
        .await
        .unwrap();
        let auto = regex::Regex::new(r" AUTO_INCREMENT=\d+").unwrap();
        let mut out = Vec::new();
        for name in names {
            let (_, create): (String, String) =
                sqlx::query_as(sqlx::AssertSqlSafe(format!("SHOW CREATE TABLE `{name}`")))
                    .fetch_one(&mut c)
                    .await
                    .unwrap();
            let columns: Vec<String> = sqlx::query_scalar(
                "SELECT column_name FROM information_schema.columns \
                 WHERE table_schema = DATABASE() AND table_name = ? \
                 ORDER BY ordinal_position",
            )
            .bind(&name)
            .fetch_all(&mut c)
            .await
            .unwrap();
            let values = columns
                .iter()
                .map(|c| format!("IFNULL(HEX(CAST(`{c}` AS BINARY)), 'NULL')"))
                .collect::<Vec<_>>()
                .join(", ");
            let mut rows: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                "SELECT MD5(CONCAT_WS('|', {values})) FROM `{name}`"
            )))
            .fetch_all(&mut c)
            .await
            .unwrap();
            rows.sort();
            out.push((name, auto.replace_all(&create, "").into_owned(), rows));
        }
        c.close().await.unwrap();
        out
    }
    let copied = describe(&copied).await;
    let migrated = describe(migrated.as_str()).await;
    assert!(migrated.len() > 50, "{} tables", migrated.len());
    let names =
        |d: &[(String, String, Vec<String>)]| d.iter().map(|t| t.0.clone()).collect::<Vec<_>>();
    assert_eq!(names(&copied), names(&migrated));
    let differ: Vec<_> = copied
        .iter()
        .zip(&migrated)
        .filter(|(c, m)| c != m)
        .map(|(c, m)| {
            format!(
                "{}:\n  copied:   {:?}\n  migrated: {:?}",
                m.0,
                (&c.1, &c.2),
                (&m.1, &m.2)
            )
        })
        .collect();
    assert!(
        differ.is_empty(),
        "{} tables differ:\n{}",
        differ.len(),
        differ.join("\n")
    );
}
