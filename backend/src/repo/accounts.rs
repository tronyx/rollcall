//! Accounts, browser sessions and API tokens.

use crate::{
    db::{Db, Tx, new_id, now, q},
    error::{AppError, AppResult},
    models::{ApiToken, User},
};
use chrono::{DateTime, Utc};
use uuid::Uuid;

const USER_COLUMNS: &str = "id, username, is_admin, created_at";

/// Serializes the account changes that must keep at least one admin: every
/// such transaction first writes the single app_settings row, which holds a
/// row lock (PostgreSQL, MySQL) or the write lock (SQLite) until it ends.
async fn lock_accounts(tx: &mut Tx) -> AppResult<()> {
    tx.run(q("UPDATE app_settings SET updated_at = $1").bind(now()))
        .await?;
    Ok(())
}

pub async fn user_count(pool: &Db) -> AppResult<i64> {
    Ok(pool.scalar(q("SELECT count(*) FROM users")).await?)
}

pub async fn registration_enabled(pool: &Db) -> AppResult<bool> {
    Ok(pool
        .scalar(q("SELECT registration_enabled FROM app_settings"))
        .await?)
}

pub async fn set_registration_enabled(pool: &Db, enabled: bool) -> AppResult<bool> {
    pool.run(
        q("UPDATE app_settings SET registration_enabled = $1, updated_at = $2")
            .bind(enabled)
            .bind(now()),
    )
    .await?;
    registration_enabled(pool).await
}

/// Creates an account. The first account is the admin and can always be
/// created; later ones only while registration is on, unless `by_admin`.
pub async fn create_user(
    pool: &Db,
    username: &str,
    password_hash: &str,
    by_admin: bool,
) -> AppResult<User> {
    let mut tx = pool.begin().await?;
    lock_accounts(&mut tx).await?;
    let count: i64 = tx.scalar(q("SELECT count(*) FROM users")).await?;
    let first = count == 0;
    if !first && !by_admin {
        let open: bool = tx
            .scalar(q("SELECT registration_enabled FROM app_settings"))
            .await?;
        if !open {
            return Err(AppError::Forbidden(
                "Registration is turned off. Ask the admin for an account.".into(),
            ));
        }
    }
    let taken: bool = tx
        .scalar(
            q("SELECT EXISTS (SELECT 1 FROM users WHERE lower(username) = lower($1))")
                .bind(username),
        )
        .await?;
    if taken {
        return Err(AppError::Conflict("That username is taken.".into()));
    }
    let id = new_id();
    let at = now();
    tx.run(
        q(r#"
        INSERT INTO users (id, username, password_hash, is_admin, created_at, updated_at)
        VALUES ($1, $2, $3, $4, $5, $5)
        "#)
        .bind(id)
        .bind(username)
        .bind(password_hash)
        .bind(first)
        .bind(at),
    )
    .await?;
    tx.run(
        q(r#"
        INSERT INTO user_settings (user_id, low_stock_threshold_g, default_currency, updated_at)
        SELECT $1, low_stock_threshold_g, default_currency, $2 FROM app_settings
        "#)
        .bind(id)
        .bind(at),
    )
    .await?;
    if first {
        // Data from before accounts existed belongs to the first one.
        adopt_unowned(&mut tx, id).await?;
    }
    let user = tx
        .one(q(format!("SELECT {USER_COLUMNS} FROM users WHERE id = $1")).bind(id))
        .await?;
    tx.commit().await?;
    Ok(user)
}

/// Gives every row that has no owner yet to `owner`.
pub async fn adopt_unowned(tx: &mut Tx, owner: Uuid) -> AppResult<()> {
    for table in [
        "locations",
        "printers",
        "filaments",
        "spools",
        "equipment",
        "prints",
        "slicer_profiles",
    ] {
        tx.run(
            q(format!(
                "UPDATE {table} SET owner_id = $1 WHERE owner_id IS NULL"
            ))
            .bind(owner),
        )
        .await?;
    }
    Ok(())
}

#[derive(sqlx::FromRow)]
struct LoginRow {
    #[sqlx(flatten)]
    user: User,
    password_hash: String,
}

/// The account and its password hash, for signing in.
pub async fn find_for_login(pool: &Db, username: &str) -> AppResult<Option<(User, String)>> {
    let row: Option<LoginRow> = pool
        .opt(
            q(format!(
                "SELECT {USER_COLUMNS}, password_hash FROM users WHERE lower(username) = lower($1)"
            ))
            .bind(username),
        )
        .await?;
    Ok(row.map(|r| (r.user, r.password_hash)))
}

pub async fn password_hash(pool: &Db, id: Uuid) -> AppResult<String> {
    pool.scalar_opt(q("SELECT password_hash FROM users WHERE id = $1").bind(id))
        .await?
        .ok_or(AppError::NotFound("user"))
}

pub async fn find_by_username(pool: &Db, username: &str) -> AppResult<Option<User>> {
    Ok(pool
        .opt(
            q(format!(
                "SELECT {USER_COLUMNS} FROM users WHERE lower(username) = lower($1)"
            ))
            .bind(username),
        )
        .await?)
}

pub async fn list_users(pool: &Db) -> AppResult<Vec<User>> {
    Ok(pool
        .all(q(format!(
            "SELECT {USER_COLUMNS} FROM users ORDER BY lower(username)"
        )))
        .await?)
}

/// Fails when the change would leave no admin.
async fn keep_an_admin(tx: &mut Tx, without: Uuid) -> AppResult<()> {
    let others: i64 = tx
        .scalar(q("SELECT count(*) FROM users WHERE is_admin AND id <> $1").bind(without))
        .await?;
    if others == 0 {
        return Err(AppError::Conflict(
            "Rollcall needs at least one admin. Make another account an admin first.".into(),
        ));
    }
    Ok(())
}

pub async fn set_admin(pool: &Db, id: Uuid, is_admin: bool) -> AppResult<User> {
    let mut tx = pool.begin().await?;
    lock_accounts(&mut tx).await?;
    if !is_admin {
        keep_an_admin(&mut tx, id).await?;
    }
    tx.run(
        q("UPDATE users SET is_admin = $2, updated_at = $3 WHERE id = $1")
            .bind(id)
            .bind(is_admin)
            .bind(now()),
    )
    .await?;
    let user = tx
        .opt(q(format!("SELECT {USER_COLUMNS} FROM users WHERE id = $1")).bind(id))
        .await?
        .ok_or(AppError::NotFound("user"))?;
    tx.commit().await?;
    Ok(user)
}

pub async fn delete_user(pool: &Db, id: Uuid) -> AppResult<()> {
    let mut tx = pool.begin().await?;
    lock_accounts(&mut tx).await?;
    keep_an_admin(&mut tx, id).await?;
    let n = tx
        .run(q("DELETE FROM users WHERE id = $1").bind(id))
        .await?;
    if n == 0 {
        return Err(AppError::NotFound("user"));
    }
    tx.commit().await?;
    Ok(())
}

/// Whether non-admins may point notifications and printer connections at
/// local network addresses (an admin setting, on unless turned off).
pub async fn local_network_for_all(pool: &Db) -> AppResult<bool> {
    Ok(pool
        .scalar(q("SELECT local_network_for_all FROM app_settings"))
        .await?)
}

pub async fn set_local_network_for_all(pool: &Db, allowed: bool) -> AppResult<bool> {
    pool.run(
        q("UPDATE app_settings SET local_network_for_all = $1, updated_at = $2")
            .bind(allowed)
            .bind(now()),
    )
    .await?;
    local_network_for_all(pool).await
}

/// How far this account's channels and printer connections may reach:
/// admins anywhere, everyone else the local network while the admin setting
/// allows it (never this machine), and public addresses only otherwise or
/// for an unknown account.
pub async fn reach(pool: &Db, user_id: Uuid) -> AppResult<crate::net::Reach> {
    use crate::net::Reach;
    let is_admin: Option<bool> = pool
        .scalar_opt(q("SELECT is_admin FROM users WHERE id = $1").bind(user_id))
        .await?;
    Ok(match is_admin {
        Some(true) => Reach::Anywhere,
        Some(false) if local_network_for_all(pool).await? => Reach::Network,
        _ => Reach::Public,
    })
}

/// Whether this account may reach local network addresses: admins always,
/// everyone else while the admin setting allows it. An unknown account may not.
pub async fn may_reach_local_network(pool: &Db, user_id: Uuid) -> AppResult<bool> {
    let is_admin: Option<bool> = pool
        .scalar_opt(q("SELECT is_admin FROM users WHERE id = $1").bind(user_id))
        .await?;
    match is_admin {
        Some(true) => Ok(true),
        Some(false) => local_network_for_all(pool).await,
        None => Ok(false),
    }
}

/// Replaces the password, signs out every session except `keep`, and
/// revokes every API token, so a leaked session or token stops working.
pub async fn set_password(
    pool: &Db,
    id: Uuid,
    password_hash: &str,
    keep: Option<&[u8]>,
) -> AppResult<()> {
    let mut tx = pool.begin().await?;
    let n = tx
        .run(
            q("UPDATE users SET password_hash = $2, updated_at = $3 WHERE id = $1")
                .bind(id)
                .bind(password_hash)
                .bind(now()),
        )
        .await?;
    if n == 0 {
        return Err(AppError::NotFound("user"));
    }
    tx.run(
        q("DELETE FROM sessions WHERE user_id = $1 AND ($2 IS NULL OR token_hash <> $2)")
            .bind(id)
            .bind(keep.map(<[u8]>::to_vec)),
    )
    .await?;
    tx.run(q("DELETE FROM api_tokens WHERE user_id = $1").bind(id))
        .await?;
    tx.commit().await?;
    Ok(())
}

pub async fn create_session(
    pool: &Db,
    user_id: Uuid,
    token_hash: &[u8],
    expires_at: DateTime<Utc>,
) -> AppResult<()> {
    pool.run(q("DELETE FROM sessions WHERE expires_at < $1").bind(now()))
        .await?;
    pool.run(
        q("INSERT INTO sessions (token_hash, user_id, created_at, expires_at) VALUES ($1, $2, $3, $4)")
            .bind(token_hash)
            .bind(user_id)
            .bind(now())
            .bind(expires_at),
    )
    .await?;
    Ok(())
}

/// How far a session's expiry or a token's last use can lag before a
/// request writes it again. Without this every request is a write, which
/// SQLite runs one at a time.
const SESSION_SLIDE: chrono::Duration = chrono::Duration::hours(1);
const TOKEN_USE: chrono::Duration = chrono::Duration::minutes(5);

#[derive(sqlx::FromRow)]
struct SessionRow {
    #[sqlx(flatten)]
    user: User,
    started_at: DateTime<Utc>,
    expires_at: DateTime<Utc>,
}

/// The account behind a session, sliding its expiry forward to
/// `expires_at` (at most once an hour), but never past
/// `SESSION_MAX_DAYS` after it was started.
pub async fn session_user(
    pool: &Db,
    token_hash: &[u8],
    expires_at: DateTime<Utc>,
) -> AppResult<Option<User>> {
    let at = now();
    let row: Option<SessionRow> = pool
        .opt(
            q(r#"
            SELECT u.id, u.username, u.is_admin, u.created_at,
                   s.created_at AS started_at, s.expires_at
            FROM sessions s JOIN users u ON u.id = s.user_id
            WHERE s.token_hash = $1 AND s.expires_at > $2
            "#)
            .bind(token_hash)
            .bind(at),
        )
        .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let last_day = row.started_at + chrono::Duration::days(crate::auth::SESSION_MAX_DAYS);
    if at >= last_day {
        delete_session(pool, token_hash).await?;
        return Ok(None);
    }
    let expires_at = expires_at.min(last_day);
    if row.expires_at < expires_at - SESSION_SLIDE {
        pool.run(
            q("UPDATE sessions SET expires_at = $2 WHERE token_hash = $1")
                .bind(token_hash)
                .bind(expires_at),
        )
        .await?;
    }
    Ok(Some(row.user))
}

pub async fn delete_session(pool: &Db, token_hash: &[u8]) -> AppResult<()> {
    pool.run(q("DELETE FROM sessions WHERE token_hash = $1").bind(token_hash))
        .await?;
    Ok(())
}

pub async fn create_token(
    pool: &Db,
    user_id: Uuid,
    name: &str,
    token_hash: &[u8],
) -> AppResult<ApiToken> {
    let id = new_id();
    pool.run(
        q(r#"
        INSERT INTO api_tokens (id, user_id, name, token_hash, created_at)
        VALUES ($1, $2, $3, $4, $5)
        "#)
        .bind(id)
        .bind(user_id)
        .bind(name)
        .bind(token_hash)
        .bind(now()),
    )
    .await?;
    Ok(pool
        .one(q("SELECT id, name, created_at, last_used_at FROM api_tokens WHERE id = $1").bind(id))
        .await?)
}

pub async fn list_tokens(pool: &Db, user_id: Uuid) -> AppResult<Vec<ApiToken>> {
    Ok(pool
        .all(
            q(r#"
            SELECT id, name, created_at, last_used_at FROM api_tokens
            WHERE user_id = $1 ORDER BY created_at, id
            "#)
            .bind(user_id),
        )
        .await?)
}

pub async fn delete_token(pool: &Db, user_id: Uuid, id: Uuid) -> AppResult<()> {
    let n = pool
        .run(
            q("DELETE FROM api_tokens WHERE id = $1 AND user_id = $2")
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
    last_used_at: Option<DateTime<Utc>>,
}

/// The account behind an API token, noting when it was used (to the
/// nearest few minutes).
pub async fn token_user(pool: &Db, token_hash: &[u8]) -> AppResult<Option<User>> {
    let row: Option<TokenRow> = pool
        .opt(
            q(r#"
            SELECT u.id, u.username, u.is_admin, u.created_at, t.last_used_at
            FROM api_tokens t JOIN users u ON u.id = t.user_id
            WHERE t.token_hash = $1
            "#)
            .bind(token_hash),
        )
        .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let at = now();
    if row.last_used_at.is_none_or(|used| used < at - TOKEN_USE) {
        pool.run(
            q("UPDATE api_tokens SET last_used_at = $2 WHERE token_hash = $1")
                .bind(token_hash)
                .bind(at),
        )
        .await?;
    }
    Ok(Some(row.user))
}
