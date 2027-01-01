//! The addresses a phone at home opens Rollcall at, for **Settings › Use on
//! your phone** of an install on Windows: people there have no reason to
//! know their PC's address, and Rollcall can see it, which it can't from
//! inside a container.

use serde::Serialize;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::OnceLock;

/// Where this Rollcall listens, when it is an install on Windows.
static LISTENS: OnceLock<(SocketAddr, String)> = OnceLock::new();

/// Notes where Rollcall listens and its `BASE_PATH`; call once when it does.
pub fn listens(at: SocketAddr, base_path: &str) {
    if crate::about::install() == "windows" {
        let _ = LISTENS.set((at, base_path.to_string()));
    }
}

/// How a phone reaches Rollcall.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, utoipa::ToSchema)]
pub struct Phone {
    /// Whether other devices can open it. When not, it listens on its own
    /// PC only, and `addresses` is empty.
    pub network: bool,
    /// Its addresses on the local network, such as
    /// `http://192.168.1.20:8080/`, the likeliest one first.
    pub addresses: Vec<String>,
}

/// None when this isn't an install on Windows.
pub fn phone() -> Option<Phone> {
    let (at, base_path) = LISTENS.get()?;
    let ips = if_addrs::get_if_addrs().unwrap_or_default();
    let ips = ips.iter().map(if_addrs::Interface::ip);
    Some(reach(*at, base_path, ips, outward()))
}

/// This PC's address on the network that leads to the internet, which is the
/// one a phone at home is on too. Nothing is sent to find it.
fn outward() -> Option<IpAddr> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    // Any public address does: this one is for documentation only.
    socket.connect((Ipv4Addr::new(192, 0, 2, 1), 9)).ok()?;
    Some(socket.local_addr().ok()?.ip())
}

fn reach(
    at: SocketAddr,
    base_path: &str,
    ips: impl Iterator<Item = IpAddr>,
    outward: Option<IpAddr>,
) -> Phone {
    let network = !at.ip().is_loopback();
    let mut ips: Vec<Ipv4Addr> = ips
        .filter_map(|ip| match ip {
            // Home networks only: not this PC itself, not an address made up
            // without a network, and not a public one.
            IpAddr::V4(ip) if ip.is_private() => Some(ip),
            _ => None,
        })
        // Or the one address it listens on.
        .filter(|ip| at.ip().is_unspecified() || at.ip() == *ip)
        .collect();
    ips.sort_by_key(|&ip| (Some(IpAddr::V4(ip)) != outward, ip));
    ips.dedup();
    Phone {
        network,
        addresses: ips
            .iter()
            .map(|ip| format!("http://{ip}:{}{base_path}/", at.port()))
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ips() -> impl Iterator<Item = IpAddr> {
        [
            "127.0.0.1",
            "::1",
            "169.254.3.4",
            "fe80::1",
            "172.20.0.1",
            "8.8.8.8",
            "192.168.1.20",
            "192.168.1.20",
            "100.64.0.9",
        ]
        .iter()
        .map(|ip| ip.parse().unwrap())
    }

    #[test]
    fn only_addresses_of_a_home_network() {
        let all = "0.0.0.0:8080".parse().unwrap();
        let home = "192.168.1.20".parse().ok();
        // The one that leads to the internet first: the other can be a
        // network of virtual machines inside this PC.
        assert_eq!(
            reach(all, "", ips(), home),
            Phone {
                network: true,
                addresses: vec![
                    "http://192.168.1.20:8080/".into(),
                    "http://172.20.0.1:8080/".into()
                ],
            }
        );
        let one = reach("192.168.1.20:81".parse().unwrap(), "/rollcall", ips(), None);
        assert_eq!(one.addresses, ["http://192.168.1.20:81/rollcall/"]);
    }

    #[test]
    fn none_when_it_listens_on_its_own_pc_only() {
        let phone = reach("127.0.0.1:8080".parse().unwrap(), "", ips(), None);
        assert_eq!((phone.network, phone.addresses), (false, vec![]));
    }

    #[test]
    fn nothing_when_it_isnt_an_install_on_windows() {
        assert_eq!(super::phone(), None);
    }
}
