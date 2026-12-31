//! An account's Etsy app and shop, as saved. The shared secret and the
//! tokens are kept like other saved secrets: encrypted when `SECRET_KEY` is
//! set, and opened here, so the rest of the code sees them as Etsy gave them.

use crate::{
    db::{Db, OptDec, now, q, upsert},
    error::{AppError, AppResult},
    models::{EtsyStatus, SaveEtsy},
};
use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use uuid::Uuid;

/// An account's row, secrets opened. Never sent to a browser.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Stored {
    pub owner_id: Uuid,
    pub keystring: String,
    pub shared_secret: Option<String>,
    pub access_token: Option<String>,
    pub refresh_token: Option<String>,
    pub token_expires_at: Option<DateTime<Utc>>,
    pub shop_id: Option<String>,
    pub shop_name: Option<String>,
    pub auto_sync: bool,
    pub synced_until: Option<DateTime<Utc>>,
    pub synced_at: Option<DateTime<Utc>>,
    pub last_error: Option<String>,
    #[sqlx(try_from = "OptDec")]
    pub fee_pct: Option<Decimal>,
    #[sqlx(try_from = "OptDec")]
    pub fee_item: Option<Decimal>,
}

impl Stored {
    fn opened(mut self) -> Self {
        self.shared_secret = crate::secrets::open_opt(self.shared_secret);
        self.access_token = crate::secrets::open_opt(self.access_token);
        self.refresh_token = crate::secrets::open_opt(self.refresh_token);
        self
    }

    /// Signed in to a shop.
    pub fn connected(&self) -> bool {
        self.refresh_token.is_some() && self.shop_id.is_some()
    }

    pub fn status(&self) -> EtsyStatus {
        EtsyStatus {
            keystring: Some(self.keystring.clone()),
            has_secret: self.shared_secret.is_some(),
            connected: self.connected(),
            shop_id: self.shop_id.clone(),
            shop_name: self.shop_name.clone(),
            auto_sync: self.auto_sync,
            synced_at: self.synced_at,
            last_error: self.last_error.clone(),
            fee_pct: self.fee_pct.unwrap_or_default(),
            fee_item: self.fee_item.unwrap_or_default(),
        }
    }
}

const COLUMNS: &str = "owner_id, keystring, shared_secret, access_token, refresh_token, \
                       token_expires_at, shop_id, shop_name, auto_sync, synced_until, synced_at, \
                       last_error, fee_pct, fee_item";

pub async fn get(pool: &Db, me: Uuid) -> AppResult<Option<Stored>> {
    let row: Option<Stored> = pool
        .opt(
            q(format!(
                "SELECT {COLUMNS} FROM etsy_accounts WHERE owner_id = $1"
            ))
            .bind(me),
        )
        .await?;
    Ok(row.map(Stored::opened))
}

pub async fn status(pool: &Db, me: Uuid) -> AppResult<EtsyStatus> {
    Ok(get(pool, me).await?.map(|s| s.status()).unwrap_or_default())
}

/// The accounts whose orders are read on the schedule.
pub async fn to_sync(pool: &Db) -> AppResult<Vec<Stored>> {
    let rows: Vec<Stored> = pool
        .all(q(format!(
            "SELECT {COLUMNS} FROM etsy_accounts \
             WHERE auto_sync AND refresh_token IS NOT NULL AND shop_id IS NOT NULL"
        )))
        .await?;
    Ok(rows.into_iter().map(Stored::opened).collect())
}

/// Saves the app. A different keystring is a different app: the sign-in to
/// the shop goes with the old one.
pub async fn save(pool: &Db, me: Uuid, input: &SaveEtsy) -> AppResult<EtsyStatus> {
    let keystring = input.keystring.trim();
    if keystring.is_empty()
        || keystring.len() > 100
        || !keystring.chars().all(|c| c.is_ascii_alphanumeric())
    {
        return Err(AppError::BadRequest(
            "the keystring is the letters and digits Etsy shows as your app's API key".into(),
        ));
    }
    let secret = input
        .shared_secret
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if secret.is_some_and(|s| s.len() > 200) {
        return Err(AppError::BadRequest(
            "that shared secret is too long".into(),
        ));
    }
    let fee_pct = input.fee_pct.map(|p| p.round_dp(3));
    if fee_pct.is_some_and(|p| p < Decimal::ZERO || p > Decimal::ONE_HUNDRED) {
        return Err(AppError::BadRequest("a fee is 0 to 100%".into()));
    }
    let fee_item = input
        .fee_item
        .map(|f| crate::repo::orders::money(f, "a fee"))
        .transpose()?;
    let before = get(pool, me).await?;
    let fee_pct = fee_pct.or(before.as_ref().and_then(|b| b.fee_pct));
    let fee_item = fee_item.or(before.as_ref().and_then(|b| b.fee_item));
    let same_app = before.as_ref().is_some_and(|b| b.keystring == keystring);
    let secret = match secret {
        Some(s) => Some(s.to_string()),
        None if same_app => before.as_ref().and_then(|b| b.shared_secret.clone()),
        None => None,
    };
    if secret.is_none() {
        return Err(AppError::BadRequest(
            "your app's shared secret is needed too".into(),
        ));
    }
    let sql = upsert(
        pool.backend(),
        "INSERT INTO etsy_accounts (owner_id, keystring, shared_secret, auto_sync, created_at, \
                                    fee_pct, fee_item) \
         VALUES ($1, $2, $3, $4, $5, $6, $7)",
        "owner_id",
        &[
            "keystring",
            "shared_secret",
            "auto_sync",
            "fee_pct",
            "fee_item",
        ],
    );
    pool.run(
        q(sql)
            .bind(me)
            .bind(keystring)
            .bind(crate::secrets::seal_opt(secret))
            .bind(input.auto_sync)
            .bind(now())
            .bind(fee_pct)
            .bind(fee_item),
    )
    .await?;
    if !same_app {
        signed_out(pool, me, None).await?;
    }
    status(pool, me).await
}

/// Keeps the sign-in Etsy gave.
pub async fn set_tokens(
    pool: &Db,
    me: Uuid,
    access: &str,
    refresh: &str,
    expires_at: DateTime<Utc>,
) -> AppResult<()> {
    pool.run(
        q(
            "UPDATE etsy_accounts SET access_token = $2, refresh_token = $3, \
           token_expires_at = $4 WHERE owner_id = $1",
        )
        .bind(me)
        .bind(crate::secrets::seal(access))
        .bind(crate::secrets::seal(refresh))
        .bind(expires_at),
    )
    .await?;
    Ok(())
}

pub async fn set_shop(pool: &Db, me: Uuid, shop_id: &str, shop_name: &str) -> AppResult<()> {
    pool.run(
        q(
            "UPDATE etsy_accounts SET shop_id = $2, shop_name = $3, last_error = NULL \
           WHERE owner_id = $1",
        )
        .bind(me)
        .bind(shop_id)
        .bind(shop_name),
    )
    .await?;
    Ok(())
}

/// Forgets the sign-in (the app stays), noting why when Etsy ended it.
pub async fn signed_out(pool: &Db, me: Uuid, why: Option<&str>) -> AppResult<()> {
    pool.run(
        q(
            "UPDATE etsy_accounts SET access_token = NULL, refresh_token = NULL, \
           token_expires_at = NULL, shop_id = NULL, shop_name = NULL, synced_until = NULL, \
           last_error = $2 WHERE owner_id = $1",
        )
        .bind(me)
        .bind(why),
    )
    .await?;
    Ok(())
}

/// How a read of the orders went: `until` is the newest change it saw.
pub async fn synced(
    pool: &Db,
    me: Uuid,
    until: Option<DateTime<Utc>>,
    error: Option<&str>,
) -> AppResult<()> {
    pool.run(
        q("UPDATE etsy_accounts SET synced_at = $2, last_error = $3, \
           synced_until = coalesce($4, synced_until) WHERE owner_id = $1")
        .bind(me)
        .bind(now())
        .bind(error)
        .bind(until),
    )
    .await?;
    Ok(())
}

pub async fn delete(pool: &Db, me: Uuid) -> AppResult<()> {
    pool.run(q("DELETE FROM etsy_accounts WHERE owner_id = $1").bind(me))
        .await?;
    Ok(())
}
