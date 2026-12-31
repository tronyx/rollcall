//! Listening for printers all the time: Bambu Lab announcements (SSDP) and
//! mDNS, one after the other, round after round. What is heard and isn't
//! on the list becomes a suggestion in the connector's page; nothing is added
//! to the list without the customer.
//!
//! A printer already on the list that is heard at another address (the
//! same Bambu Lab serial number, or the same mDNS name) is offered as a
//! move. The entry stays where it was until the customer approves the
//! move: nothing heard on the network proves which device is the printer.
//!
//! mDNS asks the network as well as listening: it sends a query for each
//! kind of printer at the start of every round.

use crate::list::{Entry, Suggestion, Via};
use crate::state::{State, Store};
use chrono::{DateTime, TimeDelta, Utc};
use rollcall_link::ConnectionKind;
use rollcall_link::discover::{Found, LISTEN, MAX_FOUND, mdns, ssdp};
use std::future::Future;
use std::net::IpAddr;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

/// After a way of listening fails, how long until it is tried again.
pub const RETRY: Duration = Duration::from_secs(60);
/// The shortest round, whatever the listens take.
const ROUND: Duration = LISTEN;
/// A suggestion not heard of for this long is dropped.
pub const KEEP: TimeDelta = TimeDelta::hours(24);
/// How stale a suggestion's `seen` may get before it is written again:
/// hearing a printer every few seconds doesn't write the state each time,
/// and it is still well inside [`KEEP`].
const REFRESH: TimeDelta = TimeDelta::hours(12);
/// The most suggestions kept. When there are this many, what is heard for
/// the first time waits: those already there stay. Only what a scan found
/// takes the place of one that was overheard ([`make_room`]).
const MAX_SUGGESTIONS: usize = MAX_FOUND;

/// The most suggestions from one sender (an announcement's source address,
/// or the address found when the sender isn't known): a printer is one or
/// two kinds on one or two ports.
const MAX_PER_HOST: usize = 4;

/// One way of listening: what it heard (with notes on what couldn't be
/// listened to), or why it couldn't listen at all.
pub(crate) type Listen =
    Box<dyn Fn() -> Pin<Box<dyn Future<Output = Result<Round, String>> + Send>> + Send + Sync>;

/// What one way of listening heard in a round: each printer with who sent
/// it, when that is known, and notes on what couldn't be listened to.
#[derive(Debug, Default)]
pub(crate) struct Round {
    pub(crate) found: Vec<(Found, Option<IpAddr>)>,
    pub(crate) notes: Vec<String>,
}

/// Listens until `shutdown`, and keeps the suggestions in `store` up to
/// date.
pub async fn run(store: Arc<Store>, shutdown: CancellationToken) {
    let ssdp: Listen = Box::new(|| {
        Box::pin(async {
            ssdp::listen_or_fail(LISTEN).await.map(|heard| Round {
                found: heard
                    .found
                    .into_iter()
                    .map(|(found, from)| (found, Some(from)))
                    .collect(),
                notes: heard.notes,
            })
        })
    });
    let mdns: Listen = Box::new(|| {
        Box::pin(async {
            // The mDNS library doesn't say who answered.
            mdns::browse(LISTEN).await.map(|found| Round {
                found: found.into_iter().map(|found| (found, None)).collect(),
                notes: Vec::new(),
            })
        })
    });
    run_with(
        store,
        shutdown,
        vec![("SSDP", Via::Ssdp, ssdp), ("mDNS", Via::Mdns, mdns)],
    )
    .await;
}

/// [`run`] with the ways of listening given, each with its name and how
/// what it hears is found: tests give pretend ones.
pub(crate) async fn run_with(
    store: Arc<Store>,
    shutdown: CancellationToken,
    sources: Vec<(&'static str, Via, Listen)>,
) {
    let mut due = vec![Instant::now(); sources.len()];
    // Whether each one's failure was logged: once until it works again.
    let mut told = vec![false; sources.len()];
    // The notes each one last gave, as logged: said again only when they
    // change.
    let mut noted: Vec<Vec<String>> = vec![Vec::new(); sources.len()];
    let mut write_told = false;
    loop {
        let started = Instant::now();
        let mut heard = Vec::new();
        for (i, (what, via, listen)) in sources.iter().enumerate() {
            if Instant::now() < due[i] {
                continue;
            }
            let result = tokio::select! {
                () = shutdown.cancelled() => return,
                result = listen() => result,
            };
            match result {
                Ok(Round { found, notes }) => {
                    if told[i] {
                        tracing::info!(source = what, "listening for printers works again");
                        told[i] = false;
                    }
                    if notes != noted[i] {
                        for note in &notes {
                            tracing::info!(source = what, "{note}");
                        }
                        noted[i] = notes;
                    }
                    heard.extend(found.into_iter().map(|(found, from)| (found, from, *via)));
                }
                Err(why) => {
                    if !told[i] {
                        tracing::warn!(
                            source = what,
                            reason = %why,
                            "couldn't listen for printers; trying again every minute. In Docker, printers are heard only with host networking"
                        );
                        told[i] = true;
                    }
                    due[i] = Instant::now() + RETRY;
                }
            }
        }
        match store.update_if(|state| offer_from(state, &heard, Utc::now())) {
            Ok(_) => write_told = false,
            Err(error) if !write_told => {
                tracing::warn!(%error, "what discovery found couldn't be kept");
                write_told = true;
            }
            Err(_) => {}
        }
        // At least a round's length, and no sooner than one of them is
        // due again.
        let next = due
            .iter()
            .copied()
            .min()
            .unwrap_or(started)
            .max(started + ROUND);
        tokio::select! {
            () = shutdown.cancelled() => return,
            () = tokio::time::sleep_until(next) => {}
        }
    }
}

/// What makes two suggestions or entries the same printer: kind, address
/// and ports.
fn key(entry: &Entry) -> (ConnectionKind, IpAddr, Vec<u16>) {
    (entry.kind, entry.host, entry.ports.clone())
}

/// Whether `entry` on the list already lets Rollcall reach what `heard`
/// would.
fn covers(entry: &Entry, heard: &Entry) -> bool {
    entry.kind == heard.kind
        && entry.host == heard.host
        && heard.ports.iter().all(|port| entry.ports.contains(port))
}

/// Whether `heard`, at another address, is the printer `entry` is: the
/// same Bambu Lab serial number, or the same name for a printer found by
/// mDNS.
fn same_printer(entry: &Entry, heard: &Entry) -> bool {
    if entry.kind != heard.kind || entry.host == heard.host {
        return false;
    }
    let (a, b) = match entry.kind {
        ConnectionKind::Bambu => (&entry.serial, &heard.serial),
        _ => (&entry.name, &heard.name),
    };
    a.is_some() && a == b
}

/// Adds what was `found` to the state's suggestions, as of `now`, and drops
/// those that are stale or no longer needed. What was `found` came from a scan:
/// the connector connected to each address itself. Whether the suggestions
/// changed: one added or dropped, a move found or lost, or a `seen` that was
/// half a day old. What a printer already suggested says of itself next time
/// isn't followed, so a device that says something new each time doesn't have
/// the state written each time.
pub fn offer(state: &mut State, found: &[Found], now: DateTime<Utc>) -> bool {
    let found: Vec<(Found, Option<IpAddr>, Via)> =
        found.iter().map(|f| (f.clone(), None, Via::Scan)).collect();
    offer_from(state, &found, now)
}

/// [`offer`], with who sent each printer when that is known and how it
/// was found: no sender has more than [`MAX_PER_HOST`] suggestions,
/// whatever addresses it names. A suggestion already there keeps how it
/// was first found. When there is no room, what a scan found takes the
/// place of what was only overheard: the customer asked for the scan, and
/// one device on the network can fill the suggestions with made-up ones.
pub fn offer_from(
    state: &mut State,
    found: &[(Found, Option<IpAddr>, Via)],
    now: DateTime<Utc>,
) -> bool {
    let mut changed = false;
    let scanned: Vec<_> = found
        .iter()
        .filter(|(_, _, via)| *via == Via::Scan)
        .filter_map(|(found, _, _)| Entry::from_found(found).map(|e| key(&e)))
        .collect();
    for (found, from, via) in found {
        // Not on the customer's own network: never suggested.
        let Some(heard) = Entry::from_found(found) else {
            continue;
        };
        if state.list.iter().any(|entry| covers(entry, &heard)) {
            continue;
        }
        let moves = state
            .list
            .iter()
            .find(|entry| same_printer(entry, &heard))
            .map(|entry| entry.id);
        let have = state
            .suggestions
            .iter_mut()
            .find(|s| Entry::from_found(&s.found).is_some_and(|e| key(&e) == key(&heard)));
        match have {
            Some(have) => {
                if have.moves != moves {
                    have.moves = moves;
                    changed = true;
                }
                if now - have.seen >= REFRESH {
                    have.seen = now;
                    changed = true;
                }
            }
            None => {
                // Full, or this sender has its share: what was there
                // before stays, and this waits, unless a scan found it.
                let sender = from.unwrap_or(heard.host);
                let at_host = state
                    .suggestions
                    .iter()
                    .filter(|s| sender_of(s) == Some(sender))
                    .count();
                let only = (at_host >= MAX_PER_HOST).then_some(sender);
                if (only.is_some() || state.suggestions.len() >= MAX_SUGGESTIONS)
                    && (*via != Via::Scan || !make_room(state, only, &scanned))
                {
                    continue;
                }
                state.suggestions.push(Suggestion {
                    id: Uuid::new_v4(),
                    found: found.clone(),
                    moves,
                    source: *from,
                    via: Some(*via),
                    seen: now,
                });
                changed = true;
            }
        }
    }
    prune(state, now) || changed
}

/// Drops the newest suggestion that was only overheard, one of the sender
/// `only` when that is given, for what a scan found. One that the same scan
/// found too (in `scanned`) stays. Whether there was one to drop.
fn make_room(
    state: &mut State,
    only: Option<IpAddr>,
    scanned: &[(ConnectionKind, IpAddr, Vec<u16>)],
) -> bool {
    let at = state.suggestions.iter().rposition(|s| {
        s.via != Some(Via::Scan)
            && (only.is_none() || sender_of(s) == only)
            && Entry::from_found(&s.found).is_none_or(|e| !scanned.contains(&key(&e)))
    });
    match at {
        Some(at) => {
            state.suggestions.remove(at);
            true
        }
        None => false,
    }
}

/// Who a suggestion counts against: who sent it, or where it was found.
fn sender_of(s: &Suggestion) -> Option<IpAddr> {
    s.source
        .or_else(|| Entry::from_found(&s.found).map(|e| e.host))
}

/// Drops the suggestions that are older than [`KEEP`], aren't usable, or
/// are on the list by now, and a move whose entry is gone. One from a time
/// that is still to come (the clock was ahead, and was put right) counts as
/// seen now, or it would stay until then. Whether any changed.
pub fn prune(state: &mut State, now: DateTime<Utc>) -> bool {
    let before = state.suggestions.clone();
    let list = &state.list;
    state.suggestions.retain(|s| {
        now - s.seen < KEEP
            && Entry::from_found(&s.found)
                .is_some_and(|heard| !list.iter().any(|entry| covers(entry, &heard)))
    });
    for s in &mut state.suggestions {
        s.seen = s.seen.min(now);
        if s.moves
            .is_some_and(|id| !list.iter().any(|entry| entry.id == id))
        {
            s.moves = None;
        }
    }
    if state.suggestions.len() > MAX_SUGGESTIONS {
        state.suggestions.sort_by_key(|s| std::cmp::Reverse(s.seen));
        state.suggestions.truncate(MAX_SUGGESTIONS);
    }
    state.suggestions != before
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::tests::Dir;
    use crate::web::tests::Logs;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn found(kind: ConnectionKind, host: &str) -> Found {
        Found {
            kind,
            host: host.into(),
            name: None,
            serial: None,
            model: None,
        }
    }

    fn bambu(host: &str, serial: &str) -> Found {
        Found {
            serial: Some(serial.into()),
            name: Some("Workshop P1P".into()),
            ..found(ConnectionKind::Bambu, host)
        }
    }

    fn at(text: &str) -> DateTime<Utc> {
        text.parse().unwrap()
    }

    #[test]
    fn offer_suggests_what_is_not_listed_once() {
        let mut state = State::default();
        let listed = Entry::by_hand(ConnectionKind::Moonraker, "192.168.1.20", 7125, None).unwrap();
        state.list.push(listed);
        let now = at("2026-12-27T10:00:00Z");
        let heard = [
            found(ConnectionKind::Moonraker, "192.168.1.30"),
            // Listed already.
            found(ConnectionKind::Moonraker, "192.168.1.20"),
            // Not on the customer's own network.
            found(ConnectionKind::Moonraker, "8.8.8.8"),
            found(ConnectionKind::OctoPrint, "192.168.1.30:5000"),
        ];
        assert!(offer(&mut state, &heard, now));
        assert_eq!(state.suggestions.len(), 2);
        let first = state.suggestions[0].clone();
        assert_eq!(first.found.host, "192.168.1.30");
        assert_eq!(first.moves, None);
        assert_eq!(first.seen, now);

        // Heard again soon after: the same suggestion, nothing to write.
        let soon = now + TimeDelta::minutes(5);
        assert!(!offer(&mut state, &heard, soon));
        assert_eq!(state.suggestions[0], first);
        // Hours on, nothing new: still nothing to write.
        assert!(!offer(&mut state, &heard, now + TimeDelta::hours(2)));
        // Half a day on, its time is brought up to date, under the same id.
        let later = now + TimeDelta::hours(13);
        assert!(offer(&mut state, &heard[..1], later));
        assert_eq!(state.suggestions[0].id, first.id);
        assert_eq!(state.suggestions[0].seen, later);

        // Added to the list by hand: no longer suggested.
        let octo = Entry::by_hand(ConnectionKind::OctoPrint, "192.168.1.30", 5000, None).unwrap();
        state.list.push(octo);
        assert!(offer(&mut state, &[], later));
        assert_eq!(state.suggestions.len(), 1);
    }

    #[test]
    fn a_known_printer_at_a_new_address_is_offered_as_a_move() {
        let mut state = State::default();
        let p1p = Entry::from_found(&bambu("192.168.1.9", "01P00A123456789")).unwrap();
        let mut voron =
            Entry::from_found(&found(ConnectionKind::Moonraker, "192.168.1.40")).unwrap();
        voron.name = Some("Voron".into());
        state.list = vec![p1p.clone(), voron.clone()];
        let now = at("2026-12-27T10:00:00Z");
        let heard = [
            bambu("192.168.1.20", "01P00A123456789"),
            // Another serial number: a printer of its own.
            bambu("192.168.1.21", "01P00A999999999"),
            Found {
                name: Some("Voron".into()),
                ..found(ConnectionKind::Moonraker, "192.168.1.41")
            },
        ];
        assert!(offer(&mut state, &heard, now));
        let moves: Vec<_> = state.suggestions.iter().map(|s| s.moves).collect();
        assert_eq!(moves, [Some(p1p.id), None, Some(voron.id)]);
        // The entries stay where they were.
        assert_eq!(state.list, [p1p.clone(), voron]);

        // The entry deleted: still a printer to suggest, but no move.
        state.list.retain(|entry| entry.id != p1p.id);
        assert!(offer(&mut state, &[], now));
        assert_eq!(state.suggestions[0].moves, None);
    }

    #[test]
    fn suggestions_older_than_a_day_are_dropped() {
        let mut state = State::default();
        let now = at("2026-12-27T10:00:00Z");
        offer(
            &mut state,
            &[found(ConnectionKind::Moonraker, "192.168.1.30")],
            now,
        );
        let almost = now + KEEP - TimeDelta::seconds(1);
        assert!(!offer(&mut state, &[], almost));
        assert_eq!(state.suggestions.len(), 1);
        assert!(offer(&mut state, &[], now + KEEP));
        assert!(state.suggestions.is_empty());
    }

    #[test]
    fn suggestions_are_capped() {
        let mut state = State::default();
        let now = at("2026-12-27T10:00:00Z");
        let heard: Vec<Found> = (0..300)
            .map(|i| {
                found(
                    ConnectionKind::Moonraker,
                    &format!("10.0.{}.{}", i / 200, i % 200 + 1),
                )
            })
            .collect();
        offer(&mut state, &heard, now);
        assert_eq!(state.suggestions.len(), MAX_SUGGESTIONS);
    }

    #[tokio::test(start_paused = true)]
    async fn a_listen_that_fails_is_logged_once_and_retried_every_minute() {
        let (logs, _guard) = Logs::capture();
        let dir = Dir::new();
        let store = Arc::new(Store::open(&dir.0).unwrap());
        let failed = Arc::new(AtomicUsize::new(0));
        let worked = Arc::new(AtomicUsize::new(0));
        let (f, w) = (failed.clone(), worked.clone());
        let broken: Listen = Box::new(move || {
            f.fetch_add(1, Ordering::SeqCst);
            Box::pin(async { Err("no multicast on this network".to_owned()) })
        });
        let fine: Listen = Box::new(move || {
            w.fetch_add(1, Ordering::SeqCst);
            Box::pin(async {
                tokio::time::sleep(Duration::from_secs(6)).await;
                Ok(Round {
                    found: vec![(found(ConnectionKind::Moonraker, "192.168.1.30"), None)],
                    notes: Vec::new(),
                })
            })
        });
        let shutdown = CancellationToken::new();
        let task = tokio::spawn(run_with(
            store.clone(),
            shutdown.clone(),
            vec![("SSDP", Via::Ssdp, broken), ("mDNS", Via::Mdns, fine)],
        ));
        tokio::time::sleep(Duration::from_secs(150)).await;
        shutdown.cancel();
        task.await.unwrap();

        // At 0, 60 and 120 seconds, and said once.
        assert_eq!(failed.load(Ordering::SeqCst), 3);
        assert!(worked.load(Ordering::SeqCst) >= 20);
        let text = logs.text();
        assert_eq!(
            text.matches("couldn't listen for printers").count(),
            1,
            "{text}"
        );
        assert!(text.contains("no multicast on this network"), "{text}");
        // What the other one heard is offered.
        let suggestions = store.get().suggestions;
        assert_eq!(suggestions.len(), 1);
        assert_eq!(suggestions[0].found.host, "192.168.1.30");
    }

    #[tokio::test(start_paused = true)]
    async fn both_failing_doesnt_spin() {
        let dir = Dir::new();
        let store = Arc::new(Store::open(&dir.0).unwrap());
        let calls = Arc::new(AtomicUsize::new(0));
        let sources = (0..2)
            .map(|_| {
                let calls = calls.clone();
                let listen: Listen = Box::new(move || {
                    calls.fetch_add(1, Ordering::SeqCst);
                    Box::pin(async { Err("no".to_owned()) })
                });
                ("x", Via::Mdns, listen)
            })
            .collect();
        let shutdown = CancellationToken::new();
        let task = tokio::spawn(run_with(store, shutdown.clone(), sources));
        tokio::time::sleep(Duration::from_secs(59)).await;
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        shutdown.cancel();
        task.await.unwrap();
    }

    #[test]
    fn what_changes_in_a_suggestion_already_there_writes_nothing() {
        let mut state = State::default();
        let now = at("2026-12-27T10:00:00Z");
        assert!(offer(
            &mut state,
            &[bambu("192.168.1.30", "01P00A000000001")],
            now
        ));
        let first = state.suggestions[0].clone();
        // A device that says something else each time it is heard: the
        // set of suggestions is the same, so nothing is written.
        for i in 2..20 {
            let heard = bambu("192.168.1.30", &format!("01P00A{i:09}"));
            assert!(!offer(&mut state, &[heard], now + TimeDelta::minutes(i)));
        }
        assert_eq!(state.suggestions, [first]);
    }

    #[test]
    fn one_address_gets_a_few_suggestions_at_most() {
        let mut state = State::default();
        let now = at("2026-12-27T10:00:00Z");
        let heard: Vec<Found> = (1..=40)
            .map(|port| found(ConnectionKind::Moonraker, &format!("192.168.1.30:{port}")))
            .chain([found(ConnectionKind::OctoPrint, "192.168.1.31")])
            .collect();
        offer(&mut state, &heard, now);
        let at_30 = state
            .suggestions
            .iter()
            .filter(|s| s.found.host.starts_with("192.168.1.30"))
            .count();
        assert_eq!(at_30, MAX_PER_HOST);
        assert!(
            state
                .suggestions
                .iter()
                .any(|s| s.found.host == "192.168.1.31")
        );
    }

    #[test]
    fn one_sender_gets_a_few_suggestions_whatever_it_claims() {
        let mut state = State::default();
        let now = at("2026-12-27T10:00:00Z");
        let flooder: IpAddr = "192.168.1.66".parse().unwrap();
        // One device announcing printers at many addresses it names.
        let heard: Vec<(Found, Option<IpAddr>, Via)> = (0..40)
            .map(|i| {
                (
                    bambu(&format!("192.168.1.{}", 100 + i), &format!("01P00A{i:09}")),
                    Some(flooder),
                    Via::Ssdp,
                )
            })
            .chain([(
                bambu("192.168.1.9", SERIAL_REAL),
                Some("192.168.1.9".parse().unwrap()),
                Via::Ssdp,
            )])
            .collect();
        offer_from(&mut state, &heard, now);
        let from_flooder = state
            .suggestions
            .iter()
            .filter(|s| s.source == Some(flooder))
            .count();
        assert_eq!(from_flooder, MAX_PER_HOST);
        assert!(
            state
                .suggestions
                .iter()
                .any(|s| s.found.host == "192.168.1.9")
        );
        assert_eq!(state.suggestions.len(), MAX_PER_HOST + 1);
    }

    const SERIAL_REAL: &str = "01S00C987654321";

    #[test]
    fn a_flood_doesnt_push_out_what_was_there() {
        let mut state = State::default();
        let then = at("2026-12-27T10:00:00Z");
        let old: Vec<Found> = (0..MAX_SUGGESTIONS)
            .map(|i| {
                found(
                    ConnectionKind::Moonraker,
                    &format!("10.0.{}.{}", i / 200, i % 200 + 1),
                )
            })
            .collect();
        offer(&mut state, &old, then);
        let before = state.suggestions.clone();
        assert_eq!(before.len(), MAX_SUGGESTIONS);
        // A round later, many new ones: what was heard before stays, and
        // nothing is written.
        let flood: Vec<Found> = (0..100)
            .map(|i| found(ConnectionKind::Moonraker, &format!("10.1.0.{}", i + 1)))
            .collect();
        assert!(!offer(&mut state, &flood, then + TimeDelta::minutes(1)));
        assert_eq!(state.suggestions, before);
    }

    /// What was overheard over mDNS, which doesn't say who answered.
    fn mdns(found: Found) -> (Found, Option<IpAddr>, Via) {
        (found, None, Via::Mdns)
    }

    #[test]
    fn a_scan_makes_room_among_what_was_only_overheard() {
        let mut state = State::default();
        let now = at("2026-12-27T10:00:00Z");
        // One device can answer for as many addresses as it likes.
        let flood: Vec<_> = (0..MAX_SUGGESTIONS)
            .map(|i| {
                mdns(found(
                    ConnectionKind::Moonraker,
                    &format!("10.0.{}.{}", i / 200, i % 200 + 1),
                ))
            })
            .collect();
        offer_from(&mut state, &flood, now);
        assert_eq!(state.suggestions.len(), MAX_SUGGESTIONS);
        let first = state.suggestions[0].clone();
        // The scan answers for the newest one there too: it isn't what
        // makes room for the others.
        let newest = state.suggestions.last().unwrap().clone();
        let scan = [
            newest.found.clone(),
            found(ConnectionKind::Moonraker, "192.168.1.30"),
            found(ConnectionKind::OctoPrint, "192.168.1.31"),
        ];
        assert!(offer(&mut state, &scan, now));
        assert_eq!(state.suggestions.len(), MAX_SUGGESTIONS);
        for f in &scan {
            assert!(state.suggestions.iter().any(|s| s.found == *f), "{f:?}");
        }
        // The newest overheard ones went, not those there the longest.
        assert_eq!(state.suggestions[0], first);
        // What is overheard after that doesn't push the scan's out.
        let more = [mdns(found(ConnectionKind::Moonraker, "10.9.0.1"))];
        assert!(!offer_from(&mut state, &more, now));
    }

    #[test]
    fn a_scan_makes_room_at_an_address_others_filled() {
        let mut state = State::default();
        let now = at("2026-12-27T10:00:00Z");
        let made_up: Vec<_> = (1..=4)
            .map(|port| {
                mdns(found(
                    ConnectionKind::Moonraker,
                    &format!("192.168.1.30:{port}"),
                ))
            })
            .collect();
        offer_from(&mut state, &made_up, now);
        assert_eq!(state.suggestions.len(), MAX_PER_HOST);
        let real = found(ConnectionKind::Moonraker, "192.168.1.30");
        assert!(offer(&mut state, std::slice::from_ref(&real), now));
        assert_eq!(state.suggestions.len(), MAX_PER_HOST);
        assert!(state.suggestions.iter().any(|s| s.found == real));
    }

    #[test]
    fn a_scan_doesnt_push_out_what_a_scan_found() {
        let mut state = State::default();
        let now = at("2026-12-27T10:00:00Z");
        let old: Vec<Found> = (0..MAX_SUGGESTIONS)
            .map(|i| {
                found(
                    ConnectionKind::Moonraker,
                    &format!("10.0.{}.{}", i / 200, i % 200 + 1),
                )
            })
            .collect();
        offer(&mut state, &old, now);
        let before = state.suggestions.clone();
        let more = [found(ConnectionKind::Moonraker, "192.168.1.30")];
        assert!(!offer(&mut state, &more, now));
        assert_eq!(state.suggestions, before);
    }

    #[test]
    fn a_suggestion_from_the_future_counts_from_now() {
        let mut state = State::default();
        let now = at("2026-12-27T10:00:00Z");
        // Found while the clock was a year ahead, which was then put right.
        let ahead = now + TimeDelta::days(365);
        offer(
            &mut state,
            &[found(ConnectionKind::Moonraker, "192.168.1.30")],
            ahead,
        );
        assert!(offer(&mut state, &[], now));
        assert_eq!(state.suggestions[0].seen, now);
        assert!(!offer(&mut state, &[], now));
        assert!(offer(&mut state, &[], now + KEEP));
        assert!(state.suggestions.is_empty());
    }

    #[test]
    fn a_name_moves_only_a_printer_of_the_same_kind() {
        let mut state = State::default();
        let mut voron =
            Entry::from_found(&found(ConnectionKind::Moonraker, "192.168.1.40")).unwrap();
        voron.name = Some("Voron".into());
        state.list = vec![voron];
        let now = at("2026-12-27T10:00:00Z");
        let octoprint = Found {
            name: Some("Voron".into()),
            ..found(ConnectionKind::OctoPrint, "192.168.1.41")
        };
        offer(&mut state, &[octoprint], now);
        assert_eq!(state.suggestions[0].moves, None);
    }

    #[tokio::test(start_paused = true)]
    async fn a_port_that_cant_be_used_is_a_note_not_a_failure() {
        let (logs, _guard) = Logs::capture();
        let dir = Dir::new();
        let store = Arc::new(Store::open(&dir.0).unwrap());
        let calls = Arc::new(AtomicUsize::new(0));
        let c = calls.clone();
        let half: Listen = Box::new(move || {
            c.fetch_add(1, Ordering::SeqCst);
            Box::pin(async {
                tokio::time::sleep(Duration::from_secs(6)).await;
                Ok(Round {
                    found: Vec::new(),
                    notes: vec!["UDP port 2021 is in use".to_owned()],
                })
            })
        });
        let shutdown = CancellationToken::new();
        let task = tokio::spawn(run_with(
            store,
            shutdown.clone(),
            vec![("SSDP", Via::Ssdp, half)],
        ));
        tokio::time::sleep(Duration::from_secs(61)).await;
        shutdown.cancel();
        task.await.unwrap();
        // Every round, not once a minute; said once, and not as a failure.
        assert!(calls.load(Ordering::SeqCst) >= 10);
        let text = logs.text();
        assert_eq!(text.matches("UDP port 2021 is in use").count(), 1, "{text}");
        assert!(!text.contains("couldn't listen"), "{text}");
        assert!(!text.contains("works again"), "{text}");
    }
}
