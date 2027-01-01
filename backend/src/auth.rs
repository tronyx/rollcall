//! Sign-in: password hashing, session cookies, API tokens, and the
//! middleware that requires one of them on every protected API route.

use crate::{
    AppState,
    error::{AppError, AppResult},
    models::{Role, TokenScope, User},
    repo::accounts::{self, TokenUser},
    site::Caller,
};
use argon2::{Argon2, PasswordHash, PasswordHasher, PasswordVerifier, password_hash::SaltString};
use axum::{
    extract::{FromRequestParts, Request, State},
    http::{HeaderMap, HeaderName, HeaderValue, Method, header, request::Parts},
    middleware::Next,
    response::{AppendHeaders, Response},
};
use chrono::{DateTime, Duration, Utc};
use rand_core::{OsRng, RngCore};
use sha2::{Digest, Sha256};
use std::path::Path;
use std::sync::{Arc, OnceLock};
use tokio::sync::Semaphore;
use uuid::Uuid;

pub const SESSION_COOKIE: &str = "rollcall_session";
/// The session cookie's name on HTTPS at the site's root. A browser takes a
/// `__Host-` cookie only from this host itself, so another host under the
/// same domain can't plant one to sign the browser into its own account.
pub const HOST_SESSION_COOKIE: &str = "__Host-rollcall_session";
/// The cookie that marks a browser the account has signed in on (see
/// [`crate::repo::accounts::known_device`]), and its `__Host-` name on
/// HTTPS at the site's root.
pub const DEVICE_COOKIE: &str = "rollcall_device";
pub const HOST_DEVICE_COOKIE: &str = "__Host-rollcall_device";
/// A browser is remembered this long after it last signed in: the most a
/// browser keeps a cookie.
pub const DEVICE_DAYS: i64 = 400;
/// A session lasts this long after it was last used.
pub const SESSION_DAYS: i64 = 30;
/// However much it is used, a session ends this long after signing in.
pub const SESSION_MAX_DAYS: i64 = 90;
/// API tokens start with this, so they're easy to recognize.
pub const TOKEN_PREFIX: &str = "rc_";

pub fn session_expiry() -> DateTime<Utc> {
    Utc::now() + Duration::days(SESSION_DAYS)
}

/// 32 random bytes as hex.
pub fn new_secret() -> String {
    let mut bytes = [0u8; 32];
    OsRng.fill_bytes(&mut bytes);
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Sessions and tokens are stored as the SHA-256 of their secret.
pub fn hash_secret(secret: &str) -> Vec<u8> {
    Sha256::digest(secret.as_bytes()).to_vec()
}

/// A connector's key starts with this. It is no API token and no Spoolman
/// token: it is kept in the connectors' own table, which nothing that signs a
/// request in ever reads, so it opens the connector's tunnel,
/// sends the slices an admin lets it, and does nothing else.
pub const CONNECTOR_KEY_PREFIX: &str = "rch_";

/// A new key for a connector: the prefix, then 32 random bytes in hex.
pub fn new_connector_key() -> String {
    format!("{CONNECTOR_KEY_PREFIX}{}", new_secret())
}

/// Whether `key` is written like a connector's key. Anything else is never
/// looked up.
fn connector_key_shaped(key: &str) -> bool {
    key.strip_prefix(CONNECTOR_KEY_PREFIX)
        .is_some_and(|secret| {
            secret.len() == 64
                && secret
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        })
}

/// The paired connector `key` belongs to. None for anything that isn't
/// written like a connector's key, and for a key no connector has: one that was
/// never given out, or whose connector was removed. The key is found by its
/// SHA-256, and the stored hash is compared again in constant time
/// ([`crate::repo::connectors::by_key`]).
pub async fn connector_key(
    pool: &crate::db::Db,
    key: &str,
) -> AppResult<Option<crate::models::Connector>> {
    if !connector_key_shaped(key) {
        return Ok(None);
    }
    crate::repo::connectors::by_key(pool, &hash_secret(key)).await
}

/// A connector's pairing code and Rollcall's first-account setup code: one
/// shape, and one hash, shared with the connector ([`rollcall_link::code`]).
pub use rollcall_link::code::{new_setup_code, pairing_code_hash};

pub fn check_username(username: &str) -> AppResult<String> {
    let u = username.trim();
    let ok = (1..=40).contains(&u.len())
        && u.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'));
    if !ok {
        return Err(AppError::BadRequest(
            "Use 1 to 40 letters, numbers, dots, dashes or underscores for the username.".into(),
        ));
    }
    Ok(u.to_string())
}

/// The fewest characters a new password may have. Passwords set before
/// this rule keep working.
pub const MIN_PASSWORD: usize = 12;

pub fn check_password(password: &str) -> AppResult<()> {
    let n = password.chars().count();
    if !(MIN_PASSWORD..=200).contains(&n) {
        return Err(AppError::BadRequest(format!(
            "Use a password of at least {MIN_PASSWORD} characters."
        )));
    }
    Ok(())
}

/// The code that creating the first account asks for, while there is none.
#[derive(Clone)]
pub struct SetupCode {
    code: Arc<str>,
    /// Where it was written too (`SETUP_CODE_PATH`).
    file: Option<Arc<Path>>,
}

impl SetupCode {
    /// A new code, also in `file` if there is one. When it can't be written
    /// there, the log still has it.
    pub fn new(file: Option<&Path>) -> SetupCode {
        let code = new_setup_code();
        if let Some(file) = file
            && let Err(e) = write_private(file, &format!("{code}\n"))
        {
            tracing::warn!("couldn't write the setup code to {}: {e}", file.display());
        }
        SetupCode {
            code: code.into(),
            file: file.map(Arc::from),
        }
    }

    pub fn code(&self) -> &str {
        &self.code
    }

    pub fn matches(&self, typed: &str) -> bool {
        setup_code_matches(&self.code, typed)
    }

    /// There is an account now.
    pub fn used(&self) {
        if let Some(file) = &self.file {
            SetupCode::forget(file);
        }
    }

    /// Deletes the file: there is an account, so its code is of no use.
    pub fn forget(file: &Path) {
        match std::fs::remove_file(file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                tracing::warn!(
                    "couldn't delete the setup code's file {}: {e}",
                    file.display()
                );
            }
            _ => {}
        }
    }
}

/// For tests.
impl From<&str> for SetupCode {
    fn from(code: &str) -> SetupCode {
        SetupCode {
            code: code.into(),
            file: None,
        }
    }
}

/// Writes a new file that on Unix only this user can read; on Windows its
/// folder decides.
fn write_private(file: &Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    // One from an earlier start may have other permissions.
    match std::fs::remove_file(file) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(file)?.write_all(text.as_bytes())
}

/// Whether `typed` is the setup code, ignoring case, spaces and dashes.
pub fn setup_code_matches(code: &str, typed: &str) -> bool {
    let plain = |s: &str| -> Vec<u8> {
        s.bytes()
            .filter(|b| !matches!(b, b' ' | b'-'))
            .map(|b| b.to_ascii_uppercase())
            .collect()
    };
    let (want, got) = (plain(code), plain(typed));
    // The same time whatever the typed code shares with the right one.
    want.len() == got.len() && want.iter().zip(&got).fold(0, |d, (a, b)| d | (a ^ b)) == 0
}

/// Each Argon2 hash takes about 19 MiB and a core for a moment, so only a
/// few run at once; the rest wait their turn rather than use up the memory.
fn hashing() -> &'static Semaphore {
    static PERMITS: OnceLock<Semaphore> = OnceLock::new();
    PERMITS.get_or_init(|| {
        let cores = std::thread::available_parallelism().map_or(2, |n| n.get());
        Semaphore::new(cores.clamp(2, 8))
    })
}

/// Argon2id with a random salt. Runs off the async threads, since it's slow on purpose.
pub async fn hash_password(password: &str) -> AppResult<String> {
    let password = password.to_owned();
    let _permit = hashing()
        .acquire()
        .await
        .map_err(|e| AppError::Internal(e.into()))?;
    tokio::task::spawn_blocking(move || {
        let mut salt = [0u8; 16];
        OsRng.fill_bytes(&mut salt);
        let salt = SaltString::encode_b64(&salt).map_err(|e| anyhow::anyhow!("salt: {e}"))?;
        Argon2::default()
            .hash_password(password.as_bytes(), &salt)
            .map(|h| h.to_string())
            .map_err(|e| AppError::Internal(anyhow::anyhow!("hashing a password: {e}")))
    })
    .await
    .map_err(|e| AppError::Internal(e.into()))?
}

/// Checks a password against a stored hash. With no hash (an unknown
/// username) it checks against a throwaway one, so both cases take as long.
pub async fn verify_password(password: &str, hash: Option<String>) -> bool {
    let password = password.to_owned();
    let Ok(_permit) = hashing().acquire().await else {
        return false;
    };
    tokio::task::spawn_blocking(move || {
        let found = hash.is_some();
        let hash = hash.unwrap_or_else(|| dummy_hash().to_owned());
        let Ok(parsed) = PasswordHash::new(&hash) else {
            return false;
        };
        let ok = Argon2::default()
            .verify_password(password.as_bytes(), &parsed)
            .is_ok();
        found && ok
    })
    .await
    .unwrap_or(false)
}

fn dummy_hash() -> &'static str {
    static HASH: OnceLock<String> = OnceLock::new();
    HASH.get_or_init(|| {
        let salt = SaltString::encode_b64(&[7u8; 16]).expect("static salt");
        Argon2::default()
            .hash_password(b"not a real password", &salt)
            .expect("hashing the dummy password")
            .to_string()
    })
}

/// The session cookie's token, if the request has one: the `__Host-` cookie
/// first, then the plain one (under a base path, on plain HTTP, and from
/// before the `__Host-` name). Which one may sign in is [`signed_in`]'s
/// business.
pub fn session_token(headers: &HeaderMap) -> Option<&str> {
    cookie_value(headers, HOST_SESSION_COOKIE).or_else(|| cookie_value(headers, SESSION_COOKIE))
}

/// The known-browser cookie's token for this account, if the request has
/// one. Each account has a cookie of its own (its id in the name), so a
/// browser stays known for every account signed in on it; the one name of
/// 0.8.0 is read too. Only a well-formed token counts.
pub fn device_token(headers: &HeaderMap, user_id: Uuid) -> Option<&str> {
    let (host, plain) = device_cookie_names(user_id);
    [
        host.as_str(),
        plain.as_str(),
        HOST_DEVICE_COOKIE,
        DEVICE_COOKIE,
    ]
    .into_iter()
    .find_map(|name| cookie_value(headers, name))
    .filter(|t| t.len() == 64 && t.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// The known-browser cookie's names for an account: the `__Host-` one and
/// the plain one.
fn device_cookie_names(user_id: Uuid) -> (String, String) {
    let plain = format!("{DEVICE_COOKIE}_{}", user_id.simple());
    (format!("__Host-{plain}"), plain)
}

/// The value of the cookie called `name`.
fn cookie_value<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(k, _)| *k == name)
        .map(|(_, v)| v)
}

/// The `Set-Cookie` header that marks this browser as one the account has
/// signed in on, with the same rules as the session cookie's.
pub fn device_cookie(token: &str, user_id: Uuid, caller: &Caller) -> (HeaderName, HeaderValue) {
    let secure = if caller.https { "; Secure" } else { "" };
    let path = caller.cookie_path.as_str();
    let (host, plain) = device_cookie_names(user_id);
    let name = if host_cookie(caller) { host } else { plain };
    let max_age = DEVICE_DAYS * 24 * 60 * 60;
    let text =
        format!("{name}={token}; Path={path}; HttpOnly; SameSite=Lax; Max-Age={max_age}{secure}");
    (
        header::SET_COOKIE,
        HeaderValue::from_str(&text).expect("cookie is ASCII"),
    )
}

/// The API token a request carries. When there is one, the session cookie
/// isn't looked at.
pub(crate) fn bearer_token(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(header::AUTHORIZATION)?
        .to_str()
        .ok()?
        .strip_prefix("Bearer ")
        .map(str::trim)
}

/// Whether a request comes from an HTTPS page at the site's root, by the
/// browser's own word: `caller.https` alone may come from `PUBLIC_URL` for
/// a page opened over plain HTTP, where a `__Host-` cookie is refused.
/// Browsers send `Sec-Fetch-Site` from HTTPS pages and localhost only, and
/// a loopback `Host` is left out for localhost. Where it can't tell, a
/// plain session cookie counts, as it did before.
fn secure_root(caller: &Caller, headers: &HeaderMap) -> bool {
    let host = headers
        .get(header::HOST)
        .and_then(|h| h.to_str().ok())
        .unwrap_or_default();
    let name = host
        .rsplit_once(':')
        .filter(|(_, port)| port.bytes().all(|b| b.is_ascii_digit()))
        .map_or(host, |(name, _)| name)
        .to_ascii_lowercase();
    let loopback = name == "localhost"
        || name.ends_with(".localhost")
        || name == "[::1]"
        || name.starts_with("127.");
    host_cookie(caller) && headers.contains_key("sec-fetch-site") && !loopback
}

/// Whether the session cookie for this caller is the `__Host-` one: on
/// HTTPS at the root.
pub fn host_cookie(caller: &Caller) -> bool {
    caller.https && caller.cookie_path == "/"
}

/// The `Set-Cookie` headers that start a session (`Some(token)`) or end it.
///
/// The cookie is kept to Rollcall's own path (`BASE_PATH`), and marked
/// `Secure` when the page is on HTTPS (see [`crate::site::Site::is_https`]).
/// On HTTPS at the root it is the `__Host-` cookie. The plain cookie at the
/// root is cleared whenever another is set, so one from before (from before
/// the base path, or the `__Host-` name) can't shadow the new one.
pub fn session_cookies(
    token: Option<&str>,
    caller: &Caller,
) -> AppendHeaders<Vec<(HeaderName, HeaderValue)>> {
    let secure = if caller.https { "; Secure" } else { "" };
    let path = caller.cookie_path.as_str();
    let host = caller.https && path == "/";
    let cookie = |name: &str, value: &str, path: &str, max_age: i64| {
        let text = format!(
            "{name}={value}; Path={path}; HttpOnly; SameSite=Lax; \
             Max-Age={max_age}{secure}"
        );
        (
            header::SET_COOKIE,
            HeaderValue::from_str(&text).expect("cookie is ASCII"),
        )
    };
    let name = if host {
        HOST_SESSION_COOKIE
    } else {
        SESSION_COOKIE
    };
    let mut cookies = vec![match token {
        Some(token) => cookie(name, token, path, SESSION_DAYS * 24 * 60 * 60),
        None => cookie(name, "", path, 0),
    }];
    if host || path != "/" {
        cookies.push(cookie(SESSION_COOKIE, "", "/", 0));
    }
    AppendHeaders(cookies)
}

/// Who a request comes from, and what it may do.
#[derive(Debug, Clone)]
pub struct SignedIn {
    /// The account as it is, whatever the request may do.
    pub user: User,
    /// The API token's scope, for a request that carries a token.
    pub scope: Option<TokenScope>,
    /// Signed in with a plain session cookie that can be given the
    /// `__Host-` name now (see [`signed_in`]).
    pub old_cookie: bool,
}

/// What a request may do: the account's role, narrowed by the scope of the
/// API token it came with, if any. A token never does more than its
/// account, so a viewer's token only reads whatever its scope says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rights {
    pub role: Role,
    pub scope: Option<TokenScope>,
}

impl Rights {
    /// A view-only account: it looks and changes nothing.
    pub fn view_only(self) -> bool {
        self.role == Role::Viewer
    }

    /// Whether the request may change things.
    pub fn can_write(self) -> bool {
        !self.view_only() && self.scope != Some(TokenScope::Read)
    }

    /// Whether the request may use what only admins can: an admin's
    /// session, or an admin's token with full access.
    pub fn is_admin(self) -> bool {
        self.role == Role::Admin && matches!(self.scope, None | Some(TokenScope::Full))
    }

    /// The role the request acts as: an admin's `read` or `write` token is
    /// a member's, not an admin's.
    fn acts_as(self) -> Role {
        match self.role {
            Role::Admin if !self.is_admin() => Role::Member,
            role => role,
        }
    }

    /// Why this request may not change anything, in the API's 403.
    pub fn refusal(self) -> AppError {
        if self.view_only() {
            AppError::Denied {
                code: "view_only",
                message: VIEW_ONLY.into(),
            }
        } else {
            AppError::Denied {
                code: "token_scope",
                message: READ_TOKEN.into(),
            }
        }
    }

    /// The changes a request that can't write may still make.
    ///
    /// Every MCP call is a POST, so those go through and the MCP server
    /// refuses the tools that write. A view-only account that is signed in
    /// (not one using a token) also looks after its own sign-in: its
    /// password, its API tokens, which only read, and deleting the Spoolman
    /// addresses it made before it became view only. Signing in and out
    /// need no account at all, so they never get here.
    fn may_still(self, method: &Method, path: &str) -> bool {
        if method == Method::POST && path == "/mcp" {
            return true;
        }
        if self.scope.is_some() {
            return false;
        }
        // And which shop it looks at: it may accept or turn down an invite
        // into one, as a viewer there too, and leave it.
        let shop_invite = path
            .strip_prefix("/orders/shop/invites/")
            .is_some_and(|rest| !rest.is_empty());
        (method == Method::PUT && path == "/account/password")
            || (method == Method::POST && shop_invite && path.ends_with("/accept"))
            || (method == Method::DELETE && shop_invite && !path.ends_with("/accept"))
            || (method == Method::DELETE && path == "/orders/shop")
            || (method == Method::POST && path == "/account/tokens")
            || (method == Method::DELETE && path.starts_with("/account/tokens/"))
            || (method == Method::DELETE && path.starts_with("/account/spoolman-tokens/"))
    }

    /// Refuses a request that changes something from a caller that may
    /// only look. This is the one place a view-only account and a `read`
    /// token are held to reading, for every route behind `require_user`.
    pub fn check(self, method: &Method, path: &str) -> AppResult<()> {
        let reads = matches!(*method, Method::GET | Method::HEAD | Method::OPTIONS);
        if reads || self.can_write() || self.may_still(method, path) {
            return Ok(());
        }
        Err(self.refusal())
    }
}

const VIEW_ONLY: &str = "This account is view only, so it can't change anything. Ask an admin \
                         if you need to make changes.";
const READ_TOKEN: &str = "This API token is read-only, so it can't change anything. Use a token \
                          with write access.";
const EXPIRED_TOKEN: &str = "This API token has expired. Make a new one under Settings › Your \
                             account.";
const SIGN_IN: &str = "Sign in to use Rollcall.";

/// Who a session cookie or an API token belongs to. With a token, the
/// session cookie isn't looked at; an expired token is refused by name
/// rather than as an unknown one.
///
/// On HTTPS at the root the session cookie is the `__Host-` one, which a
/// host beside Rollcall under the same domain can't set, so a plain one
/// there was planted. It counts only for a session from before the
/// `__Host-` name whose browser hasn't sent that one back yet, and on a
/// page the browser says is secure it is given the `__Host-` one. (Sessions last [`SESSION_MAX_DAYS`] at
/// most, so the ones from before the `__Host-` name run out by themselves;
/// a later release can then refuse the plain cookie on HTTPS.)
pub async fn signed_in(
    state: &AppState,
    caller: &Caller,
    headers: &HeaderMap,
) -> AppResult<Option<SignedIn>> {
    if let Some(token) = bearer_token(headers) {
        return match accounts::token_user(&state.pool, &hash_secret(token)).await? {
            TokenUser::Found(user, scope) => Ok(Some(SignedIn {
                user,
                scope: Some(scope),
                old_cookie: false,
            })),
            TokenUser::Expired => Err(AppError::Unauthorized(EXPIRED_TOKEN.into())),
            TokenUser::Unknown => Ok(None),
        };
    }
    let (token, plain_name) = match cookie_value(headers, HOST_SESSION_COOKIE) {
        Some(token) => (token, false),
        None => match cookie_value(headers, SESSION_COOKIE) {
            Some(token) => (token, true),
            None => return Ok(None),
        },
    };
    let hash = hash_secret(token);
    let plain = plain_name && secure_root(caller, headers);
    let old_cookie = plain;
    let user =
        accounts::session_user(&state.pool, &hash, session_expiry(), plain, !plain_name).await?;
    Ok(user.map(|user| SignedIn {
        user,
        scope: None,
        old_cookie,
    }))
}

/// The signed-in account from a session cookie or an API token, as it is.
/// An expired token is nobody.
pub async fn user_from_headers(
    state: &AppState,
    caller: &Caller,
    headers: &HeaderMap,
) -> AppResult<Option<User>> {
    match signed_in(state, caller, headers).await {
        Ok(who) => Ok(who.map(|w| w.user)),
        Err(AppError::Unauthorized(_)) => Ok(None),
        Err(e) => Err(e),
    }
}

/// Middleware: lets the request through only for a signed-in account, and
/// only when that account (and its token) may make it.
pub async fn require_user(
    State(state): State<AppState>,
    mut req: Request,
    next: Next,
) -> Result<Response, AppError> {
    let caller = Caller::of(req.extensions(), req.headers());
    let who = signed_in(&state, &caller, req.headers())
        .await?
        .ok_or_else(|| AppError::Unauthorized(SIGN_IN.into()))?;
    // A session with the plain cookie gets the `__Host-` one now.
    let renew = who
        .old_cookie
        .then(|| session_token(req.headers()).map(str::to_owned))
        .flatten();
    let rights = Rights {
        role: who.user.role,
        scope: who.scope,
    };
    rights.check(req.method(), req.uri().path())?;
    req.extensions_mut().insert(rights);
    // Handlers see the account as the role this request acts as, so
    // nothing an admin's narrower token does counts as an admin doing it.
    req.extensions_mut()
        .insert(CurrentUser(who.user.acting_as(rights.acts_as())));
    let mut response = next.run(req).await;
    if let Some(token) = renew {
        let AppendHeaders(cookies) = session_cookies(Some(&token), &caller);
        for (name, value) in cookies {
            response.headers_mut().append(name, value);
        }
    }
    Ok(response)
}

/// The signed-in account, for handlers behind `require_user`. Its role is
/// the one the request acts as (see [`Rights`]).
#[derive(Debug, Clone)]
pub struct CurrentUser(pub User);

impl<S: Send + Sync> FromRequestParts<S> for CurrentUser {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Self::Rejection> {
        parts
            .extensions
            .get::<CurrentUser>()
            .cloned()
            .ok_or_else(|| AppError::Unauthorized(SIGN_IN.into()))
    }
}

impl<S: Send + Sync> FromRequestParts<S> for Rights {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Self::Rejection> {
        parts
            .extensions
            .get::<Rights>()
            .copied()
            .ok_or_else(|| AppError::Unauthorized(SIGN_IN.into()))
    }
}

/// The signed-in account, when the request may do what only admins can.
#[derive(Debug, Clone)]
pub struct Admin(pub User);

impl<S: Send + Sync> FromRequestParts<S> for Admin {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let CurrentUser(user) = CurrentUser::from_request_parts(parts, state).await?;
        let rights = Rights::from_request_parts(parts, state).await?;
        if rights.is_admin() {
            return Ok(Admin(user));
        }
        // An admin's own token that isn't allowed this far.
        if rights.role == Role::Admin {
            return Err(AppError::Denied {
                code: "token_scope",
                message: "This API token can't use admin features. Use a token with full \
                          access."
                    .into(),
            });
        }
        Err(AppError::Forbidden("Only an admin can do that.".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_setup_codes_file_goes_with_the_first_account() {
        let file = std::env::temp_dir().join(format!("rollcall-code-{}", uuid::Uuid::new_v4()));
        let read = || std::fs::read_to_string(&file).unwrap();
        let first = SetupCode::new(Some(&file));
        assert_eq!(read().trim(), first.code());
        assert!(first.matches(&read()[..read().len() - 1]));
        // A start without an account makes a new one.
        let code = SetupCode::new(Some(&file));
        assert_eq!(read().trim(), code.code());
        code.used();
        assert!(!file.exists());
        // And nothing there is fine.
        SetupCode::forget(&file);
    }

    fn rights(role: Role, scope: Option<TokenScope>) -> Rights {
        Rights { role, scope }
    }

    #[test]
    fn a_connector_key_has_one_shape() {
        let key = new_connector_key();
        assert_eq!(key.len(), 68);
        assert!(connector_key_shaped(&key));
        assert_ne!(key, new_connector_key());
        let secret = &key[4..];
        for not_one in [
            secret.to_string(),
            format!("rc_{secret}"),
            format!("rcsm_{secret}"),
            format!("RCH_{secret}"),
            format!(
                "rch_{}",
                secret.to_uppercase().replace(char::is_numeric, "A")
            ),
            format!("rch_{}", &secret[1..]),
            format!("rch_{secret}0"),
            format!(" rch_{secret}"),
            format!("rch_{}g", &secret[1..]),
            String::new(),
        ] {
            assert!(!connector_key_shaped(&not_one), "{not_one}");
        }
    }

    #[test]
    fn reading_is_for_everyone_and_writing_is_not() {
        for role in [Role::Admin, Role::Member, Role::Viewer] {
            for scope in [
                None,
                Some(TokenScope::Read),
                Some(TokenScope::Write),
                Some(TokenScope::Full),
            ] {
                let r = rights(role, scope);
                for method in [Method::GET, Method::HEAD, Method::OPTIONS] {
                    assert!(r.check(&method, "/spools").is_ok(), "{r:?} {method}");
                }
                let writes = role != Role::Viewer && scope != Some(TokenScope::Read);
                assert_eq!(r.can_write(), writes, "{r:?}");
                for method in [Method::POST, Method::PUT, Method::PATCH, Method::DELETE] {
                    assert_eq!(
                        r.check(&method, "/spools/1").is_ok(),
                        writes,
                        "{r:?} {method}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_viewer_keeps_its_own_sign_in_and_a_token_keeps_nothing() {
        let viewer = rights(Role::Viewer, None);
        assert!(viewer.check(&Method::PUT, "/account/password").is_ok());
        assert!(viewer.check(&Method::POST, "/account/tokens").is_ok());
        assert!(viewer.check(&Method::DELETE, "/account/tokens/abc").is_ok());
        assert!(viewer.check(&Method::POST, "/mcp").is_ok());
        // It answers invites into a shop, and leaves one.
        assert!(
            viewer
                .check(&Method::POST, "/orders/shop/invites/abc/accept")
                .is_ok()
        );
        assert!(
            viewer
                .check(&Method::DELETE, "/orders/shop/invites/abc")
                .is_ok()
        );
        assert!(viewer.check(&Method::DELETE, "/orders/shop").is_ok());
        // Nothing that only looks like one of those.
        for (method, path) in [
            (Method::POST, "/orders/shop/invites/"),
            (Method::POST, "/orders/shop/invites/abc"),
            (Method::DELETE, "/orders/shop/invites/"),
            (Method::DELETE, "/orders/shop/invites/abc/accept"),
            (Method::POST, "/orders/invites"),
            (Method::POST, "/orders/shop"),
            (Method::POST, "/account/password"),
            (Method::PUT, "/account/tokens"),
            (Method::DELETE, "/account/tokens"),
            (Method::PUT, "/mcp/settings"),
            (Method::DELETE, "/mcp"),
            (Method::PUT, "/users/1/password"),
            (Method::PUT, "/settings"),
        ] {
            let refused = viewer.check(&method, path).unwrap_err();
            assert!(
                matches!(
                    refused,
                    AppError::Denied {
                        code: "view_only",
                        ..
                    }
                ),
                "{method} {path}"
            );
        }
        // With a token, only MCP's reading is left, whoever it belongs to.
        for r in [
            rights(Role::Viewer, Some(TokenScope::Full)),
            rights(Role::Admin, Some(TokenScope::Read)),
        ] {
            assert!(r.check(&Method::POST, "/mcp").is_ok());
            assert!(r.check(&Method::PUT, "/account/password").is_err());
            assert!(r.check(&Method::POST, "/account/tokens").is_err());
            assert!(
                r.check(&Method::POST, "/orders/shop/invites/abc/accept")
                    .is_err()
            );
            assert!(r.check(&Method::DELETE, "/orders/shop").is_err());
        }
        let read = rights(Role::Member, Some(TokenScope::Read));
        assert!(matches!(
            read.check(&Method::POST, "/spools").unwrap_err(),
            AppError::Denied {
                code: "token_scope",
                ..
            }
        ));
    }

    #[test]
    fn only_an_admins_session_or_full_token_is_an_admin() {
        assert!(rights(Role::Admin, None).is_admin());
        assert!(rights(Role::Admin, Some(TokenScope::Full)).is_admin());
        assert!(!rights(Role::Admin, Some(TokenScope::Write)).is_admin());
        assert!(!rights(Role::Admin, Some(TokenScope::Read)).is_admin());
        assert!(!rights(Role::Member, Some(TokenScope::Full)).is_admin());
        assert!(!rights(Role::Viewer, None).is_admin());
        // A narrower token acts as a member, and a viewer stays a viewer.
        assert_eq!(
            rights(Role::Admin, Some(TokenScope::Write)).acts_as(),
            Role::Member
        );
        assert_eq!(rights(Role::Admin, None).acts_as(), Role::Admin);
        assert_eq!(
            rights(Role::Viewer, Some(TokenScope::Full)).acts_as(),
            Role::Viewer
        );
    }
}
