//! Telling local network addresses from public ones, for the outbound
//! requests a user can point somewhere: the product-page parser, and
//! notification channels and printer connections. Only admins may point
//! those at the machine Rollcall runs on; other accounts get the local
//! network while an admin leaves that on, and the internet always
//! (see [`Reach`]).

use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use url::{Host, Url};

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
        || a >= 240 // reserved 240.0.0.0/4
        || a == 0
}

fn is_private_v6(ip: Ipv6Addr) -> bool {
    let seg = ip.segments();
    // IPv4-mapped (::ffff:a.b.c.d) and the old IPv4-compatible (::a.b.c.d).
    if let Some(v4) = ip.to_ipv4() {
        return is_private_v4(v4);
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
/// reach.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    /// Admins: anywhere, this machine included.
    Anywhere,
    /// Other accounts while an admin leaves local network addresses on for
    /// them: the local network and the internet, but never this machine or
    /// link-local addresses.
    Network,
    /// Other accounts otherwise: public addresses only.
    Public,
}

impl Reach {
    /// Whether connecting to `ip` is refused.
    pub fn refuses(self, ip: IpAddr) -> bool {
        match self {
            Self::Anywhere => false,
            Self::Network => is_this_machine_ip(ip),
            Self::Public => is_private_ip(ip),
        }
    }

    /// Whether a name is refused without looking it up.
    fn refuses_name(self, host: &str) -> bool {
        let h = host.trim_end_matches('.').to_ascii_lowercase();
        match self {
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
            None => self != Self::Anywhere,
        }
    }

    /// Whether a printer address or channel URL (`192.168.1.20`, `fe80::1`,
    /// `printer.lan:7125`, `http://ntfy.local/topic`) is refused, looking
    /// the name up if it has to. A name that doesn't resolve isn't refused,
    /// since nothing can connect to it anyway; an address that can't be
    /// read at all is.
    pub async fn refuses_target(self, target: &str) -> bool {
        if self == Self::Anywhere {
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
            Ok(mut addrs) => addrs.any(|a| self.refuses(a.ip())),
            Err(_) => false,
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
        if self == Self::Anywhere {
            return tokio::net::TcpStream::connect((host, port)).await;
        }
        let refused = || std::io::Error::other(format!("{host}: {}", self.why()));
        if self.refuses_name(host) {
            return Err(refused());
        }
        let addrs: Vec<SocketAddr> = tokio::net::lookup_host((host, port)).await?.collect();
        if addrs.iter().any(|a| self.refuses(a.ip())) {
            return Err(refused());
        }
        if addrs.is_empty() {
            return Err(std::io::Error::other(format!("{host} has no address")));
        }
        tokio::net::TcpStream::connect(&addrs[..]).await
    }

    /// Why a target was refused, for the person who set it.
    pub fn why(self) -> &'static str {
        match self {
            Self::Public => LOCAL_OFF,
            _ => THIS_MACHINE_OFF,
        }
    }

    /// An HTTP client that keeps to this reach however a name resolves:
    /// the addresses are checked as it connects (so a second DNS answer
    /// can't point somewhere else), redirects to a refused address aren't
    /// followed, and no proxy from the environment sits in between, since
    /// a proxy would do the looking up itself.
    pub fn client(self, builder: reqwest::ClientBuilder) -> reqwest::ClientBuilder {
        if self == Self::Anywhere {
            return builder;
        }
        builder
            .no_proxy()
            .dns_resolver(std::sync::Arc::new(Within(self)))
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
            let host = name.as_str().to_string();
            if reach.refuses_name(&host) {
                return Err(format!("{host}: {}", reach.why()).into());
            }
            let addrs: Vec<SocketAddr> =
                tokio::net::lookup_host((host.as_str(), 0)).await?.collect();
            if addrs.iter().any(|a| reach.refuses(a.ip())) {
                return Err(format!("{host}: {}", reach.why()).into());
            }
            if addrs.is_empty() {
                return Err(format!("{host} has no address").into());
            }
            Ok(Box::new(addrs.into_iter()) as Addrs)
        })
    }
}

/// Names that only mean something on the local network.
pub fn is_local_name(host: &str) -> bool {
    let h = host.trim_end_matches('.').to_ascii_lowercase();
    h == "localhost"
        || [".localhost", ".local", ".internal", ".lan", ".home.arpa"]
            .iter()
            .any(|s| h.ends_with(s))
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

/// Connects to `host:port`. With `public_only`, the name is looked up once,
/// refused if any address is local, and only the addresses checked are
/// connected to, so a second DNS answer can't change where it goes.
pub async fn tcp_connect(
    host: &str,
    port: u16,
    public_only: bool,
) -> std::io::Result<tokio::net::TcpStream> {
    let host = host.trim_matches(['[', ']']);
    if !public_only {
        return tokio::net::TcpStream::connect((host, port)).await;
    }
    let addrs: Vec<SocketAddr> = tokio::net::lookup_host((host, port)).await?.collect();
    let addrs = public_only_addrs(host, addrs)
        .map_err(|e| std::io::Error::other(format!("{e}: {LOCAL_OFF}")))?;
    tokio::net::TcpStream::connect(&addrs[..]).await
}

/// Why a non-admin can't connect to a local network address.
pub const LOCAL_OFF: &str = "an admin has turned off local network addresses for non-admins";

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
                return Err(format!("{host} is on the local network").into());
            }
            let addrs: Vec<SocketAddr> =
                tokio::net::lookup_host((host.as_str(), 0)).await?.collect();
            public_only_addrs(&host, addrs).map(|a| Box::new(a.into_iter()) as Addrs)
        })
    }
}

/// Every address, if none is local.
fn public_only_addrs(
    host: &str,
    addrs: Vec<SocketAddr>,
) -> Result<Vec<SocketAddr>, Box<dyn std::error::Error + Send + Sync>> {
    if addrs.iter().any(|a| is_private_ip(a.ip())) {
        return Err(format!("{host} has a local network address").into());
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
        ] {
            assert!(is_private_ip(ip.parse().unwrap()), "{ip} should be private");
        }
        for ip in [
            "8.8.8.8",
            "151.101.1.1",
            "2606:4700::1111",
            "64:ff9b::0808:0808", // NAT64 of 8.8.8.8
            "2002:0808:0808::1",  // 6to4 of 8.8.8.8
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
    }

    #[test]
    fn any_local_address_refuses_the_name() {
        let a = |s: &str| -> SocketAddr { s.parse().unwrap() };
        assert!(public_only_addrs("x", vec![a("8.8.8.8:0")]).is_ok());
        assert!(public_only_addrs("x", vec![a("8.8.8.8:0"), a("10.0.0.1:0")]).is_err());
        assert!(public_only_addrs("x", vec![]).is_err());
    }

    #[tokio::test]
    async fn checked_connections_refuse_local_addresses() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        assert!(tcp_connect("127.0.0.1", port, true).await.is_err());
        assert!(tcp_connect("localhost", port, true).await.is_err());
        assert!(tcp_connect("127.0.0.1", port, false).await.is_ok());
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
