//! Finding printers on the local network, for the API: one search at a
//! time, nothing at all on a hosted Rollcall, and a fixed answer for tests.
//!
//! What is listened for and asked, and what is believed of it, is in the
//! `rollcall-link` crate, which the connector program shares; everything of its
//! `discover` module is here under the same names.

pub use rollcall_link::discover::*;

use std::net::Ipv4Addr;

/// Where printers are looked for: the network, or for tests a fixed answer.
///
/// One search runs at a time, a listen or a scan ([`Discovery::turn`]):
/// listening holds UDP ports and an mDNS daemon, a scan opens up to 64
/// connections at once, and a second search beside either would only add
/// to that for the same answer.
pub struct Discovery {
    source: Source,
    looking: tokio::sync::Mutex<()>,
}

enum Source {
    Network,
    Fixed(Report),
    /// The report, once the signal is given.
    Waiting(Report, std::sync::Arc<tokio::sync::Notify>),
}

/// The one search that may run. Dropping it lets the next one start.
pub struct Turn<'a>(#[allow(dead_code)] tokio::sync::MutexGuard<'a, ()>);

impl Discovery {
    /// Looks on the network this machine is on.
    pub fn network() -> Self {
        Self::from(Source::Network)
    }

    /// Finds `report` whatever is asked, for tests: nothing is sent or
    /// listened for.
    pub fn fixed(report: Report) -> Self {
        Self::from(Source::Fixed(report))
    }

    /// Like [`Discovery::fixed`], but each search waits for `signal`
    /// before it answers, for tests of a search that is still running.
    pub fn fixed_after(report: Report, signal: std::sync::Arc<tokio::sync::Notify>) -> Self {
        Self::from(Source::Waiting(report, signal))
    }

    fn from(source: Source) -> Self {
        Self {
            source,
            looking: tokio::sync::Mutex::new(()),
        }
    }

    /// What announces itself within [`LISTEN`]: Bambu Lab printers
    /// ([`ssdp`]) and Klipper, OctoPrint and PrusaLink over mDNS ([`mdns`]),
    /// both at once. A source that couldn't be used is a note, and the
    /// other's printers are still returned. `None`, and nothing listened
    /// for, while another search is running.
    ///
    /// On a hosted Rollcall ([`crate::net::hosted`]) nothing is listened
    /// for and nothing is found: the network is the hosting's.
    pub async fn listen(&self) -> Option<Report> {
        let _turn = self.turn()?;
        if crate::net::hosted() {
            return Some(Report::default());
        }
        Some(match &self.source {
            Source::Fixed(report) => report.clone(),
            Source::Waiting(report, signal) => {
                signal.notified().await;
                report.clone()
            }
            Source::Network => {
                let (heard, answered) = tokio::join!(ssdp::listen(LISTEN), mdns::browse(LISTEN));
                let Report {
                    mut found,
                    mut notes,
                } = heard;
                match answered {
                    Ok(more) => found.extend(more),
                    Err(why) => notes.push(why),
                }
                let mut found = merge(found);
                found.truncate(MAX_FOUND);
                Report { found, notes }
            }
        })
    }

    /// The turn to search, or `None` while a listen or a scan is running.
    pub fn turn(&self) -> Option<Turn<'_>> {
        self.looking.try_lock().ok().map(Turn)
    }

    /// What answers at `hosts` on a printer's ports ([`scan::PORTS`]),
    /// within [`SCAN_LIMIT`]. `None`, and nothing asked, while another
    /// search is running. Give it what [`scan::parse_range`] returned: the
    /// addresses aren't checked here.
    ///
    /// On a hosted Rollcall nothing is asked and nothing is found.
    pub async fn scan(&self, hosts: Vec<Ipv4Addr>) -> Option<Report> {
        let _turn = self.turn()?;
        if crate::net::hosted() {
            return Some(Report::default());
        }
        Some(match &self.source {
            Source::Fixed(report) => report.clone(),
            Source::Waiting(report, signal) => {
                signal.notified().await;
                report.clone()
            }
            Source::Network => scan::scan(hosts, &scan::PORTS, SCAN_LIMIT).await,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::ConnectionKind;

    #[tokio::test]
    async fn one_search_at_a_time() {
        let report = Report {
            found: vec![bambu("192.168.1.50", None, None)],
            notes: vec!["a note".into()],
        };
        let discovery = Discovery::fixed(report.clone());
        let hosts = || vec![Ipv4Addr::new(192, 168, 1, 50)];
        assert_eq!(discovery.listen().await, Some(report.clone()));
        assert_eq!(discovery.scan(hosts()).await, Some(report.clone()));

        let turn = discovery.turn().unwrap();
        assert!(discovery.turn().is_none());
        assert_eq!(discovery.scan(hosts()).await, None);
        assert_eq!(discovery.listen().await, None);
        drop(turn);
        assert_eq!(discovery.scan(hosts()).await, Some(report.clone()));
        assert_eq!(discovery.listen().await, Some(report));
    }

    fn bambu(host: &str, serial: Option<&str>, name: Option<&str>) -> Found {
        Found {
            kind: ConnectionKind::Bambu,
            host: host.into(),
            name: name.map(Into::into),
            serial: serial.map(Into::into),
            model: None,
        }
    }
}
