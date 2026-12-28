//! Keeps one printer's connection going. Every kind of printer is followed
//! the same way: connect, follow until something fails, say why on the
//! printer's card, wait, and try again. The kinds differ only in what a
//! session does ([`Link`]).
//!
//! The wait starts at five seconds and doubles up to two minutes, with a
//! little randomness so that printers switched off together aren't all
//! tried at the same instant. A session that held for a minute starts the
//! wait over. While a printer is away its card reads "Connecting" or
//! "Offline", which is what the `printer_offline` notification counts from.
//! The task runs inside `Events::spawn`, so it ends where it waits when
//! Rollcall shuts down.

use crate::models::{LinkState, Live, Telemetry};
use std::{convert::Infallible, fmt::Display, future::Future, sync::Arc, time::Duration};
use tokio::{sync::RwLock, time::Instant};
use uuid::Uuid;

/// The first wait after a connection is lost.
const FIRST_WAIT: Duration = Duration::from_secs(5);
/// The longest wait between two tries.
const LONGEST_WAIT: Duration = Duration::from_secs(120);
/// A session that lasted this long was a working connection: the next loss
/// starts from the first wait again.
const STEADY: Duration = Duration::from_secs(60);

/// One kind of printer connection.
pub trait Link: Send {
    type Error: Display + Send;

    /// The printer's address, for the log.
    fn address(&self) -> &str;

    /// Connects and follows the printer until something fails. It sets the
    /// card to online once it's through; what it keeps between sessions
    /// (the print it follows, what it read last) lives in `self`.
    fn session(
        &mut self,
        live: &Arc<RwLock<Live>>,
    ) -> impl Future<Output = Result<Infallible, Self::Error>> + Send;

    /// Why the session ended, in plain words for the printer's card.
    fn reason(&self, e: &Self::Error) -> String;
}

/// The waits between tries.
#[derive(Debug)]
pub struct Backoff {
    wait: Duration,
}

impl Default for Backoff {
    fn default() -> Self {
        Self { wait: FIRST_WAIT }
    }
}

impl Backoff {
    /// How long to wait now; the next wait is twice as long, up to the
    /// longest. `roll` is a random number that moves the wait by up to a
    /// fifth either way.
    pub fn next(&mut self, roll: u32) -> Duration {
        let base = self.wait;
        self.wait = (self.wait * 2).min(LONGEST_WAIT);
        // 0.8 to 1.2 times the wait.
        let share = 800 + u64::from(roll % 401);
        Duration::from_millis(base.as_millis() as u64 * share / 1000)
    }

    pub fn reset(&mut self) {
        self.wait = FIRST_WAIT;
    }
}

fn roll() -> u32 {
    use rand_core::RngCore;
    rand_core::OsRng.next_u32()
}

/// Follows a printer until the task is stopped.
pub async fn supervise<L: Link>(printer_id: Uuid, live: Arc<RwLock<Live>>, mut link: L) {
    let mut backoff = Backoff::default();
    loop {
        {
            let mut l = live.write().await;
            l.state = LinkState::Connecting;
            l.busy = false;
            l.paused = false;
            l.telemetry = Telemetry::default();
        }
        tracing::debug!("printer {printer_id}: connecting to {}", link.address());
        let started = Instant::now();
        let Err(e) = link.session(&live).await;
        tracing::info!("printer {printer_id} ({}): {e}", link.address());
        {
            let mut l = live.write().await;
            l.state = LinkState::Offline;
            l.busy = false;
            l.paused = false;
            l.telemetry = Telemetry::default();
            l.message = Some(link.reason(&e));
        }
        let steady = started.elapsed() > STEADY;
        if steady {
            backoff.reset();
        }
        let wait = backoff.next(roll());
        tracing::debug!(
            "printer {printer_id}: connected for {} s; trying again in {} s",
            started.elapsed().as_secs(),
            wait.as_secs()
        );
        tokio::time::sleep(wait).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::Heater;

    #[test]
    fn waits_double_up_to_two_minutes_with_some_spread() {
        let mut b = Backoff::default();
        // The middle of the spread is the plain wait.
        let plain: Vec<u64> = (0..7).map(|_| b.next(200).as_secs()).collect();
        assert_eq!(plain, [5, 10, 20, 40, 80, 120, 120]);
        b.reset();
        assert_eq!(b.next(0), Duration::from_secs(4));
        assert_eq!(b.next(400), Duration::from_secs(12));
        // Any roll stays within a fifth.
        let mut b = Backoff::default();
        for roll in [1, 77, 399, 401, u32::MAX] {
            b.reset();
            let w = b.next(roll);
            assert!(w >= Duration::from_secs(4) && w <= Duration::from_secs(6));
        }
    }

    struct Flaky {
        tries: Arc<std::sync::atomic::AtomicU32>,
    }

    impl Link for Flaky {
        type Error = String;

        fn address(&self) -> &str {
            "printer.test"
        }

        async fn session(&mut self, live: &Arc<RwLock<Live>>) -> Result<Infallible, String> {
            let n = self.tries.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            if n == 0 {
                let mut l = live.write().await;
                l.telemetry.bed = Some(Heater::new(60.0, Some(60.0)));
                l.busy = true;
                l.paused = true;
                return Err("no answer".into());
            }
            live.write().await.state = LinkState::Online;
            std::future::pending().await
        }

        fn reason(&self, e: &String) -> String {
            format!("Can't reach it: {e}")
        }
    }

    /// A lost connection shows as offline with its reason, and without the
    /// temperatures or the print it had, then is tried again after the wait.
    #[tokio::test(start_paused = true)]
    async fn a_lost_connection_is_shown_and_tried_again() {
        let live = Arc::new(RwLock::new(Live::default()));
        let tries = Arc::new(std::sync::atomic::AtomicU32::new(0));
        let task = tokio::spawn(supervise(
            Uuid::nil(),
            live.clone(),
            Flaky {
                tries: tries.clone(),
            },
        ));
        tokio::time::sleep(Duration::from_secs(1)).await;
        {
            let l = live.read().await;
            assert_eq!(l.state, LinkState::Offline);
            assert_eq!(l.message.as_deref(), Some("Can't reach it: no answer"));
            assert_eq!(l.telemetry, Telemetry::default());
            assert!(!l.busy && !l.paused);
        }
        tokio::time::sleep(Duration::from_secs(6)).await;
        assert_eq!(live.read().await.state, LinkState::Online);
        assert_eq!(tries.load(std::sync::atomic::Ordering::SeqCst), 2);
        task.abort();
    }

    /// What the log holds, for the test below.
    #[derive(Clone, Default)]
    struct Captured(Arc<std::sync::Mutex<Vec<u8>>>);

    impl std::io::Write for Captured {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(b);
            Ok(b.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    /// At Debug, the log says where a printer is reached and when it's
    /// tried again; at Normal it says only why it was lost.
    #[tokio::test(start_paused = true)]
    async fn debug_says_how_a_connection_goes() {
        async fn log_at(level: tracing::Level) -> String {
            let out = Captured::default();
            let writer = out.clone();
            let subscriber = tracing_subscriber::fmt()
                .with_max_level(level)
                .with_ansi(false)
                .with_writer(move || writer.clone())
                .finish();
            let _on = tracing::subscriber::set_default(subscriber);
            let live = Arc::new(RwLock::new(Live::default()));
            let flaky = Flaky {
                tries: Arc::default(),
            };
            // Polled on this thread, so the subscriber above sees it.
            let run = supervise(Uuid::nil(), live, flaky);
            let _ = tokio::time::timeout(Duration::from_secs(7), run).await;
            String::from_utf8(out.0.lock().unwrap().clone()).unwrap()
        }
        let debug = log_at(tracing::Level::DEBUG).await;
        assert!(debug.contains("connecting to printer.test"), "{debug}");
        assert!(debug.contains("trying again in"), "{debug}");
        assert!(debug.contains("no answer"), "{debug}");
        let normal = log_at(tracing::Level::INFO).await;
        assert!(normal.contains("no answer"), "{normal}");
        assert!(!normal.contains("connecting to"), "{normal}");
    }
}
