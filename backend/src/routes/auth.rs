use crate::{
    AppState,
    auth::{self, Admin, CurrentUser, Rights},
    error::{AppError, AppResult},
    models::{
        AdminSettings, ApiToken, AuthStatus, ChangePassword, CreateApiToken, Credentials,
        NewApiToken, NewUser, Role, SetPassword, TokenScope, UpdateAdminSettings, UpdateUser, User,
    },
    repo::{
        accounts::{self, RoleChange},
        storage,
    },
    site::Caller,
};
use axum::{
    Extension, Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    middleware,
    response::{IntoResponse, Response},
    routing::{delete, get, post, put},
};
use std::time::Instant;
use uuid::Uuid;

/// Routes anyone can call: signing in, registering, and what the login page
/// shows. Signing in and registering are limited per address (see
/// `ratelimit`); each router gets its own counts.
pub fn public_routes() -> Router<AppState> {
    let limits = crate::ratelimit::AuthLimits::new();
    Router::new()
        .route("/auth/status", get(status))
        .route(
            "/auth/register",
            post(register).layer(middleware::from_fn_with_state(
                limits.clone(),
                crate::ratelimit::limit_register,
            )),
        )
        .route(
            "/auth/login",
            post(login)
                // For the handler, which counts tries per username as well.
                .layer(Extension(limits.clone()))
                .layer(middleware::from_fn_with_state(
                    limits,
                    crate::ratelimit::limit_login,
                )),
        )
        .route("/auth/logout", post(logout))
}

/// Routes for a signed-in account.
pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/account/password", put(change_password))
        .route("/account/tokens", get(tokens).post(create_token))
        .route("/account/tokens/{id}", delete(delete_token))
        .route("/users", get(users).post(add_user))
        .route("/users/{id}", put(update_user).delete(delete_user))
        .route("/users/{id}/password", put(reset_password))
        .route(
            "/admin/settings",
            get(admin_settings).put(update_admin_settings),
        )
}

async fn status(State(s): State<AppState>, headers: HeaderMap) -> AppResult<Json<AuthStatus>> {
    Ok(Json(AuthStatus {
        setup_needed: accounts::user_count(&s.pool).await? == 0,
        registration_enabled: accounts::registration_enabled(&s.pool).await?,
        user: auth::user_from_headers(&s, &headers).await?,
    }))
}

/// Starts a session and returns the account with its cookie.
async fn sign_in(
    s: &AppState,
    caller: &Caller,
    user: User,
    status: StatusCode,
) -> AppResult<Response> {
    let token = auth::new_secret();
    accounts::create_session(
        &s.pool,
        user.id,
        &auth::hash_secret(&token),
        auth::session_expiry(),
    )
    .await?;
    Ok((
        status,
        auth::session_cookies(Some(&token), caller),
        Json(user),
    )
        .into_response())
}

async fn register(
    State(s): State<AppState>,
    caller: Caller,
    Json(body): Json<Credentials>,
) -> AppResult<Response> {
    let username = auth::check_username(&body.username)?;
    auth::check_password(&body.password)?;
    // Refused before hashing, so a closed server does no work for it.
    // create_user checks again, in its transaction.
    if accounts::user_count(&s.pool).await? > 0 && !accounts::registration_enabled(&s.pool).await? {
        return Err(AppError::Forbidden(
            "Registration is turned off. Ask the admin for an account.".into(),
        ));
    }
    let hash = auth::hash_password(&body.password).await?;
    let user = accounts::create_user(&s.pool, &username, &hash, false).await?;
    tracing::info!(username = %user.username, admin = user.is_admin, "account registered");
    sign_in(&s, &caller, user, StatusCode::CREATED).await
}

async fn login(
    State(s): State<AppState>,
    caller: Caller,
    Extension(limits): Extension<crate::ratelimit::AuthLimits>,
    Json(body): Json<Credentials>,
) -> AppResult<Response> {
    let typed = body.username.trim();
    let found = accounts::find_for_login(&s.pool, typed).await?;
    // Counted under the account's own name where there is one, since the
    // database may match the typed name more loosely than letter for letter.
    let name = match &found {
        Some((user, _)) => Some(user.username.clone()),
        None => auth::check_username(typed).ok(),
    };
    let attempt = match limits.username_try(name.as_deref(), caller.ip, Instant::now()) {
        Ok(attempt) => attempt,
        Err(wait) => {
            tracing::warn!(ip = %caller.ip, "too many failed sign-ins for one account");
            return Ok(crate::ratelimit::too_many(
                wait,
                "Too many failed sign-ins for this account. Try again later.",
            ));
        }
    };
    let (user, hash) = match found {
        Some((u, h)) => (Some(u), Some(h)),
        None => (None, None),
    };
    if !auth::verify_password(&body.password, hash).await {
        // Not the typed name: people type passwords into the wrong box.
        tracing::warn!(ip = %caller.ip, "failed sign-in");
        return Err(AppError::Unauthorized(
            "That username and password don't match.".into(),
        ));
    }
    attempt.signed_in();
    let user = user.expect("verified against a stored hash");
    sign_in(&s, &caller, user, StatusCode::OK).await
}

async fn logout(
    State(s): State<AppState>,
    caller: Caller,
    headers: HeaderMap,
) -> AppResult<Response> {
    if let Some(token) = auth::session_token(&headers) {
        accounts::delete_session(&s.pool, &auth::hash_secret(token)).await?;
    }
    Ok((StatusCode::NO_CONTENT, auth::session_cookies(None, &caller)).into_response())
}

async fn change_password(
    State(s): State<AppState>,
    CurrentUser(user): CurrentUser,
    headers: HeaderMap,
    Json(body): Json<ChangePassword>,
) -> AppResult<StatusCode> {
    let current = accounts::password_hash(&s.pool, user.id).await?;
    if !auth::verify_password(&body.current_password, Some(current)).await {
        return Err(AppError::BadRequest(
            "Your current password isn't right.".into(),
        ));
    }
    auth::check_password(&body.new_password)?;
    let hash = auth::hash_password(&body.new_password).await?;
    // Stay signed in here; sign out everywhere else and revoke API tokens.
    let keep = auth::session_token(&headers).map(auth::hash_secret);
    accounts::set_password(&s.pool, user.id, &hash, keep.as_deref()).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn tokens(
    State(s): State<AppState>,
    CurrentUser(user): CurrentUser,
) -> AppResult<Json<Vec<ApiToken>>> {
    Ok(Json(accounts::list_tokens(&s.pool, user.id).await?))
}

/// The longest a token can be set to last: ten years.
const MAX_TOKEN_DAYS: i64 = 3650;

/// A new token is `write` unless it says otherwise: enough for the slicer
/// script and a scale, and not for backups, accounts or server settings.
async fn create_token(
    State(s): State<AppState>,
    CurrentUser(user): CurrentUser,
    rights: Rights,
    Json(body): Json<CreateApiToken>,
) -> AppResult<(StatusCode, Json<NewApiToken>)> {
    let name = body.name.trim();
    if name.is_empty() {
        return Err(AppError::BadRequest("Give the token a name.".into()));
    }
    let scope = match body.scope {
        // A view-only account's tokens only read, and say so.
        None if rights.view_only() => TokenScope::Read,
        Some(scope) if rights.view_only() && scope != TokenScope::Read => {
            return Err(AppError::BadRequest(
                "A view-only account's tokens are read-only. Pick read access.".into(),
            ));
        }
        None => TokenScope::Write,
        Some(scope) => scope,
    };
    // A token can't make one that does more than it may itself.
    if rights.scope.is_some_and(|own| scope > own) {
        return Err(AppError::Denied {
            code: "token_scope",
            message: "An API token can't make a token with more access than it has.".into(),
        });
    }
    let expires_at = match body.expires_in_days {
        None => None,
        Some(days) if (1..=MAX_TOKEN_DAYS).contains(&days) => {
            Some(crate::db::now() + chrono::Duration::days(days))
        }
        Some(_) => {
            return Err(AppError::BadRequest(format!(
                "A token lasts between 1 and {MAX_TOKEN_DAYS} days, or leave it out for one \
                 that doesn't expire."
            )));
        }
    };
    let secret = format!("{}{}", auth::TOKEN_PREFIX, auth::new_secret());
    let token = accounts::create_token_with(
        &s.pool,
        user.id,
        name,
        &auth::hash_secret(&secret),
        scope,
        expires_at,
    )
    .await?;
    Ok((StatusCode::CREATED, Json(NewApiToken { token, secret })))
}

async fn delete_token(
    State(s): State<AppState>,
    CurrentUser(user): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<StatusCode> {
    accounts::delete_token(&s.pool, user.id, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn users(State(s): State<AppState>, _: Admin) -> AppResult<Json<Vec<User>>> {
    Ok(Json(accounts::list_users(&s.pool).await?))
}

/// An admin can add an account even while registration is off, and say
/// what it may do: a member unless `role` says otherwise.
async fn add_user(
    State(s): State<AppState>,
    _: Admin,
    Json(body): Json<NewUser>,
) -> AppResult<(StatusCode, Json<User>)> {
    let username = auth::check_username(&body.username)?;
    auth::check_password(&body.password)?;
    let hash = auth::hash_password(&body.password).await?;
    let role = body.role.unwrap_or(Role::Member);
    let user = accounts::create_user_as(&s.pool, &username, &hash, true, role).await?;
    Ok((StatusCode::CREATED, Json(user)))
}

async fn update_user(
    State(s): State<AppState>,
    _: Admin,
    Path(id): Path<Uuid>,
    Json(body): Json<UpdateUser>,
) -> AppResult<Json<User>> {
    let change = match (body.role, body.is_admin) {
        (Some(role), _) => RoleChange::To(role),
        (None, Some(is_admin)) => RoleChange::Admin(is_admin),
        (None, None) => {
            return Err(AppError::BadRequest(
                "Say which role the account gets: admin, member or viewer.".into(),
            ));
        }
    };
    let user = accounts::set_role(&s.pool, id, change).await?;
    tracing::info!(username = %user.username, role = user.role.as_str(), "account role changed");
    Ok(Json(user))
}

async fn delete_user(
    State(s): State<AppState>,
    Admin(me): Admin,
    Path(id): Path<Uuid>,
) -> AppResult<StatusCode> {
    if id == me.id {
        return Err(AppError::BadRequest(
            "You can't remove your own account.".into(),
        ));
    }
    accounts::delete_user(&s.pool, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn reset_password(
    State(s): State<AppState>,
    _: Admin,
    Path(id): Path<Uuid>,
    Json(body): Json<SetPassword>,
) -> AppResult<StatusCode> {
    auth::check_password(&body.password)?;
    let hash = auth::hash_password(&body.password).await?;
    accounts::set_password(&s.pool, id, &hash, None).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn current_admin_settings(s: &AppState) -> AppResult<AdminSettings> {
    Ok(AdminSettings {
        registration_enabled: accounts::registration_enabled(&s.pool).await?,
        local_network_for_all: accounts::local_network_for_all(&s.pool).await?,
        storage_quota_mb: storage::quota_mb(&s.pool).await?,
    })
}

async fn admin_settings(State(s): State<AppState>, _: Admin) -> AppResult<Json<AdminSettings>> {
    Ok(Json(current_admin_settings(&s).await?))
}

async fn update_admin_settings(
    State(s): State<AppState>,
    _: Admin,
    Json(body): Json<UpdateAdminSettings>,
) -> AppResult<Json<AdminSettings>> {
    if let Some(on) = body.registration_enabled {
        accounts::set_registration_enabled(&s.pool, on).await?;
    }
    if let Some(on) = body.local_network_for_all
        && accounts::local_network_for_all(&s.pool).await? != on
    {
        accounts::set_local_network_for_all(&s.pool, on).await?;
        // Printer connections check it when they start.
        s.printers.restart_all().await;
    }
    if let Some(mb) = body.storage_quota_mb {
        storage::set_quota_mb(&s.pool, mb).await?;
    }
    Ok(Json(current_admin_settings(&s).await?))
}
