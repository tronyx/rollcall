//! Telling local network addresses from public ones, for the outbound
//! requests a user can point somewhere: the product-page parser, and
//! notification channels and printer connections. Only admins may point
//! those at the machine Rollcall runs on; other accounts get the local
//! network while an admin leaves that on, and the internet always
//! (see [`Reach`]). On a hosted Rollcall (see [`hosted`]) every account,
//! admins included, gets the internet only.

use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::OnceLock;
use url::{Host, Url};

/// Whether this Rollcall is hosted (`ROLLCALL_HOSTED`), for the whole
/// process.
static HOSTED: OnceLock<bool> = OnceLock::new();

/// Says whether this Rollcall is hosted; call once when the server starts,
/// before anything connects. The first call wins, so nothing later (the
/// API, the database, a restore) can change it.
pub fn set_hosted(on: bool) {
    let _ = HOSTED.set(on);
}

/// Whether a hosting provider runs this Rollcall for other people. It then
/// connects only to public addresses, for every account, admins included:
/// a private address there is the provider's network, not the user's.
///
/// False until [`set_hosted`] says otherwise, so a process that never calls
/// it isn't locked. The server calls it first thing (main.rs), and
/// `routes::router` refuses to build an app whose configuration disagrees
/// with it; anything else that starts Rollcall with a `Config` (another
/// command, another binary) must call `set_hosted` before it connects
/// anywhere.
pub fn hosted() -> bool {
    HOSTED.get().copied().unwrap_or(false)
}

/// Why an address is refused on a hosted Rollcall, whoever asks.
pub const HOSTED_ONLY: &str = "This Rollcall is hosted, so it connects only to internet addresses, not to local network ones.";

/// Why local network addresses can't be turned on on a hosted Rollcall.
pub const HOSTED_LOCAL_OFF: &str =
    "This Rollcall is hosted, so local network addresses are always off.";

/// Why a hosted Rollcall saves and follows no printer connection of its
/// own, only one that goes through a helper: it isn't on the printer's
/// network.
pub const HOSTED_PRINTERS: &str = "On a hosted Rollcall, printers connect through a Rollcall \
                                   helper on your own network. Choose the helper in the \
                                   printer's connection.";

/// Why a hosted Rollcall doesn't look for printers: the network it would
/// look on is the hosting's.
pub const HOSTED_NO_DISCOVERY: &str = "Looking for printers isn't available on a hosted Rollcall.";

/// Whether `e`, or anything it was caused by, is a hosted Rollcall refusing
/// an address ([`HOSTED_ONLY`]). What is then shown is that text alone:
/// nothing was connected to, so there is nothing else to say.
pub fn is_hosted_refusal(e: &(dyn std::error::Error + 'static)) -> bool {
    let mut next = Some(e);
    while let Some(e) = next {
        if e.to_string().contains(HOSTED_ONLY) {
            return true;
        }
        next = e.source();
    }
    false
}

/// Whether a name that doesn't resolve is refused like one with a local
/// address: on a hosted Rollcall. Told apart, the two answers would say
/// which names the hosting's own DNS knows (`redis.default`, another
/// customer's service), though nothing connects to them. So there a name
/// that can't be looked up, or has no address, gets the refusal's exact
/// words. Elsewhere "there's no such name" is said as it is: it is the
/// person's own network, and the likeliest cause is a typing mistake.
pub fn unknown_is_refused() -> bool {
    hosted()
}

/// Addresses on this machine or the local network, and ranges that aren't
/// routed on the internet.
pub fn is_private_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_private_v4(v4),
        IpAddr::V6(v6) => is_private_v6(v6),
    }
}

fn is_private_v4(ip: Ipv4Addr) -> bool {
    let [a, b, ..] = ip.octets();
    ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_unspecified()
        || ip.is_broadcast()
        || ip.is_documentation()
        || ip.is_multicast()
        || (a == 100 && (64..128).contains(&b)) // CGNAT 100.64.0.0/10
        || (a == 198 && (b & 0xfe) == 18) // benchmarking 198.18.0.0/15
        || (a == 192 && b == 0 && ip.octets()[2] == 0) // IETF protocol assignments 192.0.0.0/24
        || a >= 240 // reserved 240.0.0.0/4
        || a == 0
}

fn is_private_v6(ip: Ipv6Addr) -> bool {
    let seg = ip.segments();
    // IPv4-mapped (::ffff:a.b.c.d) and the old IPv4-compatible (::a.b.c.d).
    if let Some(v4) = ip.to_ipv4() {
        return is_private_v4(v4);
    }
    // IPv4-translated (::ffff:0:a.b.c.d), which a translator on the way
    // connects to as the IPv4 address.
    if seg[..6] == [0, 0, 0, 0, 0xffff, 0] {
        return is_private_v4(embedded_v4(seg[6], seg[7]));
    }
    // NAT64 (64:ff9b::/96) and 6to4 (2002::/16) carry an IPv4 address that
    // the gateway connects to.
    if seg[..6] == [0x64, 0xff9b, 0, 0, 0, 0] {
        return is_private_v4(embedded_v4(seg[6], seg[7]));
    }
    if seg[0] == 0x2002 {
        return is_private_v4(embedded_v4(seg[1], seg[2]));
    }
    ip.is_loopback()
        || ip.is_unspecified()
        || ip.is_multicast()
        || (seg[0] & 0xfe00) == 0xfc00 // unique local fc00::/7
        || (seg[0] & 0xffc0) == 0xfe80 // link local fe80::/10
        || (seg[0] & 0xffc0) == 0xfec0 // old site local fec0::/10
        || (seg[0] == 0x64 && seg[1] == 0xff9b && seg[2] == 1) // local NAT64 64:ff9b:1::/48
        || (seg[0] == 0x2001 && seg[1] == 0) // Teredo 2001::/32
        || (seg[0] == 0x2001 && seg[1] == 0xdb8) // documentation 2001:db8::/32
}

fn embedded_v4(hi: u16, lo: u16) -> Ipv4Addr {
    let [a, b] = hi.to_be_bytes();
    let [c, d] = lo.to_be_bytes();
    Ipv4Addr::new(a, b, c, d)
}

/// Addresses that stay on the machine Rollcall runs on, or on its own
/// link: loopback, "this host" (`0.0.0.0`, which connects to it), and
/// link-local, where cloud metadata services live (`169.254.169.254`,
/// `fe80::/10`). Also in the forms that carry an IPv4 address inside IPv6.
pub fn is_this_machine_ip(ip: IpAddr) -> bool {
    let v4 = |ip: Ipv4Addr| ip.is_loopback() || ip.is_link_local() || ip.octets()[0] == 0;
    match ip {
        IpAddr::V4(ip) => v4(ip),
        IpAddr::V6(ip) => {
            let seg = ip.segments();
            if let Some(inner) = ip.to_ipv4() {
                // `::1` and `::` read as IPv4 are 0.0.0.1 and 0.0.0.0.
                return v4(inner);
            }
            if seg[..6] == [0, 0, 0, 0, 0xffff, 0] {
                return v4(embedded_v4(seg[6], seg[7]));
            }
            if seg[..6] == [0x64, 0xff9b, 0, 0, 0, 0] {
                return v4(embedded_v4(seg[6], seg[7]));
            }
            if seg[0] == 0x2002 {
                return v4(embedded_v4(seg[1], seg[2]));
            }
            ip.is_loopback() || ip.is_unspecified() || (seg[0] & 0xffc0) == 0xfe80
        }
    }
}

/// How far an account's notification channels and printer connections may
/// reach. On a hosted Rollcall every account's is [`Reach::Public`]
/// (`repo::accounts::reach`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    /// Admins, unless this Rollcall is hosted: anywhere, this machine
    /// included.
    Anywhere,
    /// Other accounts while an admin leaves local network addresses on for
    /// them: the local network and the internet, but never this machine or
    /// link-local addresses.
    Network,
    /// Other accounts otherwise, and every account on a hosted Rollcall:
    /// public addresses only.
    Public,
}

impl Reach {
    /// How far the destinations an admin sets for the whole server (email,
    /// the MQTT broker, backup storage, a local AI model) may reach:
    /// anywhere, or public addresses only when this Rollcall is hosted.
    pub fn for_settings() -> Self {
        Self::for_settings_when(hosted())
    }

    /// [`Reach::for_settings`], for a Rollcall that is `hosted` or isn't.
    pub fn for_settings_when(hosted: bool) -> Self {
        if hosted { Self::Public } else { Self::Anywhere }
    }

    /// The reach this one comes to on this Rollcall: itself, or
    /// [`Reach::Public`] when the Rollcall is hosted, whatever it is. Every
    /// check and every connection below goes by it, so a caller that names
    /// a wider reach on a hosted Rollcall (or forgets to ask which applies)
    /// still gets public addresses only.
    pub fn effective(self) -> Self {
        if hosted() { Self::Public } else { self }
    }

    /// Whether connecting to `ip` is refused.
    pub fn refuses(self, ip: IpAddr) -> bool {
        match self.effective() {
            Self::Anywhere => false,
            Self::Network => is_this_machine_ip(ip),
            Self::Public => is_private_ip(ip),
        }
    }

    /// Whether a name is refused without looking it up.
    fn refuses_name(self, host: &str) -> bool {
        let h = host.trim_end_matches('.').to_ascii_lowercase();
        match self.effective() {
            Self::Anywhere => false,
            Self::Network => h == "localhost" || h.ends_with(".localhost"),
            Self::Public => is_local_name(host),
        }
    }

    /// Whether a URL's host is refused, without looking it up.
    pub fn refuses_literal(self, url: &Url) -> bool {
        match url.host() {
            Some(Host::Ipv4(ip)) => self.refuses(IpAddr::V4(ip)),
            Some(Host::Ipv6(ip)) => self.refuses(IpAddr::V6(ip)),
            Some(Host::Domain(d)) => self.refuses_name(d),
            None => self.effective() != Self::Anywhere,
        }
    }

    /// Whether a printer address or channel URL (`192.168.1.20`, `fe80::1`,
    /// `printer.lan:7125`, `http://ntfy.local/topic`) is refused, looking
    /// the name up if it has to. A name that doesn't resolve isn't refused,
    /// since nothing can connect to it anyway; an address that can't be
    /// read at all is. On a hosted Rollcall a name that doesn't resolve is
    /// refused like one with a local address ([`unknown_is_refused`]).
    pub async fn refuses_target(self, target: &str) -> bool {
        if self.effective() == Self::Anywhere {
            return false;
        }
        let target = target.trim().trim_end_matches('/');
        // Bare addresses, which a URL can't hold as they are (`::1`, `fe80::1`).
        if let Ok(ip) = target.trim_matches(['[', ']']).parse::<IpAddr>() {
            return self.refuses(ip);
        }
        if let Ok(addr) = target.parse::<SocketAddr>() {
            return self.refuses(addr.ip());
        }
        let parsed = if target.contains("://") {
            Url::parse(target)
        } else {
            Url::parse(&format!("http://{target}"))
        };
        let Ok(url) = parsed else {
            return true;
        };
        if self.refuses_literal(&url) {
            return true;
        }
        let Some(Host::Domain(name)) = url.host() else {
            return false;
        };
        match tokio::net::lookup_host((name, 0)).await {
            Ok(addrs) => {
                let addrs: Vec<SocketAddr> = addrs.collect();
                addrs.iter().any(|a| self.refuses(a.ip()))
                    || (addrs.is_empty() && unknown_is_refused())
            }
            Err(_) => unknown_is_refused(),
        }
    }

    /// Connects to `host:port` within this reach, for connections that
    /// aren't HTTP. Short of an admin's, the name is looked up once, refused
    /// if any of its addresses is, and only the addresses checked are
    /// connected to, so a second DNS answer can't change where it goes.
    pub async fn tcp_connect(
        self,
        host: &str,
        port: u16,
    ) -> std::io::Result<tokio::net::TcpStream> {
        let host = host.trim_matches(['[', ']']);
        if self.effective() == Self::Anywhere {
            return tokio::net::TcpStream::connect((host, port)).await;
        }
        let addrs = self.resolve(host, port).await?;
        tokio::net::TcpStream::connect(&addrs[..]).await
    }

    /// The addresses of `host:port` that this reach may connect to: the
    /// name is looked up once, here, and refused if any of its addresses
    /// is. Whatever connects afterwards goes to these addresses, not to the
    /// name again, so a second DNS answer can't change where it goes. A
    /// name refused as it stands (`localhost`) isn't looked up at all. On a
    /// hosted Rollcall a name that can't be looked up is refused in the
    /// same words as one with a local address ([`unknown_is_refused`]).
    pub async fn resolve(self, host: &str, port: u16) -> std::io::Result<Vec<SocketAddr>> {
        let host = host.trim_matches(['[', ']']);
        if self.refuses_name(host) {
            return Err(self.refused(host));
        }
        let addrs = match tokio::net::lookup_host((host, port)).await {
            Ok(addrs) => addrs.collect(),
            Err(_) if unknown_is_refused() => Vec::new(),
            Err(e) => return Err(e),
        };
        self.checked(host, addrs)
    }

    /// `addrs`, the addresses `host` resolved to, if this reach may connect
    /// to every one of them. One refused address refuses the name, since
    /// which of them a connection would use isn't known.
    pub fn checked(self, host: &str, addrs: Vec<SocketAddr>) -> std::io::Result<Vec<SocketAddr>> {
        if self.refuses_name(host)
            || addrs.iter().any(|a| self.refuses(a.ip()))
            || (addrs.is_empty() && unknown_is_refused())
        {
            return Err(self.refused(host));
        }
        if addrs.is_empty() {
            return Err(std::io::Error::other(format!("{host} has no address")));
        }
        Ok(addrs)
    }

    fn refused(self, host: &str) -> std::io::Error {
        std::io::Error::other(format!("{host}: {}", self.why()))
    }

    /// Why a target was refused, for the person who set it.
    pub fn why(self) -> &'static str {
        if hosted() {
            return HOSTED_ONLY;
        }
        match self {
            Self::Public => LOCAL_OFF,
            _ => THIS_MACHINE_OFF,
        }
    }

    /// The addresses a name resolved to for an HTTP client, or why not, as
    /// [`Reach::resolve`] says it.
    async fn lookup(self, host: &str) -> std::io::Result<Vec<SocketAddr>> {
        self.resolve(host, 0).await
    }

    /// An HTTP client that keeps to this reach however a name resolves:
    /// the addresses are checked as it connects (so a second DNS answer
    /// can't point somewhere else), redirects to a refused address aren't
    /// followed, and no proxy from the environment sits in between, since
    /// a proxy would do the looking up itself.
    pub fn client(self, builder: reqwest::ClientBuilder) -> reqwest::ClientBuilder {
        let reach = self.effective();
        if reach == Self::Anywhere {
            return builder;
        }
        builder
            .no_proxy()
            .dns_resolver(std::sync::Arc::new(Within(reach)))
            .redirect(reqwest::redirect::Policy::custom(move |attempt| {
                if attempt.previous().len() >= 10 {
                    attempt.error("too many redirects")
                } else if self.refuses_literal(attempt.url()) {
                    attempt.error(format!("redirect refused: {}", self.why()))
                } else {
                    attempt.follow()
                }
            }))
    }
}

/// Why a non-admin can't connect to the machine Rollcall runs on.
pub const THIS_MACHINE_OFF: &str = "only an admin can use addresses on the machine Rollcall runs on (like localhost) \
     or link-local addresses";

/// A DNS resolver for reqwest that refuses names with an address outside a
/// [`Reach`]. reqwest only asks it about names, so IP literals are checked
/// with [`Reach::refuses_literal`], including on redirects.
#[derive(Debug, Clone, Copy)]
pub struct Within(pub Reach);

impl Resolve for Within {
    fn resolve(&self, name: Name) -> Resolving {
        let reach = self.0;
        Box::pin(async move {
            let addrs = reach.lookup(name.as_str()).await?;
            Ok(Box::new(addrs.into_iter()) as Addrs)
        })
    }
}

/// Names that only mean something on the local network. On a hosted
/// Rollcall that includes every name of one label (`db`, `redis`,
/// `ollama`): see [`is_local_name_when`].
pub fn is_local_name(host: &str) -> bool {
    is_local_name_when(hosted(), host)
}

/// [`is_local_name`], for a Rollcall that is `hosted` or isn't. A name
/// with no dot in it is one the hosting's own network gives out (a
/// container, a service), never one on the internet, so a hosted Rollcall
/// refuses it as it stands: looking it up would say whether it is there.
pub fn is_local_name_when(hosted: bool, host: &str) -> bool {
    let h = host.trim_end_matches('.').to_ascii_lowercase();
    h == "localhost"
        || [".localhost", ".local", ".internal", ".lan", ".home.arpa"]
            .iter()
            .any(|s| h.ends_with(s))
        || (hosted && !h.contains('.') && h.trim_matches(['[', ']']).parse::<IpAddr>().is_err())
}

/// Whether a URL's host is a local address, without looking it up.
pub fn is_private_literal(url: &Url) -> bool {
    match url.host() {
        Some(Host::Ipv4(ip)) => is_private_ip(IpAddr::V4(ip)),
        Some(Host::Ipv6(ip)) => is_private_ip(IpAddr::V6(ip)),
        Some(Host::Domain(d)) => is_local_name(d),
        None => true,
    }
}

/// Whether a printer address or channel URL is on the local network (see
/// [`Reach::refuses_target`]).
pub async fn reaches_local_network(target: &str) -> bool {
    Reach::Public.refuses_target(target).await
}

/// Why a non-admin can't connect to a local network address.
pub const LOCAL_OFF: &str = "local network addresses are off for non-admins; an admin can turn them on in Settings › Accounts";

/// A client for `public_only` connections: the `PublicOnly` resolver, no
/// redirects, since a redirect could name a local address, and no proxy
/// from the environment, which would look names up itself.
pub fn public_only_client(builder: reqwest::ClientBuilder) -> reqwest::ClientBuilder {
    builder
        .no_proxy()
        .dns_resolver(std::sync::Arc::new(PublicOnly))
        .redirect(reqwest::redirect::Policy::none())
}

/// A DNS resolver for reqwest that refuses names with a local address, so
/// a redirect, or a name that answers differently the second time it's
/// looked up (DNS rebinding), can't reach the local network. reqwest only
/// asks it about names, so callers still check IP literals with
/// `is_private_literal`, including on redirects.
#[derive(Debug, Default, Clone, Copy)]
pub struct PublicOnly;

impl Resolve for PublicOnly {
    fn resolve(&self, name: Name) -> Resolving {
        Box::pin(async move {
            let host = name.as_str().to_string();
            if is_local_name(&host) {
                return Err(not_public(&host, "is on the local network").into());
            }
            let addrs: Vec<SocketAddr> = match tokio::net::lookup_host((host.as_str(), 0)).await {
                Ok(addrs) => addrs.collect(),
                Err(_) if unknown_is_refused() => Vec::new(),
                Err(e) => return Err(e.into()),
            };
            public_only_addrs(&host, addrs).map(|a| Box::new(a.into_iter()) as Addrs)
        })
    }
}

/// Why `host` was refused as not public: `what` it is, or that this
/// Rollcall is hosted.
fn not_public(host: &str, what: &str) -> String {
    if hosted() {
        format!("{host}: {HOSTED_ONLY}")
    } else {
        format!("{host} {what}")
    }
}

/// Every address, if none is local.
fn public_only_addrs(
    host: &str,
    addrs: Vec<SocketAddr>,
) -> Result<Vec<SocketAddr>, Box<dyn std::error::Error + Send + Sync>> {
    if addrs.iter().any(|a| is_private_ip(a.ip())) || (addrs.is_empty() && unknown_is_refused()) {
        return Err(not_public(host, "has a local network address").into());
    }
    if addrs.is_empty() {
        return Err(format!("{host} has no address").into());
    }
    Ok(addrs)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A plain connection keeps to the account's reach like an HTTP one.
    #[tokio::test]
    async fn plain_connections_keep_to_the_reach() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        assert!(Reach::Anywhere.tcp_connect("127.0.0.1", port).await.is_ok());
        for reach in [Reach::Network, Reach::Public] {
            for host in ["127.0.0.1", "localhost", "[::1]"] {
                let e = reach.tcp_connect(host, port).await.unwrap_err();
                assert!(e.to_string().contains(reach.why()), "{reach:?} {host}: {e}");
            }
        }
        let e = Reach::Public
            .tcp_connect("192.168.1.20", 7125)
            .await
            .unwrap_err();
        assert!(e.to_string().contains(LOCAL_OFF), "{e}");
    }

    /// A name is refused for what it resolves to, however public it looks,
    /// and one local address among public ones is enough.
    #[test]
    fn a_name_is_refused_for_its_addresses() {
        let a = |s: &str| -> SocketAddr { s.parse().unwrap() };
        let public = vec![a("93.184.216.34:25")];
        assert_eq!(
            Reach::Public
                .checked("mail.example.com", public.clone())
                .unwrap(),
            public
        );
        for private in [
            "127.0.0.1:25",
            "10.0.0.5:25",
            "[::1]:25",
            "169.254.169.254:25",
        ] {
            for addrs in [vec![a(private)], vec![a("93.184.216.34:25"), a(private)]] {
                let e = Reach::Public
                    .checked("mail.example.com", addrs)
                    .unwrap_err();
                assert!(e.to_string().contains(LOCAL_OFF), "{private}: {e}");
            }
        }
        // The local network is fine one level up, this machine isn't.
        assert!(
            Reach::Network
                .checked("nas.example.com", vec![a("10.0.0.5:25")])
                .is_ok()
        );
        assert!(
            Reach::Network
                .checked("nas.example.com", vec![a("127.0.0.1:25")])
                .is_err()
        );
        // A local name is refused whatever it is said to resolve to.
        assert!(Reach::Public.checked("localhost", public.clone()).is_err());
        assert!(Reach::Public.checked("mail.example.com", vec![]).is_err());
    }

    #[tokio::test]
    async fn resolving_keeps_to_the_reach() {
        for host in ["127.0.0.1", "localhost", "[::1]", "192.168.1.20"] {
            let e = Reach::Public.resolve(host, 25).await.unwrap_err();
            assert!(e.to_string().contains(LOCAL_OFF), "{host}: {e}");
        }
        let addrs = Reach::Public.resolve("93.184.216.34", 25).await.unwrap();
        assert_eq!(addrs, ["93.184.216.34:25".parse::<SocketAddr>().unwrap()]);
    }

    #[test]
    fn for_settings_is_anywhere_unless_hosted() {
        assert_eq!(Reach::for_settings_when(false), Reach::Anywhere);
        assert_eq!(Reach::for_settings_when(true), Reach::Public);
    }

    #[test]
    fn private_ranges() {
        for ip in [
            "127.0.0.1",
            "10.1.2.3",
            "192.168.1.10",
            "172.16.0.1",
            "169.254.169.254",
            "100.64.0.1",
            "198.18.0.1",
            "240.0.0.1",
            "::1",
            "fd00::1",
            "fe80::1",
            "::ffff:10.0.0.1",
            "64:ff9b::a9fe:a9fe", // NAT64 of 169.254.169.254
            "64:ff9b::c0a8:0101", // NAT64 of 192.168.1.1
            "2002:c0a8:0101::1",  // 6to4 of 192.168.1.1
            "2002:7f00:0001::1",  // 6to4 of 127.0.0.1
            "64:ff9b:1::1",
            "2001:0:4136:e378::1", // Teredo
            "192.0.0.1",           // IETF protocol assignments 192.0.0.0/24
            "192.0.0.170",
            "::ffff:0:127.0.0.1", // IPv4-translated
            "::ffff:0:10.0.0.5",
            "::ffff:0:169.254.169.254",
        ] {
            assert!(is_private_ip(ip.parse().unwrap()), "{ip} should be private");
        }
        for ip in [
            "8.8.8.8",
            "151.101.1.1",
            "2606:4700::1111",
            "64:ff9b::0808:0808", // NAT64 of 8.8.8.8
            "2002:0808:0808::1",  // 6to4 of 8.8.8.8
            "192.0.1.1",
            "::ffff:0:8.8.8.8", // IPv4-translated 8.8.8.8
        ] {
            assert!(!is_private_ip(ip.parse().unwrap()), "{ip} should be public");
        }
    }

    #[test]
    fn local_names() {
        for h in [
            "localhost",
            "LOCALHOST.",
            "nas.local",
            "x.internal",
            "printer.lan",
            "a.home.arpa",
        ] {
            assert!(is_local_name(h), "{h}");
        }
        assert!(!is_local_name("example.com"));
        assert!(!is_local_name("local.example.com"));
        // A name of one label is the hosting's own, on a hosted Rollcall
        // only; an address with no dot in it is not a name.
        for h in ["db", "redis", "Ollama", "postgres.", "2130706433", ""] {
            assert!(is_local_name_when(true, h), "{h}");
            assert!(!is_local_name_when(false, h), "{h}");
        }
        for h in ["::1", "[::1]", "2606:4700::1111", "example.com", "8.8.8.8"] {
            assert!(!is_local_name_when(true, h), "{h}");
        }
    }

    #[test]
    fn any_local_address_refuses_the_name() {
        let a = |s: &str| -> SocketAddr { s.parse().unwrap() };
        assert!(public_only_addrs("x", vec![a("8.8.8.8:0")]).is_ok());
        assert!(public_only_addrs("x", vec![a("8.8.8.8:0"), a("10.0.0.1:0")]).is_err());
        assert!(public_only_addrs("x", vec![]).is_err());
    }

    #[tokio::test]
    async fn resolver_refuses_local_names() {
        let name: Name = "localhost".parse().unwrap();
        assert!(PublicOnly.resolve(name).await.is_err());
    }

    #[test]
    fn this_machine_and_link_local() {
        for ip in [
            "127.0.0.1",
            "127.8.9.10",
            "0.0.0.0",
            "169.254.169.254",
            "169.254.0.1",
            "::1",
            "::",
            "fe80::1",
            "febf::1",
            "::ffff:127.0.0.1",
            "::ffff:169.254.169.254",
            "::127.0.0.1",
            "64:ff9b::a9fe:a9fe", // NAT64 of 169.254.169.254
            "2002:7f00:0001::1",  // 6to4 of 127.0.0.1
            "::ffff:0:127.0.0.1", // IPv4-translated
            "::ffff:0:169.254.169.254",
        ] {
            let ip: IpAddr = ip.parse().unwrap();
            assert!(is_this_machine_ip(ip), "{ip}");
            assert!(Reach::Network.refuses(ip), "{ip}");
            assert!(Reach::Public.refuses(ip), "{ip}");
            assert!(!Reach::Anywhere.refuses(ip), "{ip}");
        }
        // The local network itself is fine at that level.
        for ip in [
            "192.168.1.20",
            "10.0.0.5",
            "172.18.0.2",
            "100.64.0.1",
            "fd00::1",
            "fec0::1",
            "8.8.8.8",
            "2606:4700::1111",
            "::ffff:192.168.1.20",
        ] {
            let ip: IpAddr = ip.parse().unwrap();
            assert!(!is_this_machine_ip(ip), "{ip}");
            assert!(!Reach::Network.refuses(ip), "{ip}");
        }
        assert!(Reach::Public.refuses("192.168.1.20".parse().unwrap()));
    }

    #[tokio::test]
    async fn targets_by_reach() {
        for target in [
            "127.0.0.1",
            "127.0.0.1:7125",
            "::1",
            "[::1]:8080",
            "fe80::1",
            "169.254.169.254",
            "http://169.254.169.254/latest/meta-data/",
            "http://[::1]:8123/api",
            "http://[::ffff:127.0.0.1]/x",
            "localhost",
            "localhost:7125",
            "http://LOCALHOST./topic",
            "http://app.localhost/x",
            "http://0.0.0.0:8080/",
            "http://2130706433/", // 127.0.0.1 as one number
            "http://0x7f.1/",
            "http://bad host/",
        ] {
            assert!(Reach::Network.refuses_target(target).await, "{target}");
            assert!(Reach::Public.refuses_target(target).await, "{target}");
            assert!(!Reach::Anywhere.refuses_target(target).await, "{target}");
        }
        for target in [
            "192.168.1.20",
            "10.0.0.5:80",
            "http://192.168.1.5/rollcall",
            "[fd00::1]:7125",
            "8.8.8.8",
            "https://203.0.113.1.nip.invalid/",
        ] {
            assert!(!Reach::Network.refuses_target(target).await, "{target}");
        }
        assert!(Reach::Public.refuses_target("192.168.1.20").await);
        assert!(!Reach::Network.refuses_target("printer.lan:7125").await);
    }

    #[tokio::test]
    async fn resolver_keeps_to_its_reach() {
        let localhost = || -> Name { "localhost".parse().unwrap() };
        assert!(Within(Reach::Network).resolve(localhost()).await.is_err());
        assert!(Within(Reach::Public).resolve(localhost()).await.is_err());
        let url = |s: &str| Url::parse(s).unwrap();
        assert!(Reach::Network.refuses_literal(&url("http://127.0.0.1:9/")));
        assert!(Reach::Network.refuses_literal(&url("http://[fe80::1]/")));
        assert!(!Reach::Network.refuses_literal(&url("http://192.168.1.5/")));
        assert!(Reach::Public.refuses_literal(&url("http://192.168.1.5/")));
        assert!(!Reach::Anywhere.refuses_literal(&url("http://127.0.0.1/")));
    }

    /// A client for a non-admin never gets to this machine: not by address,
    /// not by name, and not by being sent there with a redirect.
    #[tokio::test]
    async fn clients_keep_to_their_reach() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    return;
                };
                let mut buf = [0u8; 1024];
                let n = socket.read(&mut buf).await.unwrap_or(0);
                let request = String::from_utf8_lossy(&buf[..n]).to_string();
                let answer = if request.starts_with("GET /redirect") {
                    "HTTP/1.1 302 Found\r\nLocation: /secret\r\nContent-Length: 0\r\n\r\n"
                } else {
                    "HTTP/1.1 200 OK\r\nContent-Length: 6\r\n\r\nsecret"
                };
                let _ = socket.write_all(answer.as_bytes()).await;
            }
        });
        let build = |reach: Reach| reach.client(reqwest::Client::builder()).build().unwrap();
        let by_name = format!("http://localhost:{port}/secret");
        let by_address = format!("http://127.0.0.1:{port}/redirect");
        // An admin's client gets through, redirect and all.
        let admin = build(Reach::Anywhere);
        assert_eq!(
            admin
                .get(&by_name)
                .send()
                .await
                .unwrap()
                .text()
                .await
                .unwrap(),
            "secret"
        );
        assert_eq!(
            admin
                .get(&by_address)
                .send()
                .await
                .unwrap()
                .text()
                .await
                .unwrap(),
            "secret"
        );
        for reach in [Reach::Network, Reach::Public] {
            let client = build(reach);
            assert!(
                client.get(&by_name).send().await.is_err(),
                "{reach:?} by name"
            );
            // By address the caller checks first (`refuses_target`); a
            // redirect to one is stopped by the client itself.
            let e = client.get(&by_address).send().await.unwrap_err();
            assert!(e.is_redirect(), "{reach:?}: {e:?}");
        }
    }

    #[tokio::test]
    async fn targets() {
        assert!(reaches_local_network("192.168.1.20").await);
        assert!(reaches_local_network("::1").await);
        assert!(reaches_local_network("fe80::1").await);
        assert!(reaches_local_network("[fd00::1]:7125").await);
        assert!(reaches_local_network("10.0.0.5:80").await);
        assert!(!reaches_local_network("8.8.8.8").await);
        assert!(!reaches_local_network("2606:4700::1111").await);
        assert!(
            reaches_local_network("http://bad host/").await,
            "unreadable counts as local"
        );
        assert!(reaches_local_network("printer.lan:7125").await);
        assert!(reaches_local_network("http://[::1]:8123").await);
        assert!(reaches_local_network("http://localhost/topic").await);
        assert!(!reaches_local_network("https://203.0.113.1.nip.invalid/").await);
    }
}
