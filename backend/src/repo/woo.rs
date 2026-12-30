//! An account's WooCommerce store, as saved. The key's secret is kept like
//! other saved secrets: encrypted when `SECRET_KEY` is set, and opened here.

use crate::{
    db::{Db, now, q, upsert},
    error::AppResult,
    models::WooStatus,
};
use chrono::{DateTime, Utc};
use uuid::Uuid;

/// An account's row, its secret opened. Never sent to a browser.
#[derive(Clone, sqlx::FromRow)]
pub struct Stored {
    pub owner_id: Uuid,
    pub store_url: String,
    pub store_name: Option<String>,
    pub consumer_key: String,
    /// None after a restore without `SECRET_KEY`.
    pub consumer_secret: Option<String>,
    pub auto_sync: bool,
    pub synced_until: Option<DateTime<Utc>>,
    pub synced_at: Option<DateTime<Utc>>,
    pub last_error: Option<String>,
}

const COLUMNS: &str = "owner_id, store_url, store_name, consumer_key, consumer_secret, \
                       auto_sync, synced_until, synced_at, last_error";

pub async fn get(pool: &Db, me: Uuid) -> AppResult<Option<Stored>> {
    let row: Option<Stored> = pool
        .opt(
            q(format!(
                "SELECT {COLUMNS} FROM woo_accounts WHERE owner_id = $1"
            ))
            .bind(me),
        )
        .await?;
    Ok(row.map(|mut s| {
        s.consumer_secret = crate::secrets::open_opt(s.consumer_secret);
        s
    }))
}

pub async fn status(pool: &Db, me: Uuid) -> AppResult<WooStatus> {
    Ok(get(pool, me)
        .await?
        .map(|s| WooStatus {
            key_ending: s
                .consumer_key
                .get(s.consumer_key.len().saturating_sub(7)..)
                .map(Into::into),
            connected: s.consumer_secret.is_some(),
            store_url: Some(s.store_url),
            store_name: s.store_name,
            auto_sync: s.auto_sync,
            synced_at: s.synced_at,
            last_error: s.last_error,
        })
        .unwrap_or_default())
}

/// The accounts whose orders are read on the schedule.
pub async fn to_sync(pool: &Db) -> AppResult<Vec<Uuid>> {
    let rows: Vec<(Uuid,)> = pool
        .all(q("SELECT owner_id FROM woo_accounts \
             WHERE auto_sync AND consumer_secret IS NOT NULL"))
        .await?;
    Ok(rows.into_iter().map(|(id,)| id).collect())
}

/// Saves a store and the key to it. `from_start` forgets how far its orders
/// were read, for another store.
pub async fn save(pool: &Db, s: &Stored, from_start: bool) -> AppResult<()> {
    let sql = upsert(
        pool.backend(),
        "INSERT INTO woo_accounts (owner_id, store_url, store_name, consumer_key, \
                                   consumer_secret, auto_sync, created_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7)",
        "owner_id",
        &[
            "store_url",
            "store_name",
            "consumer_key",
            "consumer_secret",
            "auto_sync",
        ],
    );
    pool.run(
        q(sql)
            .bind(s.owner_id)
            .bind(&s.store_url)
            .bind(&s.store_name)
            .bind(&s.consumer_key)
            .bind(crate::secrets::seal_opt(s.consumer_secret.clone()))
            .bind(s.auto_sync)
            .bind(now()),
    )
    .await?;
    if from_start {
        pool.run(
            q(
                "UPDATE woo_accounts SET synced_until = NULL, synced_at = NULL, last_error = NULL \
               WHERE owner_id = $1",
            )
            .bind(s.owner_id),
        )
        .await?;
    }
    Ok(())
}

/// How a read of the orders went: `until` is the newest change it saw. Only
/// for the store it was of: another one may have been saved meanwhile.
pub async fn synced(
    pool: &Db,
    s: &Stored,
    until: Option<DateTime<Utc>>,
    error: Option<&str>,
) -> AppResult<()> {
    pool.run(
        q("UPDATE woo_accounts SET synced_at = $3, last_error = $4, \
           synced_until = coalesce($5, synced_until) WHERE owner_id = $1 AND store_url = $2")
        .bind(s.owner_id)
        .bind(&s.store_url)
        .bind(now())
        .bind(error)
        .bind(until),
    )
    .await?;
    Ok(())
}

pub async fn delete(pool: &Db, me: Uuid) -> AppResult<()> {
    pool.run(q("DELETE FROM woo_accounts WHERE owner_id = $1").bind(me))
        .await?;
    Ok(())
}
