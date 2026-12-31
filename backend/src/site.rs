//! Where Rollcall is served, and what it believes about a request: the
//! client's address, whether the page is on HTTPS, and whether a write came
//! from Rollcall's own pages.
//!
//! A request reaches Rollcall straight from a browser or through a reverse
//! proxy. Only a proxy listed in `TRUSTED_PROXIES` is believed when it says
//! who the client is (`X-Forwarded-For`, `X-Real-IP`), what the page's
//! scheme is (`X-Forwarded-Proto`) or which host was asked for
//! (`X-Forwarded-Host`). From anyone else those headers are ignored, since
//! any client can send them.

use crate::config::Config;
use axum::{
    extract::{ConnectInfo, FromRequestParts, Request},
    http::{Extensions, HeaderMap, Method, StatusCode, header, request::Parts},
    middleware::Next,
    response::Response,
};
use std::{
    net::{IpAddr, Ipv4Addr, SocketAddr},
    sync::Arc,
};
use url::{Origin, Url};

/// An address range like `172.18.0.0/16`, or one address.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Net {
    addr: IpAddr,
    prefix: u8,
}

impl Net {
    fn parse(raw: &str) -> Option<Self> {
        let (addr, prefix) = match raw.split_once('/') {
            Some((a, p)) => (a.trim(), Some(p.trim())),
            None => (raw, None),
        };
        let addr = plain(addr.trim_matches(['[', ']']).parse().ok()?);
        let max = if addr.is_ipv4() { 32 } else { 128 };
        let prefix = match prefix {
            // Digits only: `parse` alone would take "+8".
            Some(p) if !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()) => p.parse().ok()?,
            Some(_) => return None,
            None => max,
        };
        (prefix <= max).then_some(Self { addr, prefix })
    }

    fn contains(&self, ip: IpAddr) -> bool {
        match (self.addr, ip) {
            (IpAddr::V4(net), IpAddr::V4(ip)) => {
                let mask = u32::MAX
                    .checked_shl(32 - u32::from(self.prefix))
                    .unwrap_or(0);
                u32::from(net) & mask == u32::from(ip) & mask
            }
            (IpAddr::V6(net), IpAddr::V6(ip)) => {
                let mask = u128::MAX
                    .checked_shl(128 - u32::from(self.prefix))
                    .unwrap_or(0);
                u128::from(net) & mask == u128::from(ip) & mask
            }
            _ => false,
        }
    }
}

/// An IPv4 address written as IPv6 (`::ffff:10.0.0.1`) as plain IPv4, so it
/// matches IPv4 ranges whichever way the connection arrived.
fn plain(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or(ip, IpAddr::V4),
        v4 => v4,
    }
}

/// The reverse proxies whose forwarded headers Rollcall believes
/// (`TRUSTED_PROXIES`). Empty unless set: nobody is believed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TrustedProxies(Vec<Net>);

impl TrustedProxies {
    /// Addresses and CIDR ranges separated by commas or spaces, like
    /// `127.0.0.1, 172.18.0.0/16`.
    pub fn parse(raw: Option<&str>) -> anyhow::Result<Self> {
        let mut nets = Vec::new();
        for part in raw
            .unwrap_or("")
            .split([',', ' ', '\n', '\t'])
            .map(str::trim)
            .filter(|p| !p.is_empty())
        {
            nets.push(Net::parse(part).ok_or_else(|| {
                anyhow::anyhow!(
                    "TRUSTED_PROXIES should list addresses or ranges separated by commas, \
                     like 127.0.0.1,172.18.0.0/16; {part:?} isn't one"
                )
            })?);
        }
        Ok(Self(nets))
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn contains(&self, ip: IpAddr) -> bool {
        let ip = plain(ip);
        self.0.iter().any(|n| n.contains(ip))
    }
}

/// What Rollcall knows about where it is served.
#[derive(Debug, Clone, Default)]
pub struct Site {
    trusted: TrustedProxies,
    /// `PUBLIC_URL`'s origin.
    public: Option<Origin>,
    /// `CORS_ORIGIN`: another origin allowed to call the API.
    cors: Option<Origin>,
    /// `BASE_PATH`, like `/rollcall`, or empty.
    base_path: String,
}

/// The origin of an `http://` or `https://` address, or of an `Origin` header.
fn origin_of(raw: &str) -> Option<Origin> {
    let url = Url::parse(raw.trim()).ok()?;
    matches!(url.scheme(), "http" | "https")
        .then(|| url.origin())
        .filter(Origin::is_tuple)
}

fn scheme(origin: &Origin) -> &str {
    match origin {
        Origin::Tuple(scheme, _, _) => scheme,
        Origin::Opaque(_) => "",
    }
}

fn text<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name).and_then(|v| v.to_str().ok())
}

/// One entry of `X-Forwarded-For`: an address, with or without a port.
fn hop(raw: &str) -> Option<IpAddr> {
    let raw = raw.trim();
    raw.trim_matches(['[', ']'])
        .parse::<IpAddr>()
        .or_else(|_| raw.parse::<SocketAddr>().map(|a| a.ip()))
        .ok()
        .map(plain)
}

impl Site {
    pub fn new(
        trusted: TrustedProxies,
        public_url: Option<&str>,
        cors_origin: Option<&str>,
        base_path: &str,
    ) -> Self {
        Self {
            trusted,
            public: public_url.and_then(origin_of),
            cors: cors_origin.and_then(origin_of),
            base_path: base_path.to_string(),
        }
    }

    pub fn from_config(config: &Config) -> Self {
        Self::new(
            config.trusted_proxies.clone(),
            config.public_url.as_deref(),
            config.cors_origin.as_deref(),
            &config.base_path,
        )
    }

    /// `PUBLIC_URL`'s origin, like `https://rollcall.example.com`.
    pub fn public_origin(&self) -> Option<String> {
        self.public.as_ref().map(Origin::ascii_serialization)
    }

    /// The `Path` of the session cookie: the base path, so the cookie isn't
    /// sent to whatever else the host serves.
    pub fn cookie_path(&self) -> &str {
        if self.base_path.is_empty() {
            "/"
        } else {
            &self.base_path
        }
    }

    fn trusts(&self, peer: Option<IpAddr>) -> bool {
        peer.is_some_and(|p| self.trusted.contains(p))
    }

    /// The client's address: the connection's, unless that is a trusted
    /// proxy. Then it is the nearest address in `X-Forwarded-For` that isn't
    /// a trusted proxy itself (each proxy adds the address it heard from at
    /// the end, so anything further left is only what the client claimed),
    /// or `X-Real-IP` when there is no `X-Forwarded-For`.
    pub fn client_ip(&self, peer: Option<IpAddr>, headers: &HeaderMap) -> IpAddr {
        let direct = peer.map_or(IpAddr::V4(Ipv4Addr::UNSPECIFIED), plain);
        if !self.trusts(peer) {
            if headers.contains_key("x-forwarded-for") {
                warn_untrusted_proxy(direct);
            }
            return direct;
        }
        let hops: Vec<&str> = headers
            .get_all("x-forwarded-for")
            .iter()
            .filter_map(|v| v.to_str().ok())
            .flat_map(|v| v.split(','))
            .collect();
        if hops.is_empty() {
            return text(headers, "x-real-ip").and_then(hop).unwrap_or(direct);
        }
        let mut client = direct;
        for raw in hops.into_iter().rev() {
            // Something that isn't an address: stop at what is known.
            let Some(ip) = hop(raw) else { break };
            client = ip;
            if !self.trusted.contains(ip) {
                break;
            }
        }
        client
    }

    /// Whether the person's page is on HTTPS, which decides if the session
    /// cookie is marked `Secure`. In order: what a trusted proxy says in
    /// `X-Forwarded-Proto`; the scheme of the browser's own `Origin` header,
    /// which a page can't set and which is sent with every sign-in; and
    /// otherwise whether `PUBLIC_URL` is an `https://` address.
    ///
    /// `Origin` only ever decides the flag on the sender's own cookie. It
    /// keeps a plain `http://` address on the local network working next to
    /// an `https://` public address, where a `Secure` cookie would be thrown
    /// away by the browser.
    pub fn is_https(&self, peer: Option<IpAddr>, headers: &HeaderMap) -> bool {
        if self.trusts(peer)
            && let Some(proto) = text(headers, "x-forwarded-proto")
        {
            let first = proto.split(',').next().unwrap_or("").trim();
            return first.eq_ignore_ascii_case("https");
        }
        if let Some(origin) = text(headers, "origin").and_then(origin_of) {
            return scheme(&origin) == "https";
        }
        self.public.as_ref().is_some_and(|o| scheme(o) == "https")
    }

    /// Whether a request that changes something came from Rollcall's own
    /// pages, going by the headers browsers add and pages can't change.
    /// A request with neither header isn't from a browser page (a script,
    /// `curl`, an old browser) and passes: there is no page behind it that
    /// another site could have made send it.
    ///
    /// `Sec-Fetch-Site` is the browser's own verdict where it sends one
    /// (HTTPS and localhost pages). Without it, `Origin` must name the host
    /// this request was sent to: its `Host`, or `X-Forwarded-Host` from a
    /// trusted proxy. `PUBLIC_URL` and `CORS_ORIGIN` are always allowed.
    pub fn is_own_page(&self, peer: Option<IpAddr>, headers: &HeaderMap, authority: &str) -> bool {
        let origin = headers
            .get(header::ORIGIN)
            .map(|v| v.to_str().unwrap_or(""));
        let parsed = origin.and_then(origin_of);
        if let Some(o) = &parsed
            && (self.public.as_ref() == Some(o) || self.cors.as_ref() == Some(o))
        {
            return true;
        }
        match text(headers, "sec-fetch-site") {
            Some(site) => {
                site.eq_ignore_ascii_case("same-origin") || site.eq_ignore_ascii_case("none")
            }
            None => match (origin, parsed) {
                (None, _) => true,
                // `null`, or something that isn't a web origin.
                (Some(_), None) => false,
                (Some(_), Some(o)) => {
                    let forwarded = if self.trusts(peer) {
                        text(headers, "x-forwarded-host")
                    } else {
                        None
                    };
                    std::iter::once(authority)
                        .chain(forwarded.into_iter().flat_map(|v| v.split(',')))
                        .any(|host| names(&o, host))
                }
            },
        }
    }
}

/// Whether `origin` is the host (and port) a request was sent to. The
/// scheme is the origin's own: Rollcall behind a proxy can't see it.
fn names(origin: &Origin, host: &str) -> bool {
    let host = host.trim();
    if host.is_empty() || host.contains(['/', '@', '?', '#', '\\']) {
        return false;
    }
    Url::parse(&format!("{}://{host}", scheme(origin)))
        .is_ok_and(|u| u.path() == "/" && u.origin() == *origin)
}

/// The address a connection came from, where there is one (not in tests
/// that call the router directly).
fn peer(extensions: &Extensions) -> Option<IpAddr> {
    extensions
        .get::<ConnectInfo<SocketAddr>>()
        .map(|c| c.0.ip())
}

fn site(extensions: &Extensions) -> Arc<Site> {
    extensions.get::<Arc<Site>>().cloned().unwrap_or_default()
}

/// What a handler needs to know about who sent a request.
#[derive(Debug, Clone)]
pub struct Caller {
    /// The client's address (see [`Site::client_ip`]).
    pub ip: IpAddr,
    /// Whether their page is on HTTPS (see [`Site::is_https`]).
    pub https: bool,
    /// The session cookie's `Path`.
    pub cookie_path: String,
}

impl Caller {
    pub fn of(extensions: &Extensions, headers: &HeaderMap) -> Self {
        let site = site(extensions);
        let peer = peer(extensions);
        Self {
            ip: site.client_ip(peer, headers),
            https: site.is_https(peer, headers),
            cookie_path: site.cookie_path().to_string(),
        }
    }
}

impl<S: Send + Sync> FromRequestParts<S> for Caller {
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Self::Rejection> {
        Ok(Self::of(&parts.extensions, &parts.headers))
    }
}

/// Middleware for the API: refuses a request that changes something when a
/// browser says another site's page sent it, unless it carries an API token.
///
/// The session cookie is `SameSite=Lax`, which keeps other sites out but
/// not another app on the same host at a different port, or on a sibling
/// subdomain. A page there could otherwise post a backup to restore or a
/// file to import as whoever is signed in. API tokens aren't something a
/// browser sends by itself, so requests with one are left alone.
pub async fn own_pages_only(req: Request, next: Next) -> Response {
    let safe = matches!(*req.method(), Method::GET | Method::HEAD | Method::OPTIONS);
    if !safe && crate::auth::bearer_token(req.headers()).is_none() {
        let authority = text(req.headers(), "host")
            .or_else(|| req.uri().authority().map(|a| a.as_str()))
            .unwrap_or("");
        let site = site(req.extensions());
        if !site.is_own_page(peer(req.extensions()), req.headers(), authority) {
            tracing::warn!(
                origin = text(req.headers(), "origin").unwrap_or("-"),
                host = authority,
                // Without what signs someone in, should it be in the address.
                path = %crate::routes::logged_uri(req.uri()),
                "refused a request from another site's page"
            );
            return crate::error::error_response(
                StatusCode::FORBIDDEN,
                "forbidden",
                "This request came from another site's page, so Rollcall refused it. If this \
                 is Rollcall's own page behind a reverse proxy, set PUBLIC_URL to the address \
                 you open Rollcall at.",
            );
        }
    }
    next.run(req).await
}

/// Says once, in the log, that a proxy seems to be in front of Rollcall
/// without being in `TRUSTED_PROXIES`. Then every visitor shares the
/// proxy's address, and ten failed sign-ins by anyone lock everyone out.
fn warn_untrusted_proxy(peer: IpAddr) {
    static WARNED: std::sync::Once = std::sync::Once::new();
    WARNED.call_once(|| {
        tracing::warn!(
            %peer,
            "X-Forwarded-For came from an address not in TRUSTED_PROXIES, so it is ignored. \
             If {peer} is your reverse proxy, add it to TRUSTED_PROXIES: otherwise everyone \
             shares its address, and failed sign-ins by one person make everyone wait."
        );
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    fn headers(pairs: &[(&'static str, &str)]) -> HeaderMap {
        let mut h = HeaderMap::new();
        for (k, v) in pairs {
            h.append(*k, v.parse().unwrap());
        }
        h
    }

    fn trusting(raw: &str) -> Site {
        Site::new(TrustedProxies::parse(Some(raw)).unwrap(), None, None, "")
    }

    #[test]
    fn trusted_proxies_are_read() {
        assert!(TrustedProxies::parse(None).unwrap().is_empty());
        assert!(TrustedProxies::parse(Some(" , ")).unwrap().is_empty());
        let t = TrustedProxies::parse(Some("127.0.0.1, 172.18.0.0/16 fd00::/8,::1")).unwrap();
        for inside in [
            "127.0.0.1",
            "172.18.0.2",
            "172.18.255.255",
            "fd12::1",
            "::1",
            "::ffff:172.18.0.9",
        ] {
            assert!(t.contains(ip(inside)), "{inside}");
        }
        for outside in ["127.0.0.2", "172.19.0.1", "10.0.0.1", "fe80::1", "8.8.8.8"] {
            assert!(!t.contains(ip(outside)), "{outside}");
        }
        assert!(
            TrustedProxies::parse(Some("0.0.0.0/0"))
                .unwrap()
                .contains(ip("8.8.8.8"))
        );
        for bad in [
            "proxy",
            "10.0.0.0/33",
            "::/129",
            "10.0.0.0/",
            "10.0.0.0/+8",
            "1.2.3",
        ] {
            assert!(TrustedProxies::parse(Some(bad)).is_err(), "{bad}");
        }
    }

    #[test]
    fn forwarded_addresses_only_from_a_trusted_proxy() {
        let h = headers(&[("x-forwarded-for", "1.1.1.1, 8.8.8.8")]);
        // Nothing trusted (the default): the connection's address, always.
        let nobody = Site::default();
        for peer in ["172.18.0.2", "127.0.0.1", "192.168.1.9", "9.9.9.9"] {
            assert_eq!(nobody.client_ip(Some(ip(peer)), &h), ip(peer));
        }
        assert_eq!(nobody.client_ip(None, &h), ip("0.0.0.0"));

        let site = trusting("172.18.0.0/16");
        // From the proxy: the address the proxy added, not what came before.
        assert_eq!(site.client_ip(Some(ip("172.18.0.2")), &h), ip("8.8.8.8"));
        // From anyone else, the header could say anything.
        assert_eq!(site.client_ip(Some(ip("9.9.9.9")), &h), ip("9.9.9.9"));
        assert_eq!(
            site.client_ip(Some(ip("192.168.1.9")), &h),
            ip("192.168.1.9")
        );
        assert_eq!(site.client_ip(None, &h), ip("0.0.0.0"));
        // A chain of trusted proxies is walked back to the first outsider.
        let chain = headers(&[("x-forwarded-for", "6.6.6.6, 203.0.113.7, 172.18.0.5")]);
        assert_eq!(
            site.client_ip(Some(ip("172.18.0.2")), &chain),
            ip("203.0.113.7")
        );
        // Several headers count as one list; ports and brackets are fine.
        let split = headers(&[
            ("x-forwarded-for", "6.6.6.6"),
            ("x-forwarded-for", "[2001:db8::7]:4711, 172.18.0.5"),
        ]);
        assert_eq!(
            site.client_ip(Some(ip("172.18.0.2")), &split),
            ip("2001:db8::7")
        );
        // Everything trusted: the furthest one. Junk: what was known before it.
        let inside = headers(&[("x-forwarded-for", "172.18.0.9, 172.18.0.5")]);
        assert_eq!(
            site.client_ip(Some(ip("172.18.0.2")), &inside),
            ip("172.18.0.9")
        );
        let junk = headers(&[("x-forwarded-for", "8.8.8.8, unknown, 172.18.0.5")]);
        assert_eq!(
            site.client_ip(Some(ip("172.18.0.2")), &junk),
            ip("172.18.0.5")
        );
        let junk = headers(&[("x-forwarded-for", "unknown")]);
        assert_eq!(
            site.client_ip(Some(ip("172.18.0.2")), &junk),
            ip("172.18.0.2")
        );
        // X-Real-IP stands in when there is no X-Forwarded-For.
        let real = headers(&[("x-real-ip", "8.8.4.4")]);
        assert_eq!(site.client_ip(Some(ip("172.18.0.2")), &real), ip("8.8.4.4"));
        assert_eq!(site.client_ip(Some(ip("9.9.9.9")), &real), ip("9.9.9.9"));
        assert_eq!(
            site.client_ip(Some(ip("172.18.0.2")), &HeaderMap::new()),
            ip("172.18.0.2")
        );
    }

    #[test]
    fn https_is_decided_by_who_can_know() {
        let proxy = Some(ip("172.18.0.2"));
        let stranger = Some(ip("192.168.1.9"));
        let site = trusting("172.18.0.0/16");
        let https = headers(&[("x-forwarded-proto", "https")]);
        assert!(site.is_https(proxy, &https));
        assert!(!site.is_https(stranger, &https), "anyone can send that");
        assert!(!Site::default().is_https(proxy, &https));
        assert!(!site.is_https(proxy, &headers(&[("x-forwarded-proto", "http")])));
        assert!(site.is_https(proxy, &headers(&[("x-forwarded-proto", "HTTPS, http")])));
        // The trusted proxy outranks the page's own word.
        let both = headers(&[
            ("x-forwarded-proto", "http"),
            ("origin", "https://rollcall.example.com"),
        ]);
        assert!(!site.is_https(proxy, &both));

        // No trusted proxy: the browser's Origin says what the page is on.
        let page = headers(&[("origin", "https://rollcall.example.com")]);
        assert!(Site::default().is_https(stranger, &page));
        let lan = headers(&[("origin", "http://192.168.1.5:5757")]);
        assert!(!Site::default().is_https(stranger, &lan));

        // PUBLIC_URL decides for anything that says nothing.
        let public = Site::new(
            TrustedProxies::default(),
            Some("https://rollcall.example.com/"),
            None,
            "",
        );
        assert!(public.is_https(stranger, &HeaderMap::new()));
        assert!(public.is_https(None, &https));
        assert!(
            !public.is_https(stranger, &lan),
            "the LAN address still works"
        );
        let plain = Site::new(TrustedProxies::default(), Some("http://nas:5757"), None, "");
        assert!(!plain.is_https(stranger, &HeaderMap::new()));
        assert!(!Site::default().is_https(stranger, &HeaderMap::new()));
    }

    #[test]
    fn writes_must_come_from_rollcalls_own_pages() {
        let site = Site::default();
        let none = HeaderMap::new();
        // Scripts, curl, the slicer: no browser headers at all.
        assert!(site.is_own_page(None, &none, "192.168.1.5:5757"));

        // A browser on a plain-HTTP install sends Origin and no Sec-Fetch-Site.
        for (origin, host) in [
            ("http://192.168.1.5:5757", "192.168.1.5:5757"),
            ("http://nas.local:5757", "nas.local:5757"),
            ("http://NAS.local:5757", "nas.LOCAL:5757"),
            ("http://nas.local", "nas.local"),
            ("http://nas.local", "nas.local:80"),
            ("https://rollcall.example.com", "rollcall.example.com"),
            ("https://rollcall.example.com", "rollcall.example.com:443"),
            ("http://[fd00::5]:5757", "[fd00::5]:5757"),
            ("http://localhost:8080", "localhost:8080"),
        ] {
            let h = headers(&[("origin", origin)]);
            assert!(site.is_own_page(None, &h, host), "{origin} to {host}");
        }
        // Another port, host or subdomain is another page.
        for (origin, host) in [
            ("http://192.168.1.5:8096", "192.168.1.5:5757"),
            ("http://192.168.1.6:5757", "192.168.1.5:5757"),
            ("https://other.example.com", "rollcall.example.com"),
            ("https://example.com", "rollcall.example.com"),
            (
                "https://rollcall.example.com.evil.test",
                "rollcall.example.com",
            ),
            ("http://evil.test", "192.168.1.5:5757"),
            ("http://nas.local:5757", "nas.local"),
            ("null", "192.168.1.5:5757"),
            ("", "192.168.1.5:5757"),
            ("file://", "192.168.1.5:5757"),
            ("http://evil.test", ""),
            ("http://evil.test", "evil.test@192.168.1.5"),
            ("http://evil.test", "evil.test/x"),
        ] {
            let h = headers(&[("origin", origin)]);
            assert!(!site.is_own_page(None, &h, host), "{origin} to {host}");
        }

        // Where the browser gives its verdict, that decides.
        for verdict in ["cross-site", "same-site", "something-new"] {
            let h = headers(&[
                ("origin", "http://192.168.1.5:5757"),
                ("sec-fetch-site", verdict),
            ]);
            assert!(!site.is_own_page(None, &h, "192.168.1.5:5757"), "{verdict}");
            let h = headers(&[("sec-fetch-site", verdict)]);
            assert!(!site.is_own_page(None, &h, "192.168.1.5:5757"), "{verdict}");
        }
        // Same-origin holds even when a proxy rewrote Host.
        let h = headers(&[
            ("origin", "https://rollcall.example.com"),
            ("sec-fetch-site", "same-origin"),
        ]);
        assert!(site.is_own_page(None, &h, "rollcall:8080"));
        let h = headers(&[("sec-fetch-site", "none")]);
        assert!(site.is_own_page(None, &h, "rollcall:8080"));
    }

    #[test]
    fn known_origins_and_forwarded_hosts() {
        let proxy = Some(ip("172.18.0.2"));
        let page = headers(&[("origin", "https://rollcall.example.com")]);
        // A proxy that rewrites Host, on an old browser: refused until
        // Rollcall is told its address...
        assert!(!Site::default().is_own_page(proxy, &page, "rollcall:8080"));
        let public = Site::new(
            TrustedProxies::default(),
            Some("https://rollcall.example.com/rollcall"),
            Some("http://localhost:5173"),
            "/rollcall",
        );
        assert!(public.is_own_page(proxy, &page, "rollcall:8080"));
        // ... also for the dev server, which the browser calls same-site.
        let dev = headers(&[
            ("origin", "http://localhost:5173"),
            ("sec-fetch-site", "same-site"),
        ]);
        assert!(public.is_own_page(None, &dev, "localhost:8080"));
        assert!(!Site::default().is_own_page(None, &dev, "localhost:8080"));
        let other = headers(&[
            ("origin", "http://rollcall.example.com"),
            ("sec-fetch-site", "cross-site"),
        ]);
        assert!(
            !public.is_own_page(None, &other, "rollcall:8080"),
            "http isn't https"
        );

        // ... or the proxy is trusted to say which host was asked for.
        let forwarded = headers(&[
            ("origin", "https://rollcall.example.com"),
            ("x-forwarded-host", "rollcall.example.com"),
        ]);
        let site = trusting("172.18.0.0/16");
        assert!(site.is_own_page(proxy, &forwarded, "rollcall:8080"));
        assert!(!site.is_own_page(Some(ip("192.168.1.9")), &forwarded, "rollcall:8080"));
        assert!(!Site::default().is_own_page(proxy, &forwarded, "rollcall:8080"));
    }

    #[test]
    fn the_cookie_path_is_the_base_path() {
        assert_eq!(Site::default().cookie_path(), "/");
        let site = Site::new(TrustedProxies::default(), None, None, "/rollcall");
        assert_eq!(site.cookie_path(), "/rollcall");
    }
}
