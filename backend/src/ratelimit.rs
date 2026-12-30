//! Limits on signing in and registering, so passwords can't be guessed at
//! speed and the slow password hashing can't be used to tie up the server.
//!
//! Tries are counted per client address, which is the connection's unless
//! it comes from a reverse proxy named in `TRUSTED_PROXIES` (see
//! [`crate::site`]). IPv6 clients count by their /64, since one home or
//! server gets a whole /64.
//!
//! Failed sign-ins are also counted per username, so someone guessing one
//! account's password from many addresses runs out of tries too. That limit
//! is higher than the per-address one, and it isn't applied to an address
//! the account has signed in from since Rollcall started, or to a browser
//! it has signed in on (a cookie the database remembers, so a restart
//! doesn't forget it): locking an account's owner out takes more than
//! knowing their username.

use crate::site::Caller;
use axum::{
    extract::{Request, State},
    http::{HeaderValue, StatusCode, header},
    middleware::Next,
    response::Response,
};
use std::{
    collections::{HashMap, VecDeque},
    hash::Hash,
    net::{IpAddr, Ipv6Addr},
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, Instant},
};

/// Failed sign-ins an address gets in `LOGIN_WINDOW`.
pub const LOGIN_FAILURES: u32 = 10;
/// Failed sign-ins one username gets in `LOGIN_WINDOW`, from all the
/// addresses it hasn't signed in from.
pub const USERNAME_FAILURES: u32 = 30;
pub const LOGIN_WINDOW: Duration = Duration::from_secs(15 * 60);
/// Registrations an address gets in `REGISTER_WINDOW`.
pub const REGISTRATIONS: u32 = 10;
pub const REGISTER_WINDOW: Duration = Duration::from_secs(60 * 60);
/// Times an address opens customers' links to quotes in `QUOTE_WINDOW`: a
/// link can't be guessed, so this only keeps anyone from tying up the server.
pub const QUOTE_LOOKS: u32 = 60;
pub const QUOTE_WINDOW: Duration = Duration::from_secs(5 * 60);
/// Below this many counts, nothing is cleaned up.
const PRUNE_AT: usize = 1_024;
/// Expired counts are dropped at most this often, so a sign-in doesn't
/// walk a large map every time.
const PRUNE_EVERY: Duration = Duration::from_secs(30);
/// The most counts a limiter keeps. Past it, keys it hasn't seen wait
/// until old counts expire, rather than the map growing without end.
const MAX_COUNTS: usize = 100_000;
/// The addresses remembered for one account's successful sign-ins.
const KNOWN_ADDRESSES: usize = 8;

/// A lock that is still usable after a thread panicked while holding it.
/// The maps here are valid after any single change, so nothing is lost,
/// and one panic doesn't end every later sign-in.
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

struct Count {
    started: Instant,
    n: u32,
}

struct Counts<K> {
    map: HashMap<K, Count>,
    pruned: Instant,
}

/// At most `max` tries per key (an address or a username) in each `window`.
pub struct Limiter<K> {
    max: u32,
    window: Duration,
    capacity: usize,
    counts: Mutex<Counts<K>>,
}

impl<K: Hash + Eq> Limiter<K> {
    pub fn new(max: u32, window: Duration) -> Self {
        Self::with_capacity(max, window, MAX_COUNTS)
    }

    fn with_capacity(max: u32, window: Duration, capacity: usize) -> Self {
        Self {
            max,
            window,
            capacity,
            counts: Mutex::new(Counts {
                map: HashMap::new(),
                pruned: Instant::now(),
            }),
        }
    }

    /// Counts a try by `key` before it runs, or says how long until it may
    /// try again. Checking and counting under one lock means requests sent
    /// all at once can't all slip in before the first is counted.
    pub fn take(&self, key: K, now: Instant) -> Result<(), Duration> {
        let mut counts = lock(&self.counts);
        let full = counts.map.len() >= self.capacity;
        if (full || counts.map.len() >= PRUNE_AT)
            && now.saturating_duration_since(counts.pruned) >= PRUNE_EVERY
        {
            let window = self.window;
            counts
                .map
                .retain(|_, c| now.saturating_duration_since(c.started) < window);
            counts.pruned = now;
        }
        if counts.map.len() >= self.capacity && !counts.map.contains_key(&key) {
            return Err(PRUNE_EVERY);
        }
        let c = counts
            .map
            .entry(key)
            .or_insert(Count { started: now, n: 0 });
        let elapsed = now.saturating_duration_since(c.started);
        if elapsed >= self.window {
            *c = Count { started: now, n: 0 };
        } else if c.n >= self.max {
            return Err(self.window - elapsed);
        }
        c.n += 1;
        Ok(())
    }

    /// Gives back a try that turned out not to count (a sign-in that worked).
    pub fn refund(&self, key: &K) {
        let mut counts = lock(&self.counts);
        if let Some(c) = counts.map.get_mut(key) {
            c.n = c.n.saturating_sub(1);
        }
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        lock(&self.counts).map.len()
    }
}

/// The limits for one router.
#[derive(Clone)]
pub struct AuthLimits {
    login: Arc<Limiter<IpAddr>>,
    usernames: Arc<Limiter<String>>,
    /// Where each account has signed in from, newest last.
    known: Arc<Mutex<HashMap<String, VecDeque<IpAddr>>>>,
    register: Arc<Limiter<IpAddr>>,
}

/// A try counted against a username, to give back if the sign-in works.
pub struct UsernameTry {
    limits: AuthLimits,
    name: Option<String>,
    ip: IpAddr,
    counted: bool,
}

impl AuthLimits {
    pub fn new() -> Self {
        Self {
            login: Arc::new(Limiter::new(LOGIN_FAILURES, LOGIN_WINDOW)),
            usernames: Arc::new(Limiter::new(USERNAME_FAILURES, LOGIN_WINDOW)),
            known: Arc::default(),
            register: Arc::new(Limiter::new(REGISTRATIONS, REGISTER_WINDOW)),
        }
    }

    /// Counts a sign-in try against an account's `username`, or says how
    /// long that username has to wait. Call [`UsernameTry::signed_in`] when
    /// the password was right. `None` is a name no account could have:
    /// there is nothing to guess, so nothing is counted.
    pub fn username_try(
        &self,
        username: Option<&str>,
        ip: IpAddr,
        now: Instant,
    ) -> Result<UsernameTry, Duration> {
        let ip = bucket(ip);
        let name = username.map(|u| u.trim().to_lowercase());
        let mut counted = false;
        if let Some(name) = &name {
            let known = lock(&self.known)
                .get(name)
                .is_some_and(|ips| ips.contains(&ip));
            if !known {
                self.usernames.take(name.clone(), now)?;
                counted = true;
            }
        }
        Ok(UsernameTry {
            limits: self.clone(),
            name,
            ip,
            counted,
        })
    }

    /// A sign-in try from a browser the account `username` has signed in
    /// on: not counted against the username, as from a known address.
    pub fn known_browser_try(&self, username: &str, ip: IpAddr) -> UsernameTry {
        UsernameTry {
            limits: self.clone(),
            name: Some(username.trim().to_lowercase()),
            ip: bucket(ip),
            counted: false,
        }
    }
}

impl UsernameTry {
    /// The password was right: the try doesn't count, and this address is
    /// remembered for the account.
    pub fn signed_in(self) {
        let Some(name) = self.name else { return };
        if self.counted {
            self.limits.usernames.refund(&name);
        }
        let mut known = lock(&self.limits.known);
        if known.len() >= MAX_COUNTS && !known.contains_key(&name) {
            return;
        }
        let ips = known.entry(name).or_default();
        ips.retain(|i| *i != self.ip);
        if ips.len() >= KNOWN_ADDRESSES {
            ips.pop_front();
        }
        ips.push_back(self.ip);
    }
}

impl Default for AuthLimits {
    fn default() -> Self {
        Self::new()
    }
}

/// Middleware for `POST /auth/login`: counts failed sign-ins. Each try is
/// counted as it starts and given back unless it failed (401) or was
/// turned away for its username's limit (429).
pub async fn limit_login(State(l): State<AuthLimits>, req: Request, next: Next) -> Response {
    let ip = client_ip(&req);
    if let Err(wait) = l.login.take(ip, Instant::now()) {
        tracing::warn!(%ip, "too many failed sign-ins");
        return too_many(wait, "Too many failed sign-ins. Try again later.");
    }
    let res = next.run(req).await;
    if !matches!(
        res.status(),
        StatusCode::UNAUTHORIZED | StatusCode::TOO_MANY_REQUESTS
    ) {
        l.login.refund(&ip);
    }
    res
}

/// Marks a refused registration that still counts against the address: a
/// wrong setup code, so the code can't be guessed without limit.
#[derive(Clone, Copy)]
pub struct CountedTry;

/// Middleware for `POST /auth/register`: counts every registration that got
/// as far as hashing its password, and every wrong setup code.
pub async fn limit_register(State(l): State<AuthLimits>, req: Request, next: Next) -> Response {
    let ip = client_ip(&req);
    if let Err(wait) = l.register.take(ip, Instant::now()) {
        tracing::warn!(%ip, "too many registrations");
        return too_many(wait, "Too many new accounts from here. Try again later.");
    }
    let res = next.run(req).await;
    if !matches!(res.status(), StatusCode::CREATED | StatusCode::CONFLICT)
        && res.extensions().get::<CountedTry>().is_none()
    {
        l.register.refund(&ip);
    }
    res
}

/// Middleware for the links customers open: counts every request, by address.
pub async fn limit_quote_links(
    State(l): State<Arc<Limiter<IpAddr>>>,
    req: Request,
    next: Next,
) -> Response {
    if let Err(wait) = l.take(client_ip(&req), Instant::now()) {
        return too_many(
            wait,
            "Too many tries from here. Try again in a few minutes.",
        );
    }
    next.run(req).await
}

/// A 429 that says when to try again.
pub fn too_many(wait: Duration, message: &str) -> Response {
    let secs = wait.as_secs().max(1);
    let mut res =
        crate::error::error_response(StatusCode::TOO_MANY_REQUESTS, "too_many_requests", message);
    res.headers_mut().insert(
        header::RETRY_AFTER,
        HeaderValue::from_str(&secs.to_string()).expect("digits"),
    );
    res
}

/// The address to count a request against.
pub fn client_ip(req: &Request) -> IpAddr {
    bucket(Caller::of(req.extensions(), req.headers()).ip)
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

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    #[test]
    fn blocks_after_max_until_the_window_ends() {
        let l = Limiter::new(2, Duration::from_secs(60));
        let t = Instant::now();
        let a = ip("203.0.113.9");
        assert!(l.take(a, t).is_ok());
        assert!(l.take(a, t).is_ok());
        assert_eq!(l.take(a, t), Err(Duration::from_secs(60)));
        assert!(
            l.take(ip("203.0.113.10"), t).is_ok(),
            "others aren't held up"
        );
        assert!(
            l.take(a, t + Duration::from_secs(60)).is_ok(),
            "a new window"
        );
    }

    #[test]
    fn refunds_free_a_try() {
        let l = Limiter::new(1, Duration::from_secs(60));
        let t = Instant::now();
        let a = ip("203.0.113.9");
        assert!(l.take(a, t).is_ok());
        assert!(l.take(a, t).is_err());
        l.refund(&a);
        assert!(l.take(a, t).is_ok());
    }

    #[test]
    fn the_map_is_capped_and_cleans_up_after_itself() {
        let window = Duration::from_secs(60);
        let l = Limiter::with_capacity(1, window, 3);
        let t = Instant::now();
        for n in 0..3u32 {
            assert!(l.take(n, t).is_ok());
        }
        // Full: a key it knows is still judged, a new one waits.
        assert_eq!(l.take(0, t), Err(window));
        assert_eq!(l.take(7, t), Err(PRUNE_EVERY));
        assert_eq!(l.len(), 3, "nothing was added");
        // Still inside the window, so cleaning up frees nothing.
        assert_eq!(l.take(7, t + PRUNE_EVERY), Err(PRUNE_EVERY));
        // Once the counts have expired there is room again.
        assert!(l.take(7, t + window).is_ok());
        assert_eq!(l.len(), 1);
    }

    #[test]
    fn cleaning_up_is_not_done_on_every_try() {
        let window = Duration::from_secs(60);
        let l = Limiter::new(1, window);
        let t = Instant::now();
        for n in 0..PRUNE_AT as u32 {
            assert!(l.take(n, t).is_ok());
        }
        // Everything has expired, but the last clean-up was a moment ago.
        let later = t + window;
        let n = PRUNE_AT as u32;
        assert!(l.take(n, later).is_ok());
        assert!(l.take(n + 1, later + Duration::from_secs(1)).is_ok());
        assert_eq!(l.len(), 2, "cleaned up once, not again a second later");
    }

    #[test]
    fn a_poisoned_lock_still_works() {
        let l = Arc::new(Limiter::new(2, Duration::from_secs(60)));
        let held = l.clone();
        std::thread::spawn(move || {
            let _guard = held.counts.lock().unwrap();
            panic!("poison the lock");
        })
        .join()
        .unwrap_err();
        assert!(l.counts.is_poisoned());
        let t = Instant::now();
        assert!(l.take(1u8, t).is_ok());
        l.refund(&1);
        assert!(l.take(1, t).is_ok());
    }

    #[test]
    fn usernames_are_limited_across_addresses() {
        let l = AuthLimits::new();
        let t = Instant::now();
        // The owner signs in from home before the guessing starts.
        let home = ip("198.51.100.20");
        l.username_try(Some("Chris"), home, t).unwrap().signed_in();
        // Each guess from a new address: no address limit would notice.
        for n in 0..USERNAME_FAILURES {
            let from = IpAddr::from([203, 0, (n >> 8) as u8, n as u8]);
            assert!(l.username_try(Some("chris"), from, t).is_ok(), "guess {n}");
        }
        let fresh = ip("192.0.2.77");
        assert_eq!(
            l.username_try(Some(" CHRIS "), fresh, t).err(),
            Some(LOGIN_WINDOW)
        );
        // Other accounts aren't held up, and the owner still gets in from home.
        assert!(l.username_try(Some("sam"), fresh, t).is_ok());
        assert!(l.username_try(Some("chris"), home, t).is_ok());
        // After the window anyone may try again.
        assert!(
            l.username_try(Some("chris"), fresh, t + LOGIN_WINDOW)
                .is_ok()
        );
    }

    #[test]
    fn a_sign_in_that_works_is_not_counted_against_the_username() {
        let l = AuthLimits::new();
        let t = Instant::now();
        for n in 0..USERNAME_FAILURES * 2 {
            let from = IpAddr::from([203, 0, (n >> 8) as u8, n as u8]);
            l.username_try(Some("chris"), from, t).unwrap().signed_in();
        }
        assert!(l.username_try(Some("chris"), ip("192.0.2.77"), t).is_ok());
        // Only the last few addresses are remembered.
        assert_eq!(lock(&l.known)["chris"].len(), KNOWN_ADDRESSES);
    }

    #[test]
    fn names_no_account_could_have_are_not_counted() {
        let l = AuthLimits::new();
        let t = Instant::now();
        for _ in 0..USERNAME_FAILURES * 2 {
            assert!(l.username_try(None, ip("192.0.2.1"), t).is_ok());
        }
        assert_eq!(l.usernames.len(), 0);
    }

    #[test]
    fn ipv6_counts_per_64() {
        assert_eq!(bucket(ip("2001:db8:1:2:aaaa::1")), ip("2001:db8:1:2::"));
        assert_eq!(bucket(ip("::ffff:8.8.8.8")), ip("8.8.8.8"));
    }
}
