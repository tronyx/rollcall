//! Accounts, browser sessions and API tokens.

use crate::{
    db::{Db, Tx, new_id, now, q},
    error::{AppError, AppResult},
    models::{ApiToken, Role, TokenScope, User},
};
use chrono::{DateTime, Utc};
use uuid::Uuid;

/// `is_admin` is kept beside `role` for the queries, older backups and API
/// clients that read it; every write here sets both.
const USER_COLUMNS: &str = "id, username, role, is_admin, created_at";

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
/// created; later ones are members, and only while registration is on,
/// unless `by_admin`.
pub async fn create_user(
    pool: &Db,
    username: &str,
    password_hash: &str,
    by_admin: bool,
) -> AppResult<User> {
    create_user_as(pool, username, password_hash, by_admin, Role::Member).await
}

/// `create_user`, with the role an account after the first one gets.
pub async fn create_user_as(
    pool: &Db,
    username: &str,
    password_hash: &str,
    by_admin: bool,
    role: Role,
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
    let role = if first { Role::Admin } else { role };
    tx.run(
        q(r#"
        INSERT INTO users (id, username, password_hash, role, is_admin, created_at, updated_at)
        VALUES ($1, $2, $3, $4, $5, $6, $6)
        "#)
        .bind(id)
        .bind(username)
        .bind(password_hash)
        .bind(role)
        .bind(role == Role::Admin)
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
    // Every account has its shelf, where new spools go.
    super::lookups::shelf_in(&mut tx, id).await?;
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

/// The account with this id, if there still is one.
pub async fn find(pool: &Db, id: Uuid) -> AppResult<Option<User>> {
    Ok(pool
        .opt(q(format!("SELECT {USER_COLUMNS} FROM users WHERE id = $1")).bind(id))
        .await?)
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
        .scalar(q("SELECT count(*) FROM users WHERE role = 'admin' AND id <> $1").bind(without))
        .await?;
    if others == 0 {
        return Err(AppError::Conflict(
            "Rollcall needs at least one admin. Make another account an admin first.".into(),
        ));
    }
    Ok(())
}

/// The role an account gets. `is_admin` is what older clients send instead
/// of a role: true makes an admin, false takes admin away and leaves a
/// member a member and a viewer a viewer.
pub enum RoleChange {
    To(Role),
    Admin(bool),
}

/// Changes an account's role. The last admin stays one.
pub async fn set_role(pool: &Db, id: Uuid, change: RoleChange) -> AppResult<User> {
    let mut tx = pool.begin().await?;
    lock_accounts(&mut tx).await?;
    let was: Role = tx
        .scalar_opt(q("SELECT role FROM users WHERE id = $1").bind(id))
        .await?
        .ok_or(AppError::NotFound("user"))?;
    let role = match change {
        RoleChange::To(role) => role,
        RoleChange::Admin(true) => Role::Admin,
        RoleChange::Admin(false) if was == Role::Admin => Role::Member,
        RoleChange::Admin(false) => was,
    };
    if role != Role::Admin {
        keep_an_admin(&mut tx, id).await?;
    }
    tx.run(
        q("UPDATE users SET role = $2, is_admin = $3, updated_at = $4 WHERE id = $1")
            .bind(id)
            .bind(role)
            .bind(role == Role::Admin)
            .bind(now()),
    )
    .await?;
    let user = tx
        .one(q(format!("SELECT {USER_COLUMNS} FROM users WHERE id = $1")).bind(id))
        .await?;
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
/// local network addresses (an admin setting, on unless turned off). Never
/// on a hosted Rollcall, whatever is stored: a restore can bring the stored
/// value in, so the lock is here, where it is read.
pub async fn local_network_for_all(pool: &Db) -> AppResult<bool> {
    if crate::net::hosted() {
        return Ok(false);
    }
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
/// for an unknown account. On a hosted Rollcall, public addresses only for
/// every account, admins included.
pub async fn reach(pool: &Db, user_id: Uuid) -> AppResult<crate::net::Reach> {
    use crate::net::Reach;
    if crate::net::hosted() {
        return Ok(Reach::Public);
    }
    let is_admin: Option<bool> = pool
        .scalar_opt(q("SELECT is_admin FROM users WHERE id = $1").bind(user_id))
        .await?;
    Ok(match is_admin {
        Some(true) => Reach::Anywhere,
        Some(false) if local_network_for_all(pool).await? => Reach::Network,
        _ => Reach::Public,
    })
}

/// Replaces the password, signs out every session except `keep`, and
/// revokes every API token and Spoolman token, so a leaked session or token
/// stops working.
pub async fn set_password(
    pool: &Db,
    id: Uuid,
    password_hash: &str,
    keep: Option<&[u8]>,
    keep_device: Option<&[u8]>,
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
    tx.run(q("DELETE FROM spoolman_tokens WHERE user_id = $1").bind(id))
        .await?;
    // A browser known from the old password is known no longer: it isn't
    // held up by the username's limit, and its user may be why it changed.
    tx.run(
        q("DELETE FROM known_devices WHERE user_id = $1 AND ($2 IS NULL OR token_hash <> $2)")
            .bind(id)
            .bind(keep_device.map(<[u8]>::to_vec)),
    )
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
        q(
            "INSERT INTO sessions (token_hash, user_id, created_at, expires_at, host_cookie) \
           VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(token_hash)
        .bind(user_id)
        .bind(now())
        .bind(expires_at)
        .bind(true),
    )
    .await?;
    Ok(())
}

/// The most browsers remembered for one account; past it, the one used
/// longest ago is forgotten. A browser in use is noted when the app opens
/// in it (`GET /api/auth/status`), so the owner's own outlasts sign-ins
/// from scripts and private windows.
const MAX_DEVICES: usize = 20;

/// Whether `token_hash` is a browser `user_id` has signed in on, within
/// [`crate::auth::DEVICE_DAYS`].
pub async fn known_device(pool: &Db, user_id: Uuid, token_hash: &[u8]) -> AppResult<bool> {
    Ok(device_last_used(pool, user_id, token_hash).await?.is_some())
}

/// When a browser known to `user_id` was last used, within
/// [`crate::auth::DEVICE_DAYS`].
pub async fn device_last_used(
    pool: &Db,
    user_id: Uuid,
    token_hash: &[u8],
) -> AppResult<Option<DateTime<Utc>>> {
    let since = now() - chrono::Duration::days(crate::auth::DEVICE_DAYS);
    Ok(pool
        .scalar_opt(
            q("SELECT last_used_at FROM known_devices \
               WHERE token_hash = $1 AND user_id = $2 AND last_used_at > $3")
            .bind(token_hash)
            .bind(user_id)
            .bind(since),
        )
        .await?)
}

/// Remembers a browser `user_id` signed in on, or notes that one already
/// known signed in again. Browsers unused for [`crate::auth::DEVICE_DAYS`]
/// are forgotten, and an account keeps at most [`MAX_DEVICES`].
pub async fn remember_device(pool: &Db, user_id: Uuid, token_hash: &[u8]) -> AppResult<()> {
    let at = now();
    // Outside the transaction: on MySQL the scan's gap locks deadlocked
    // two first sign-ins on an empty table.
    pool.run(
        q("DELETE FROM known_devices WHERE last_used_at <= $1")
            .bind(at - chrono::Duration::days(crate::auth::DEVICE_DAYS)),
    )
    .await?;
    let mut tx = pool.begin_write().await?;
    let n = tx
        .run(
            q("UPDATE known_devices SET last_used_at = $3 WHERE token_hash = $1 AND user_id = $2")
                .bind(token_hash)
                .bind(user_id)
                .bind(at),
        )
        .await?;
    if n == 0 {
        tx.run(
            q(
                "INSERT INTO known_devices (token_hash, user_id, created_at, last_used_at) \
               VALUES ($1, $2, $3, $3)",
            )
            .bind(token_hash)
            .bind(user_id)
            .bind(at),
        )
        .await?;
        let older: Vec<Vec<u8>> = tx
            .column(
                q("SELECT token_hash FROM known_devices WHERE user_id = $1 \
                   ORDER BY last_used_at DESC, created_at DESC")
                .bind(user_id),
            )
            .await?;
        for hash in older.into_iter().skip(MAX_DEVICES) {
            tx.run(q("DELETE FROM known_devices WHERE token_hash = $1").bind(hash))
                .await?;
        }
    }
    tx.commit().await?;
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
    host_cookie: bool,
}

/// The account behind a session, sliding its expiry forward to
/// `expires_at` (at most once an hour), but never past
/// `SESSION_MAX_DAYS` after it was started. `plain` is whether the token
/// came in the plain cookie on HTTPS at the root, where it counts only for
/// a session from before the `__Host-` name whose browser hasn't had that
/// one back yet (see [`crate::auth::signed_in`]). `host` is whether it
/// came in the `__Host-` cookie.
pub async fn session_user(
    pool: &Db,
    token_hash: &[u8],
    expires_at: DateTime<Utc>,
    plain: bool,
    host: bool,
) -> AppResult<Option<User>> {
    let at = now();
    let row: Option<SessionRow> = pool
        .opt(
            q(r#"
            SELECT u.id, u.username, u.role, u.is_admin, u.created_at,
                   s.created_at AS started_at, s.expires_at, s.host_cookie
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
    if plain && row.host_cookie {
        return Ok(None);
    }
    if host && !row.host_cookie {
        pool.run(
            q("UPDATE sessions SET host_cookie = $2 WHERE token_hash = $1")
                .bind(token_hash)
                .bind(true),
        )
        .await?;
    }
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

const TOKEN_COLUMNS: &str = "id, name, scope, created_at, last_used_at, expires_at";

/// Marks the tokens that are past their last day.
fn with_expiry(mut tokens: Vec<ApiToken>) -> Vec<ApiToken> {
    let at = now();
    for t in &mut tokens {
        t.expired = t.expires_at.is_some_and(|end| end <= at);
    }
    tokens
}

/// A token that can do whatever its account can and never expires, as
/// every token was before tokens had a scope.
pub async fn create_token(
    pool: &Db,
    user_id: Uuid,
    name: &str,
    token_hash: &[u8],
) -> AppResult<ApiToken> {
    create_token_with(pool, user_id, name, token_hash, TokenScope::Full, None).await
}

pub async fn create_token_with(
    pool: &Db,
    user_id: Uuid,
    name: &str,
    token_hash: &[u8],
    scope: TokenScope,
    expires_at: Option<DateTime<Utc>>,
) -> AppResult<ApiToken> {
    let id = new_id();
    pool.run(
        q(r#"
        INSERT INTO api_tokens (id, user_id, name, token_hash, scope, expires_at, created_at)
        VALUES ($1, $2, $3, $4, $5, $6, $7)
        "#)
        .bind(id)
        .bind(user_id)
        .bind(name)
        .bind(token_hash)
        .bind(scope)
        .bind(expires_at)
        .bind(now()),
    )
    .await?;
    let token = pool
        .one(
            q(format!(
                "SELECT {TOKEN_COLUMNS} FROM api_tokens WHERE id = $1"
            ))
            .bind(id),
        )
        .await?;
    Ok(with_expiry(vec![token]).remove(0))
}

pub async fn list_tokens(pool: &Db, user_id: Uuid) -> AppResult<Vec<ApiToken>> {
    Ok(with_expiry(
        pool.all(
            q(format!(
                "SELECT {TOKEN_COLUMNS} FROM api_tokens WHERE user_id = $1 ORDER BY created_at, id"
            ))
            .bind(user_id),
        )
        .await?,
    ))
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
    scope: TokenScope,
    last_used_at: Option<DateTime<Utc>>,
    expires_at: Option<DateTime<Utc>>,
}

/// What an API token turned out to be.
pub enum TokenUser {
    /// The account behind it, and what the token may do.
    Found(User, TokenScope),
    /// A real token that is past its last day.
    Expired,
    Unknown,
}

/// The account behind an API token, noting when it was used (to the
/// nearest few minutes). An expired token isn't noted as used.
pub async fn token_user(pool: &Db, token_hash: &[u8]) -> AppResult<TokenUser> {
    let row: Option<TokenRow> = pool
        .opt(
            q(r#"
            SELECT u.id, u.username, u.role, u.is_admin, u.created_at,
                   t.scope, t.last_used_at, t.expires_at
            FROM api_tokens t JOIN users u ON u.id = t.user_id
            WHERE t.token_hash = $1
            "#)
            .bind(token_hash),
        )
        .await?;
    let Some(row) = row else {
        return Ok(TokenUser::Unknown);
    };
    let at = now();
    if row.expires_at.is_some_and(|end| end <= at) {
        return Ok(TokenUser::Expired);
    }
    if row.last_used_at.is_none_or(|used| used < at - TOKEN_USE) {
        pool.run(
            q("UPDATE api_tokens SET last_used_at = $2 WHERE token_hash = $1")
                .bind(token_hash)
                .bind(at),
        )
        .await?;
    }
    Ok(TokenUser::Found(row.user, row.scope))
}
