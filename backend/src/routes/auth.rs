use crate::openapi::area;
use crate::{
    AppState,
    auth::{self, Admin, CurrentUser, Rights},
    error::{AppError, AppResult},
    models::{
        AdminSettings, ApiToken, AuthStatus, ChangePassword, CreateApiToken, CreateSpoolmanToken,
        Credentials, NewApiToken, NewSpoolmanToken, NewUser, Registration, Role, SetPassword,
        SpoolmanToken, TokenScope, UpdateAdminSettings, UpdateUser, User,
    },
    repo::{
        accounts::{self, RoleChange},
        spoolman, storage,
    },
    site::Caller,
};
use axum::{
    Extension, Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    middleware,
    response::{IntoResponse, Response},
};
use std::time::Instant;
use utoipa_axum::{
    router::{OpenApiRouter, UtoipaMethodRouterExt},
    routes,
};
use uuid::Uuid;

/// Routes anyone can call: signing in, registering, and what the login page
/// shows. Signing in and registering are limited per address (see
/// `ratelimit`); each router gets its own counts.
pub fn public_routes() -> OpenApiRouter<AppState> {
    let limits = crate::ratelimit::AuthLimits::new();
    area(
        "Signing in",
        OpenApiRouter::default()
            .routes(routes!(status))
            .routes(routes!(register).layer(middleware::from_fn_with_state(
                limits.clone(),
                crate::ratelimit::limit_register,
            )))
            .routes(
                routes!(login)
                    // For the handler, which counts tries per username as well.
                    .layer(Extension(limits.clone()))
                    .layer(middleware::from_fn_with_state(
                        limits,
                        crate::ratelimit::limit_login,
                    )),
            )
            .routes(routes!(logout)),
    )
}

/// Routes for a signed-in account.
pub fn routes() -> OpenApiRouter<AppState> {
    area(
        "Accounts",
        OpenApiRouter::default()
            .routes(routes!(change_password))
            .routes(routes!(tokens, create_token))
            .routes(routes!(delete_token))
            .routes(routes!(spoolman_tokens, create_spoolman_token))
            .routes(routes!(delete_spoolman_token))
            .routes(routes!(users, add_user))
            .routes(routes!(update_user, delete_user))
            .routes(routes!(reset_password))
            .routes(routes!(admin_settings, update_admin_settings)),
    )
}

#[utoipa::path(
    get,
    path = "/auth/status",
    summary = "Who is signed in, and what the sign-in page should offer",
    responses((status = 200, description = "For a session, it may also set the account's `rollcall_device_…` cookie, as signing in does.", body = AuthStatus)),
)]
async fn status(
    State(s): State<AppState>,
    caller: Caller,
    headers: HeaderMap,
) -> AppResult<Response> {
    let setup_needed = accounts::user_count(&s.pool).await? == 0;
    let user = auth::user_from_headers(&s, &caller, &headers).await?;
    // The app asks this when it opens: a browser signed in with a session
    // is known to its account from here on (one signed in before 0.8.0, or
    // whose cookie lapsed), and one known already is noted as in use.
    let mut device = None;
    if let Some(user) = &user
        && auth::bearer_token(&headers).is_none()
    {
        device = keep_known(&s, &caller, &headers, user.id).await;
    }
    let mut res = Json(AuthStatus {
        setup_needed,
        setup_code_needed: setup_needed && s.setup_code.is_some(),
        registration_enabled: accounts::registration_enabled(&s.pool).await?,
        hosted: user.as_ref().map(|_| crate::net::hosted()),
        user,
    })
    .into_response();
    res.headers_mut().extend(device);
    Ok(res)
}

/// Keeps this browser known to the account: notes a known one as in use (at
/// most once a day), and makes a new one known, with the cookie to set.
async fn keep_known(
    s: &AppState,
    caller: &Caller,
    headers: &HeaderMap,
    user_id: Uuid,
) -> Option<(axum::http::HeaderName, axum::http::HeaderValue)> {
    if let Some(token) = auth::device_token(headers, user_id) {
        let hash = auth::hash_secret(token);
        match accounts::device_last_used(&s.pool, user_id, &hash).await {
            Ok(Some(at)) => {
                if at < crate::db::now() - chrono::Duration::days(1) {
                    remember(s, user_id, &hash).await;
                }
                return None;
            }
            Ok(None) => {}
            Err(e) => {
                tracing::warn!("could not look up a known browser: {e}");
                return None;
            }
        }
    }
    // A `__Host-` cookie only where the browser says the page is secure:
    // `caller.https` may come from PUBLIC_URL for a page opened over plain
    // HTTP, where it would be refused, and each visit would add one.
    if auth::host_cookie(caller) && !headers.contains_key("sec-fetch-site") {
        return None;
    }
    let token = auth::new_secret();
    remember(s, user_id, &auth::hash_secret(&token))
        .await
        .then(|| auth::device_cookie(&token, user_id, caller))
}

/// Remembers a browser for the account; a failure is logged, never the
/// sign-in's. Tried twice, as MySQL may refuse one at a time of contention.
async fn remember(s: &AppState, user_id: Uuid, hash: &[u8]) -> bool {
    for _ in 0..2 {
        match accounts::remember_device(&s.pool, user_id, hash).await {
            Ok(()) => return true,
            Err(e) => tracing::warn!("could not remember a browser: {e}"),
        }
    }
    false
}

/// Starts a session and returns the account with its cookie, and the
/// cookie that keeps this browser known to it: `device`, the token it
/// already has, or a new one.
async fn sign_in(
    s: &AppState,
    caller: &Caller,
    user: User,
    status: StatusCode,
    device: Option<&str>,
) -> AppResult<Response> {
    let device = device.map_or_else(auth::new_secret, str::to_owned);
    let known = remember(s, user.id, &auth::hash_secret(&device)).await;
    let device = known.then(|| auth::device_cookie(&device, user.id, caller));
    let token = auth::new_secret();
    accounts::create_session(
        &s.pool,
        user.id,
        &auth::hash_secret(&token),
        auth::session_expiry(),
    )
    .await?;
    let mut res = (
        status,
        auth::session_cookies(Some(&token), caller),
        Json(user),
    )
        .into_response();
    res.headers_mut().extend(device);
    Ok(res)
}

#[utoipa::path(
    post,
    path = "/auth/register",
    summary = "Create an account and sign in",
    description = "The first account becomes the admin, and needs the setup code Rollcall wrote to its log when it started. After that it works only while registration is on. Passwords are 12 to 200 characters. Limited per address.",
    responses((status = 201, description = "The new account, signed in: the answer sets the session cookie and the account's `rollcall_device_…` cookie.", body = User)),
)]
async fn register(
    State(s): State<AppState>,
    caller: Caller,
    Json(body): Json<Registration>,
) -> AppResult<Response> {
    let username = auth::check_username(&body.username)?;
    auth::check_password(&body.password)?;
    // Refused before hashing, so a closed server does no work for it.
    // create_user checks again, in its transaction.
    let first = accounts::user_count(&s.pool).await? == 0;
    if !first && !accounts::registration_enabled(&s.pool).await? {
        return Err(AppError::Forbidden(
            "Registration is turned off. Ask the admin for an account.".into(),
        ));
    }
    if let (true, Some(code)) = (first, &s.setup_code) {
        let typed = body.setup_code.as_deref().unwrap_or_default();
        if !code.matches(typed) {
            tracing::warn!(ip = %caller.ip, "first account refused: wrong setup code");
            let mut res = AppError::Forbidden(
                "That setup code isn't right. Rollcall writes it to its log when it starts.".into(),
            )
            .into_response();
            res.extensions_mut().insert(crate::ratelimit::CountedTry);
            return Ok(res);
        }
    }
    let hash = auth::hash_password(&body.password).await?;
    let user = accounts::create_user(&s.pool, &username, &hash, false).await?;
    if let Some(code) = &s.setup_code {
        code.used();
    }
    tracing::info!(username = %user.username, admin = user.is_admin, "account registered");
    sign_in(&s, &caller, user, StatusCode::CREATED, None).await
}

#[utoipa::path(
    post,
    path = "/auth/login",
    summary = "Sign in",
    responses(
        (status = 200, description = "The account, signed in: the answer sets the session cookie, and a `rollcall_device_…` cookie (one for each account) that lets this browser past the account's limit on failed sign-ins.", body = User),
        (status = 429, description = "Too many tries. `Retry-After` says how long to wait.", body = crate::openapi::ApiError),
    ),
)]
async fn login(
    State(s): State<AppState>,
    caller: Caller,
    headers: HeaderMap,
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
    // A browser this account has signed in on isn't held up by its
    // username's limit, whatever its address. Looked up for a name with no
    // account too (as no one's), so the time it takes doesn't tell which
    // names have one.
    let user_id = found.as_ref().map_or(Uuid::nil(), |(user, _)| user.id);
    let device = auth::device_token(&headers, user_id);
    let known = match device {
        Some(token) => {
            accounts::known_device(&s.pool, user_id, &auth::hash_secret(token)).await?
                && found.is_some()
        }
        None => false,
    };
    let tried = match (&name, known) {
        (Some(name), true) => Ok(limits.known_browser_try(name, caller.ip)),
        _ => limits.username_try(name.as_deref(), caller.ip, Instant::now()),
    };
    let attempt = match tried {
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
    sign_in(&s, &caller, user, StatusCode::OK, device.filter(|_| known)).await
}

#[utoipa::path(
    post,
    path = "/auth/logout",
    summary = "Sign out",
    responses((status = 204, description = "Signed out; the session cookie is cleared.")),
)]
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

#[utoipa::path(
    put,
    path = "/account/password",
    summary = "Change your own password",
    description = "A view-only account may do this too, when signed in with its password (not with a token). After 10 wrong current passwords in 15 minutes the account must wait.",
    responses(
        (status = 204),
        (status = 429, description = "Too many wrong current passwords. `Retry-After` says how long to wait.", body = crate::openapi::ApiError),
    ),
)]
async fn change_password(
    State(s): State<AppState>,
    CurrentUser(user): CurrentUser,
    headers: HeaderMap,
    Json(body): Json<ChangePassword>,
) -> AppResult<Response> {
    // Wrong current passwords count against the account, so a session left
    // open can't be used to guess the password behind it.
    if let Err(wait) = PASSWORD_CHANGES.take(user.id, Instant::now()) {
        tracing::warn!(user = %user.id, "too many wrong current passwords");
        return Ok(crate::ratelimit::too_many(
            wait,
            "Too many wrong passwords. Try again later.",
        ));
    }
    let current = accounts::password_hash(&s.pool, user.id).await?;
    if !auth::verify_password(&body.current_password, Some(current)).await {
        return Err(AppError::BadRequest(
            "Your current password isn't right.".into(),
        ));
    }
    PASSWORD_CHANGES.refund(&user.id);
    auth::check_password(&body.new_password)?;
    let hash = auth::hash_password(&body.new_password).await?;
    // Stay signed in here, and known here; sign out everywhere else and
    // revoke API tokens.
    let keep = auth::session_token(&headers).map(auth::hash_secret);
    let device = auth::device_token(&headers, user.id).map(auth::hash_secret);
    accounts::set_password(&s.pool, user.id, &hash, keep.as_deref(), device.as_deref()).await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

/// Wrong current passwords on Change password, per account.
static PASSWORD_CHANGES: std::sync::LazyLock<crate::ratelimit::Limiter<Uuid>> =
    std::sync::LazyLock::new(|| {
        crate::ratelimit::Limiter::new(
            crate::ratelimit::LOGIN_FAILURES,
            crate::ratelimit::LOGIN_WINDOW,
        )
    });

#[utoipa::path(
    get,
    path = "/account/tokens",
    summary = "Your API tokens",
    responses((status = 200, body = [ApiToken])),
)]
async fn tokens(
    State(s): State<AppState>,
    CurrentUser(user): CurrentUser,
) -> AppResult<Json<Vec<ApiToken>>> {
    Ok(Json(accounts::list_tokens(&s.pool, user.id).await?))
}

/// The longest a token can be set to last: ten years.
const MAX_TOKEN_DAYS: i64 = 3650;

/// When a token made now to last `days` stops working: never when left out.
fn token_expiry(days: Option<i64>) -> AppResult<Option<chrono::DateTime<chrono::Utc>>> {
    match days {
        None => Ok(None),
        Some(days) if (1..=MAX_TOKEN_DAYS).contains(&days) => {
            Ok(Some(crate::db::now() + chrono::Duration::days(days)))
        }
        Some(_) => Err(AppError::BadRequest(format!(
            "A token lasts between 1 and {MAX_TOKEN_DAYS} days, or leave it out for one \
             that doesn't expire."
        ))),
    }
}

/// A new token is `write` unless it says otherwise: enough for the slicer
/// script and a scale, and not for backups, accounts or server settings.
#[utoipa::path(
    post,
    path = "/account/tokens",
    summary = "Make an API token",
    description = "A view-only account may do this too, when signed in with its password: its tokens only read.",
    responses((status = 201, description = "The token. Its secret is shown this once.", body = NewApiToken)),
)]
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
    let expires_at = token_expiry(body.expires_in_days)?;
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

#[utoipa::path(
    get,
    path = "/account/spoolman-tokens",
    summary = "Your Spoolman tokens",
    description = "Tokens for the Spoolman-compatible API that Moonraker (Klipper), the Snapmaker U1 Extended Firmware and apps such as SpoolPainter and SpoolSense call, at `/spoolman/<secret>/api/v1`.",
    responses((status = 200, body = [SpoolmanToken])),
)]
async fn spoolman_tokens(
    State(s): State<AppState>,
    CurrentUser(user): CurrentUser,
) -> AppResult<Json<Vec<SpoolmanToken>>> {
    Ok(Json(spoolman::list_tokens(&s.pool, user.id).await?))
}

/// A Spoolman token's secret goes in an address, so it's plain letters and
/// digits: the prefix, then 32 random bytes in hex.
#[utoipa::path(
    post,
    path = "/account/spoolman-tokens",
    summary = "Make a Spoolman token",
    description = "The printer or app is given `<Rollcall's address>/spoolman/<secret>` as its Spoolman server. With it, it reads your spools, reports the filament it uses and links NFC tags; it works nowhere else. `client` says which printer or app it's for, for its setup steps. With `expires_in_days` it stops working after that many days. A view-only account can't make one.",
    responses((status = 201, description = "The token. Its secret is shown this once.", body = NewSpoolmanToken)),
)]
async fn create_spoolman_token(
    State(s): State<AppState>,
    CurrentUser(user): CurrentUser,
    Json(body): Json<CreateSpoolmanToken>,
) -> AppResult<(StatusCode, Json<NewSpoolmanToken>)> {
    let name = body.name.trim();
    if name.is_empty() {
        return Err(AppError::BadRequest("Give the token a name.".into()));
    }
    let expires_at = token_expiry(body.expires_in_days)?;
    let secret = format!("{}{}", crate::spoolman::TOKEN_PREFIX, auth::new_secret());
    let token = spoolman::create_token(
        &s.pool,
        user.id,
        name,
        body.client,
        &auth::hash_secret(&secret),
        expires_at,
    )
    .await?;
    Ok((
        StatusCode::CREATED,
        Json(NewSpoolmanToken { token, secret }),
    ))
}

#[utoipa::path(
    delete,
    path = "/account/spoolman-tokens/{id}",
    summary = "Delete a Spoolman token",
    description = "A printer using it is refused from then on, and its open connection is closed within a minute.",
    responses((status = 204)),
)]
async fn delete_spoolman_token(
    State(s): State<AppState>,
    CurrentUser(user): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<StatusCode> {
    spoolman::delete_token(&s.pool, user.id, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    delete,
    path = "/account/tokens/{id}",
    summary = "Delete an API token",
    description = "A view-only account may do this too, when signed in with its password.",
    responses((status = 204)),
)]
async fn delete_token(
    State(s): State<AppState>,
    CurrentUser(user): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<StatusCode> {
    accounts::delete_token(&s.pool, user.id, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    get,
    path = "/users",
    summary = "Every account",
    responses((status = 200, body = [User])),
    security(("session" = ["admin"]), ("token" = ["admin"])),
)]
async fn users(State(s): State<AppState>, _: Admin) -> AppResult<Json<Vec<User>>> {
    Ok(Json(accounts::list_users(&s.pool).await?))
}

/// An admin can add an account even while registration is off, and say
/// what it may do: a member unless `role` says otherwise.
#[utoipa::path(
    post,
    path = "/users",
    summary = "Add an account",
    responses((status = 201, body = User)),
    security(("session" = ["admin"]), ("token" = ["admin"])),
)]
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

#[utoipa::path(
    put,
    path = "/users/{id}",
    summary = "Change an account's role",
    responses((status = 200, body = User)),
    security(("session" = ["admin"]), ("token" = ["admin"])),
)]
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
    // What the account may reach goes by its role, and its printers'
    // connections check that when they start.
    s.printers.restart_owned(id).await;
    Ok(Json(user))
}

#[utoipa::path(
    delete,
    path = "/users/{id}",
    summary = "Delete an account and everything in it",
    responses((status = 204)),
    security(("session" = ["admin"]), ("token" = ["admin"])),
)]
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

#[utoipa::path(
    put,
    path = "/users/{id}/password",
    summary = "Set an account's password",
    responses((status = 204)),
    security(("session" = ["admin"]), ("token" = ["admin"])),
)]
async fn reset_password(
    State(s): State<AppState>,
    _: Admin,
    Path(id): Path<Uuid>,
    Json(body): Json<SetPassword>,
) -> AppResult<StatusCode> {
    auth::check_password(&body.password)?;
    let hash = auth::hash_password(&body.password).await?;
    accounts::set_password(&s.pool, id, &hash, None, None).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn current_admin_settings(s: &AppState) -> AppResult<AdminSettings> {
    Ok(AdminSettings {
        registration_enabled: accounts::registration_enabled(&s.pool).await?,
        local_network_for_all: accounts::local_network_for_all(&s.pool).await?,
        customer_links: crate::repo::orders::quote_links_on(&s.pool).await?,
        storage_quota_mb: storage::quota_mb(&s.pool).await?,
    })
}

#[utoipa::path(
    get,
    path = "/admin/settings",
    summary = "Server settings",
    responses((status = 200, body = AdminSettings)),
    security(("session" = ["admin"]), ("token" = ["admin"])),
)]
async fn admin_settings(State(s): State<AppState>, _: Admin) -> AppResult<Json<AdminSettings>> {
    Ok(Json(current_admin_settings(&s).await?))
}

#[utoipa::path(
    put,
    path = "/admin/settings",
    summary = "Change server settings",
    responses((status = 200, body = AdminSettings)),
    security(("session" = ["admin"]), ("token" = ["admin"])),
)]
async fn update_admin_settings(
    State(s): State<AppState>,
    _: Admin,
    Json(body): Json<UpdateAdminSettings>,
) -> AppResult<Json<AdminSettings>> {
    let hosted = crate::net::hosted();
    // Refused before anything is saved.
    if hosted && body.local_network_for_all == Some(true) {
        return Err(AppError::BadRequest(crate::net::HOSTED_LOCAL_OFF.into()));
    }
    if let Some(on) = body.registration_enabled {
        accounts::set_registration_enabled(&s.pool, on).await?;
    }
    if let Some(on) = body.customer_links {
        crate::repo::orders::set_quote_links(&s.pool, on).await?;
    }
    match (hosted, body.local_network_for_all) {
        (_, None) => {}
        // Off is stored, over whatever a restore brought in. It read as off
        // already, so no printer connection changes. (On was refused above.)
        (true, Some(on)) => {
            accounts::set_local_network_for_all(&s.pool, on).await?;
        }
        (false, Some(on)) => {
            if accounts::local_network_for_all(&s.pool).await? != on {
                accounts::set_local_network_for_all(&s.pool, on).await?;
                // Printer connections check it when they start.
                s.printers.restart_all().await;
            }
        }
    }
    if let Some(mb) = body.storage_quota_mb {
        storage::set_quota_mb(&s.pool, mb).await?;
    }
    Ok(Json(current_admin_settings(&s).await?))
}
