//! Signing in to the connector's page: one password, set with the setup code
//! from the log, and sessions kept in memory.
//!
//! No line logged here has a password, a setup code or a session's token
//! in it. Wrong tries are logged by address only.

use super::error;
use crate::state::{StateError, Store};
use argon2::{Argon2, PasswordHash, PasswordHasher, PasswordVerifier, password_hash::SaltString};
use axum::{
    Json, Router,
    extract::{ConnectInfo, FromRequest, Request, State, rejection::JsonRejection},
    http::{HeaderMap, HeaderValue, Method, StatusCode, header},
    middleware::Next,
    response::{IntoResponse, Response},
    routing::{get, post, put},
};
use rand_core::{OsRng, RngCore};
use rollcall_link::code;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    hash::Hash,
    net::{IpAddr, Ipv6Addr, SocketAddr},
    sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError},
    time::{Duration, Instant},
};
use tokio::sync::Semaphore;

/// The session cookie's name. With `__Host-`, a browser takes it only over
/// HTTPS, for the whole page and for this host alone.
pub const SESSION_COOKIE: &str = "__Host-connector_session";
/// However much it is used, a session ends this long after signing in.
pub const SESSION_LENGTH: Duration = Duration::from_secs(12 * 60 * 60);
/// The fewest characters a password may have.
pub const MIN_PASSWORD: usize = 12;
/// The most characters a password may have, as in Rollcall.
pub const MAX_PASSWORD: usize = 200;
/// Wrong passwords and setup codes an address gets in [`TRY_WINDOW`].
pub const TRIES: u32 = 5;
pub const TRY_WINDOW: Duration = Duration::from_secs(10 * 60);
/// What every request that changes something carries in
/// `X-Requested-With`. A form on another site can't send the header.
pub const REQUESTED_WITH: &str = "rollcall-connector";
/// The most sessions kept at once; past it, the oldest ends.
const MAX_SESSIONS: usize = 64;

const WRONG_CODE: &str = "That setup code isn't right. It's in the container's log.";
const WRONG_PASSWORD: &str = "That password isn't right.";
const TOO_SHORT: &str = "Use at least 12 characters.";
const TOO_LONG: &str = "Use at most 200 characters.";

/// The page's password and sessions. Cheap to clone.
#[derive(Clone)]
pub struct Auth(Arc<Inner>);

struct Inner {
    store: Arc<Store>,
    /// Each session's start, by the SHA-256 of its token.
    sessions: Mutex<HashMap<[u8; 32], Instant>>,
    tries: Limiter,
    /// Held while the password is set or changed, so two can't pass each
    /// other.
    setting: tokio::sync::Mutex<()>,
    /// Each Argon2 hash takes about 19 MiB and a core for a moment.
    hashing: Semaphore,
}

/// The session a request came with, for the routes that end it or keep it.
#[derive(Clone, Copy)]
struct Session([u8; 32]);

impl Auth {
    /// The page's sign-in for the connector whose state `store` holds. While
    /// no password is set, a new setup code is made at every start and
    /// written to the log (only its hash is kept): whoever can read the
    /// container's log can set the password.
    pub fn new(store: Arc<Store>) -> Result<Auth, StateError> {
        let state = store.get();
        if state.password_hash.is_none() {
            let setup = code::new_setup_code();
            let hash = code::pairing_code_hash(&setup).expect("a new code is a code");
            store.update(|s| s.setup_code_hash = Some(hex(&hash)))?;
            let line = format!(
                "No password yet. To set one, open this Rollcall Connector's page and enter the setup code {setup}"
            );
            tracing::warn!("{line}");
            // Also straight to the console, so a log level set above
            // warnings can't hide it and leave no way to set the password.
            if !tracing::enabled!(tracing::Level::WARN) {
                eprintln!("{line}");
            }
        } else if state.setup_code_hash.is_some() {
            store.update(|s| s.setup_code_hash = None)?;
        }
        Ok(Auth(Arc::new(Inner {
            store,
            sessions: Mutex::default(),
            tries: Limiter::new(TRIES, TRY_WINDOW),
            setting: tokio::sync::Mutex::new(()),
            hashing: Semaphore::new(2),
        })))
    }

    /// The session a request's cookie names, if it is one that hasn't
    /// ended.
    fn session(&self, headers: &HeaderMap) -> Option<[u8; 32]> {
        self.session_at(headers, Instant::now())
    }

    /// [`Auth::session`] as it is at `now`.
    fn session_at(&self, headers: &HeaderMap, now: Instant) -> Option<[u8; 32]> {
        let token = cookie_value(headers, SESSION_COOKIE).and_then(unhex)?;
        let id: [u8; 32] = Sha256::digest(token).into();
        let mut sessions = lock(&self.0.sessions);
        let started = *sessions.get(&id)?;
        if now.saturating_duration_since(started) >= SESSION_LENGTH {
            sessions.remove(&id);
            return None;
        }
        Some(id)
    }

    /// Starts a session: the `Set-Cookie` that holds it.
    fn start_session(&self) -> HeaderValue {
        self.start_session_at(Instant::now())
    }

    /// [`Auth::start_session`], as if it were `now`.
    fn start_session_at(&self, now: Instant) -> HeaderValue {
        let mut token = [0u8; 32];
        OsRng.fill_bytes(&mut token);
        let id: [u8; 32] = Sha256::digest(token).into();
        let mut sessions = lock(&self.0.sessions);
        sessions.retain(|_, started| now.saturating_duration_since(*started) < SESSION_LENGTH);
        if sessions.len() >= MAX_SESSIONS
            && let Some(oldest) = sessions.iter().min_by_key(|(_, t)| **t).map(|(id, _)| *id)
        {
            sessions.remove(&oldest);
        }
        sessions.insert(id, now);
        let cookie = format!(
            "{SESSION_COOKIE}={}; Path=/; Secure; HttpOnly; SameSite=Strict; Max-Age={}",
            hex(&token),
            SESSION_LENGTH.as_secs()
        );
        HeaderValue::from_str(&cookie).expect("hex")
    }

    /// Whether `typed` is the setup code, in the same time whatever it
    /// shares with it.
    fn code_matches(&self, typed: &str) -> bool {
        let Some(want) = self.0.store.get().setup_code_hash.and_then(|h| unhex(&h)) else {
            return false;
        };
        code::pairing_code_hash(typed).is_some_and(|got| {
            got.len() == want.len() && got.iter().zip(&want).fold(0, |d, (a, b)| d | (a ^ b)) == 0
        })
    }

    /// Argon2id with a random salt, off the async threads.
    async fn hash(&self, password: &str) -> Option<String> {
        let password = password.to_owned();
        let _permit = self.0.hashing.acquire().await.ok()?;
        tokio::task::spawn_blocking(move || {
            let mut salt = [0u8; 16];
            OsRng.fill_bytes(&mut salt);
            let salt = SaltString::encode_b64(&salt).ok()?;
            Argon2::default()
                .hash_password(password.as_bytes(), &salt)
                .ok()
                .map(|hash| hash.to_string())
        })
        .await
        .ok()
        .flatten()
    }

    /// Whether `password` is the one `hash` was made from. With no hash,
    /// one is checked all the same, so the answer takes as long.
    async fn verify(&self, password: &str, hash: Option<String>) -> bool {
        let password = password.to_owned();
        let Ok(_permit) = self.0.hashing.acquire().await else {
            return false;
        };
        tokio::task::spawn_blocking(move || {
            let real = hash.is_some();
            let hash = hash.unwrap_or_else(|| dummy_hash().to_owned());
            let Ok(parsed) = PasswordHash::new(&hash) else {
                return false;
            };
            let right = Argon2::default()
                .verify_password(password.as_bytes(), &parsed)
                .is_ok();
            right && real
        })
        .await
        .unwrap_or(false)
    }

    /// Counts a try with a password or code from `ip`, or gives the 429
    /// that says it has had its tries.
    fn refuse_try(&self, ip: IpAddr) -> Option<Response> {
        let wait = self.0.tries.take(ip, Instant::now()).err()?;
        tracing::warn!(%ip, "too many wrong passwords or setup codes");
        Some(too_many(wait))
    }
}

/// A hash that matches no password, for [`Auth::verify`] to check when
/// there is no real one.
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

/// The routes of this module, for [`super::app`] to put behind [`guard`].
pub fn routes() -> Router<Auth> {
    Router::new()
        .route("/api/session", get(session))
        .route("/api/setup", post(setup))
        .route("/api/login", post(login))
        .route("/api/logout", post(logout))
        .route("/api/password", put(password))
}

/// Every API request passes through here. A request that changes
/// something needs `X-Requested-With: rollcall-connector` (403 without), and
/// every route but the session's, setup and sign-in needs a session (401
/// without). The answers are never kept by the browser.
pub async fn guard(State(auth): State<Auth>, mut req: Request, next: Next) -> Response {
    let reads = matches!(*req.method(), Method::GET | Method::HEAD | Method::OPTIONS);
    let marked = req
        .headers()
        .get("x-requested-with")
        .is_some_and(|v| v.as_bytes() == REQUESTED_WITH.as_bytes());
    let mut res = if !reads && !marked {
        error(
            StatusCode::FORBIDDEN,
            "forbidden",
            "This request needs the header X-Requested-With: rollcall-connector.",
        )
    } else {
        let open = matches!(
            req.uri().path(),
            "/api/session" | "/api/setup" | "/api/login"
        );
        match auth.session(req.headers()) {
            Some(id) => {
                req.extensions_mut().insert(Session(id));
                next.run(req).await
            }
            None if open => next.run(req).await,
            None => error(StatusCode::UNAUTHORIZED, "signed_out", "Sign in first."),
        }
    };
    res.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    res
}

#[derive(Serialize)]
struct SessionState {
    setup_needed: bool,
    signed_in: bool,
}

async fn session(State(auth): State<Auth>, headers: HeaderMap) -> Json<SessionState> {
    Json(SessionState {
        setup_needed: auth.0.store.get().password_hash.is_none(),
        signed_in: auth.session(&headers).is_some(),
    })
}

// No `Debug` on what is sent: it has a password in it.
#[derive(Deserialize)]
struct SetupBody {
    code: String,
    password: String,
}

async fn setup(
    State(auth): State<Auth>,
    ConnectInfo(from): ConnectInfo<SocketAddr>,
    Body(body): Body<SetupBody>,
) -> Response {
    let _setting = auth.0.setting.lock().await;
    if auth.0.store.get().password_hash.is_some() {
        return error(
            StatusCode::CONFLICT,
            "already_set",
            "This Rollcall Connector's password is already set. Sign in with it.",
        );
    }
    let ip = bucket(from.ip());
    if let Some(res) = auth.refuse_try(ip) {
        return res;
    }
    if !auth.code_matches(&body.code) {
        tracing::warn!(%ip, "a wrong setup code");
        return error(StatusCode::UNAUTHORIZED, "wrong_code", WRONG_CODE);
    }
    auth.0.tries.refund(&ip);
    if let Some(res) = refuse_password(&body.password) {
        return res;
    }
    let Some(hash) = auth.hash(&body.password).await else {
        return failed();
    };
    if let Err(e) = auth.0.store.update(|s| {
        s.password_hash = Some(hash);
        s.setup_code_hash = None;
    }) {
        tracing::error!(error = %e, "the password couldn't be kept");
        return failed();
    }
    tracing::info!(%ip, "the page's password was set");
    signed_in(auth.start_session())
}

#[derive(Deserialize)]
struct LoginBody {
    password: String,
}

async fn login(
    State(auth): State<Auth>,
    ConnectInfo(from): ConnectInfo<SocketAddr>,
    Body(body): Body<LoginBody>,
) -> Response {
    let Some(hash) = auth.0.store.get().password_hash else {
        return error(
            StatusCode::CONFLICT,
            "setup_needed",
            "Set this Rollcall Connector's password first.",
        );
    };
    let ip = bucket(from.ip());
    if let Some(res) = auth.refuse_try(ip) {
        return res;
    }
    if !auth.verify(&body.password, Some(hash)).await {
        tracing::warn!(%ip, "a wrong password");
        return error(StatusCode::UNAUTHORIZED, "wrong_password", WRONG_PASSWORD);
    }
    auth.0.tries.refund(&ip);
    tracing::info!(%ip, "signed in");
    signed_in(auth.start_session())
}

async fn logout(State(auth): State<Auth>, req: Request) -> Response {
    if let Some(Session(id)) = req.extensions().get::<Session>() {
        lock(&auth.0.sessions).remove(id);
    }
    let mut res = StatusCode::NO_CONTENT.into_response();
    let gone = format!("{SESSION_COOKIE}=; Path=/; Secure; HttpOnly; SameSite=Strict; Max-Age=0");
    res.headers_mut().insert(
        header::SET_COOKIE,
        HeaderValue::from_str(&gone).expect("a plain name"),
    );
    res
}

#[derive(Deserialize)]
struct PasswordBody {
    current: String,
    new: String,
}

async fn password(
    State(auth): State<Auth>,
    ConnectInfo(from): ConnectInfo<SocketAddr>,
    axum::Extension(Session(id)): axum::Extension<Session>,
    Body(body): Body<PasswordBody>,
) -> Response {
    let _setting = auth.0.setting.lock().await;
    let ip = bucket(from.ip());
    if let Some(res) = auth.refuse_try(ip) {
        return res;
    }
    let hash = auth.0.store.get().password_hash;
    if !auth.verify(&body.current, hash).await {
        tracing::warn!(%ip, "a wrong password");
        return error(StatusCode::UNAUTHORIZED, "wrong_password", WRONG_PASSWORD);
    }
    auth.0.tries.refund(&ip);
    if let Some(res) = refuse_password(&body.new) {
        return res;
    }
    let Some(hash) = auth.hash(&body.new).await else {
        return failed();
    };
    if let Err(e) = auth.0.store.update(|s| s.password_hash = Some(hash)) {
        tracing::error!(error = %e, "the password couldn't be kept");
        return failed();
    }
    // Whoever else knew the old password is signed out.
    lock(&auth.0.sessions).retain(|kept, _| *kept == id);
    tracing::info!(%ip, "the page's password was changed");
    StatusCode::NO_CONTENT.into_response()
}

/// The 400 for a new password that is too short or too long.
fn refuse_password(password: &str) -> Option<Response> {
    let n = password.chars().count();
    if n < MIN_PASSWORD {
        Some(error(StatusCode::BAD_REQUEST, "too_short", TOO_SHORT))
    } else if n > MAX_PASSWORD {
        Some(error(StatusCode::BAD_REQUEST, "too_long", TOO_LONG))
    } else {
        None
    }
}

/// A JSON body whose refusal (not JSON, a field missing, no JSON
/// `Content-Type`) is in the API's error shape.
pub(crate) struct Body<T>(pub(crate) T);

impl<T, S> FromRequest<S> for Body<T>
where
    Json<T>: FromRequest<S, Rejection = JsonRejection>,
    S: Send + Sync,
{
    type Rejection = Response;

    async fn from_request(req: Request, state: &S) -> Result<Self, Response> {
        match Json::<T>::from_request(req, state).await {
            Ok(Json(body)) => Ok(Body(body)),
            Err(rejection) => Err(error(
                rejection.status(),
                "bad_request",
                "That request couldn't be read. Reload the page and try again.",
            )),
        }
    }
}

fn signed_in(cookie: HeaderValue) -> Response {
    let mut res = StatusCode::NO_CONTENT.into_response();
    res.headers_mut().insert(header::SET_COOKIE, cookie);
    res
}

pub(crate) fn failed() -> Response {
    error(
        StatusCode::INTERNAL_SERVER_ERROR,
        "internal",
        "Something went wrong. The Rollcall Connector's log says what.",
    )
}

/// A 429 that says when to try again.
pub(super) fn too_many(wait: Duration) -> Response {
    let mut res = error(
        StatusCode::TOO_MANY_REQUESTS,
        "too_many_requests",
        "Too many wrong tries. Try again in a few minutes.",
    );
    let secs = wait.as_secs().max(1);
    res.headers_mut().insert(
        header::RETRY_AFTER,
        HeaderValue::from_str(&secs.to_string()).expect("digits"),
    );
    res
}

/// The value of the cookie `name`, if the request has it.
fn cookie_value<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(n, _)| *n == name)
        .map(|(_, v)| v)
}

pub(super) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Lower- or upper-case hex as bytes; none for anything else.
fn unhex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(text.get(i..i + 2)?, 16).ok())
        .collect()
}

/// A lock that a panic elsewhere doesn't take away: what it guards is
/// valid after any single change.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The address `ip` is counted as: an IPv6 one by its /64.
pub(crate) fn bucket(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => IpAddr::V4(v4),
            None => {
                let s = v6.segments();
                IpAddr::V6(Ipv6Addr::new(s[0], s[1], s[2], s[3], 0, 0, 0, 0))
            }
        },
        v4 => v4,
    }
}

/// Below this many counts, nothing is cleaned up.
const PRUNE_AT: usize = 1_024;
/// The most counts kept. Past it, an address not seen yet waits.
const MAX_COUNTS: usize = 10_000;

/// At most `max` tries per address (or other key) in each `window`.
pub(super) struct Limiter<K = IpAddr> {
    max: u32,
    window: Duration,
    counts: Mutex<HashMap<K, (Instant, u32)>>,
}

impl<K: Eq + Hash> Limiter<K> {
    pub(super) fn new(max: u32, window: Duration) -> Limiter<K> {
        Limiter {
            max,
            window,
            counts: Mutex::default(),
        }
    }

    /// Counts a try before it runs, or says how long until the address
    /// may try again. Checked and counted under one lock, so tries sent
    /// all at once can't all slip in.
    pub(super) fn take(&self, ip: K, now: Instant) -> Result<(), Duration> {
        let mut counts = lock(&self.counts);
        if counts.len() >= PRUNE_AT {
            let window = self.window;
            counts.retain(|_, (started, _)| now.saturating_duration_since(*started) < window);
        }
        if counts.len() >= MAX_COUNTS && !counts.contains_key(&ip) {
            return Err(self.window);
        }
        let (started, n) = counts.entry(ip).or_insert((now, 0));
        let elapsed = now.saturating_duration_since(*started);
        if elapsed >= self.window {
            (*started, *n) = (now, 0);
        } else if *n >= self.max {
            return Err(self.window - elapsed);
        }
        *n += 1;
        Ok(())
    }

    /// Gives back a try that turned out right.
    fn refund(&self, ip: &K) {
        if let Some((_, n)) = lock(&self.counts).get_mut(ip) {
            *n = n.saturating_sub(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tries_are_limited_per_address_until_the_window_ends() {
        let limiter = Limiter::new(2, Duration::from_secs(60));
        let t = Instant::now();
        let a: IpAddr = "192.168.1.9".parse().unwrap();
        assert!(limiter.take(a, t).is_ok());
        assert!(limiter.take(a, t).is_ok());
        assert_eq!(limiter.take(a, t), Err(Duration::from_secs(60)));
        assert!(limiter.take("192.168.1.10".parse().unwrap(), t).is_ok());
        limiter.refund(&a);
        assert!(limiter.take(a, t).is_ok());
        assert!(limiter.take(a, t + Duration::from_secs(60)).is_ok());
    }

    #[test]
    fn a_session_ends_12_hours_after_it_started() {
        let dir = crate::state::tests::Dir::new();
        let store = Arc::new(Store::open(&dir.0).unwrap());
        let auth = Auth::new(store).unwrap();
        let t = Instant::now();
        let cookie = auth.start_session_at(t);
        let mut headers = HeaderMap::new();
        let pair = cookie
            .to_str()
            .unwrap()
            .split(';')
            .next()
            .unwrap()
            .to_owned();
        headers.insert(header::COOKIE, HeaderValue::from_str(&pair).unwrap());
        let almost = t + SESSION_LENGTH - Duration::from_secs(1);
        assert!(auth.session_at(&headers, almost).is_some());
        assert!(auth.session_at(&headers, t + SESSION_LENGTH).is_none());
        // Gone for good, even with an earlier clock.
        assert!(auth.session_at(&headers, t).is_none());
    }

    #[test]
    fn ipv6_counts_per_64() {
        let ip = |s: &str| s.parse::<IpAddr>().unwrap();
        assert_eq!(bucket(ip("fd00:1:2:3:aaaa::1")), ip("fd00:1:2:3::"));
        assert_eq!(bucket(ip("::ffff:192.168.1.2")), ip("192.168.1.2"));
    }

    #[test]
    fn hex_both_ways() {
        assert_eq!(hex(&[0, 0xab, 0xff]), "00abff");
        assert_eq!(unhex("00abFF"), Some(vec![0, 0xab, 0xff]));
        assert_eq!(unhex("0"), None);
        assert_eq!(unhex("zz"), None);
        assert_eq!(unhex("é0"), None);
    }
}
