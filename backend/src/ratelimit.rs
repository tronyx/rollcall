//! Limits on signing in and registering, per client address, so passwords
//! can't be guessed at speed and the slow password hashing can't be used
//! to tie up the server.
//!
//! The address is the connection's, or, when that is this machine or the
//! local network (a reverse proxy), the last address in `X-Forwarded-For`
//! or `X-Real-IP`, which the proxy sets. IPv6 clients count by their /64,
//! since one home or server gets a whole /64.

use axum::{
    Json,
    extract::{ConnectInfo, Request, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    middleware::Next,
    response::{IntoResponse, Response},
};
use serde_json::json;
use std::{
    collections::HashMap,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

/// Failed sign-ins an address gets in `LOGIN_WINDOW`.
pub const LOGIN_FAILURES: u32 = 10;
pub const LOGIN_WINDOW: Duration = Duration::from_secs(15 * 60);
/// Registrations an address gets in `REGISTER_WINDOW`.
pub const REGISTRATIONS: u32 = 10;
pub const REGISTER_WINDOW: Duration = Duration::from_secs(60 * 60);
/// Past this many addresses, expired counts are dropped.
const PRUNE_AT: usize = 10_000;

struct Count {
    started: Instant,
    n: u32,
}

/// At most `max` tries per address in each `window`.
pub struct Limiter {
    max: u32,
    window: Duration,
    counts: Mutex<HashMap<IpAddr, Count>>,
}

impl Limiter {
    pub fn new(max: u32, window: Duration) -> Self {
        Self {
            max,
            window,
            counts: Mutex::new(HashMap::new()),
        }
    }

    /// Counts a try by `ip` before it runs, or says how long until it may
    /// try again. Checking and counting under one lock means requests sent
    /// all at once can't all slip in before the first is counted.
    pub fn take(&self, ip: IpAddr, now: Instant) -> Result<(), Duration> {
        let mut counts = self.counts.lock().expect("rate limit lock");
        if counts.len() >= PRUNE_AT {
            let window = self.window;
            counts.retain(|_, c| now.saturating_duration_since(c.started) < window);
        }
        let c = counts.entry(ip).or_insert(Count { started: now, n: 0 });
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
    pub fn refund(&self, ip: IpAddr) {
        let mut counts = self.counts.lock().expect("rate limit lock");
        if let Some(c) = counts.get_mut(&ip) {
            c.n = c.n.saturating_sub(1);
        }
    }
}

/// The limits for one router.
#[derive(Clone)]
pub struct AuthLimits {
    login: Arc<Limiter>,
    register: Arc<Limiter>,
}

impl AuthLimits {
    pub fn new() -> Self {
        Self {
            login: Arc::new(Limiter::new(LOGIN_FAILURES, LOGIN_WINDOW)),
            register: Arc::new(Limiter::new(REGISTRATIONS, REGISTER_WINDOW)),
        }
    }
}

impl Default for AuthLimits {
    fn default() -> Self {
        Self::new()
    }
}

/// Middleware for `POST /auth/login`: counts failed sign-ins. Each try is
/// counted as it starts and given back if it signs in.
pub async fn limit_login(State(l): State<AuthLimits>, req: Request, next: Next) -> Response {
    let ip = client_ip(&req);
    if let Err(wait) = l.login.take(ip, Instant::now()) {
        tracing::warn!(%ip, "too many failed sign-ins");
        return too_many(wait, "Too many failed sign-ins. Try again later.");
    }
    let res = next.run(req).await;
    if res.status() != StatusCode::UNAUTHORIZED {
        l.login.refund(ip);
    }
    res
}

/// Middleware for `POST /auth/register`: counts every registration that got
/// as far as hashing its password.
pub async fn limit_register(State(l): State<AuthLimits>, req: Request, next: Next) -> Response {
    let ip = client_ip(&req);
    if let Err(wait) = l.register.take(ip, Instant::now()) {
        tracing::warn!(%ip, "too many registrations");
        return too_many(wait, "Too many new accounts from here. Try again later.");
    }
    let res = next.run(req).await;
    if !matches!(res.status(), StatusCode::CREATED | StatusCode::CONFLICT) {
        l.register.refund(ip);
    }
    res
}

fn too_many(wait: Duration, message: &str) -> Response {
    let secs = wait.as_secs().max(1);
    let mut res = (
        StatusCode::TOO_MANY_REQUESTS,
        Json(json!({ "error": { "code": "too_many_requests", "message": message } })),
    )
        .into_response();
    res.headers_mut().insert(
        header::RETRY_AFTER,
        HeaderValue::from_str(&secs.to_string()).expect("digits"),
    );
    res
}

/// The address to count a request against.
pub fn client_ip(req: &Request) -> IpAddr {
    let peer = req
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|c| c.0.ip());
    bucket(resolve_client(peer, req.headers()))
}

fn resolve_client(peer: Option<IpAddr>, headers: &HeaderMap) -> IpAddr {
    let peer = peer.unwrap_or(IpAddr::V4(Ipv4Addr::UNSPECIFIED));
    let proxied = peer.is_unspecified() || crate::net::is_private_ip(peer);
    if !proxied {
        return peer;
    }
    let forwarded = headers
        .get_all("x-forwarded-for")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .filter_map(|a| a.trim().parse::<IpAddr>().ok())
        .next_back();
    let real = || {
        headers
            .get("x-real-ip")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.trim().parse().ok())
    };
    forwarded.or_else(real).unwrap_or(peer)
}

fn bucket(ip: IpAddr) -> IpAddr {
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
        l.refund(a);
        assert!(l.take(a, t).is_ok());
    }

    #[test]
    fn forwarded_addresses_only_from_a_proxy() {
        let mut h = HeaderMap::new();
        h.insert("x-forwarded-for", "1.1.1.1, 8.8.8.8".parse().unwrap());
        // From a proxy on the local network: the address the proxy added.
        assert_eq!(resolve_client(Some(ip("172.18.0.2")), &h), ip("8.8.8.8"));
        // From the internet: the header could say anything.
        assert_eq!(resolve_client(Some(ip("9.9.9.9")), &h), ip("9.9.9.9"));
        let mut h = HeaderMap::new();
        h.insert("x-real-ip", "8.8.4.4".parse().unwrap());
        assert_eq!(resolve_client(Some(ip("127.0.0.1")), &h), ip("8.8.4.4"));
        assert_eq!(
            resolve_client(Some(ip("127.0.0.1")), &HeaderMap::new()),
            ip("127.0.0.1")
        );
    }

    #[test]
    fn ipv6_counts_per_64() {
        assert_eq!(bucket(ip("2001:db8:1:2:aaaa::1")), ip("2001:db8:1:2::"));
        assert_eq!(bucket(ip("::ffff:8.8.8.8")), ip("8.8.8.8"));
    }
}
