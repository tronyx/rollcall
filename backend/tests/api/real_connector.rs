//! The connector program's own library (`rollcall-connector`) against this
//! Rollcall, from the pairing code to a printer's card: what the fake
//! connector of the other tests stands in for.
//!
//! Without TLS, and with pretend printers on this machine, which the
//! connector takes only in tests (its `test-plain` feature).

use super::connectors::new_code;
use super::printers::sim_moonraker_ws;
use super::*;
use rollcall::models::{ConnectionKind, LinkState, Live};
use rollcall::tunnel::frame::RefusalCode;
use rollcall::tunnel::mux::{BoxIo, OpenError};
use rollcall_connector::link::{self, LinkStatus, PlainTransport, Transport};
use rollcall_connector::list::Entry;
use rollcall_connector::pair;
use rollcall_connector::state::Store;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::watch;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;
use url::Url;
use uuid::Uuid;

/// What a printer's card says when it isn't on its connector's list.
const REFUSED: &str = "The Rollcall Connector refused to connect to this printer. Add the \
                       printer to its list, on the Rollcall Connector's page.";

/// The connector's connection without TLS, counting how often it is made.
struct Counted(Arc<AtomicUsize>);

impl Transport for Counted {
    fn connect<'a>(
        &'a self,
        url: &'a Url,
    ) -> Pin<Box<dyn Future<Output = std::io::Result<BoxIo>> + Send + 'a>> {
        self.0.fetch_add(1, Ordering::SeqCst);
        PlainTransport.connect(url)
    }
}

/// A whole Rollcall on a real port, its API under `/api` as the connector
/// asks for it: the address a customer would type into the connector.
async fn rollcall() -> (AppState, Router, Url) {
    let st = state(test_db().await);
    let admin = signed_in(st.clone()).await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let router = Router::new().nest("/api", routes::api(st.clone()));
    tokio::spawn(async move {
        axum::serve(
            listener,
            router.into_make_service_with_connect_info::<std::net::SocketAddr>(),
        )
        .await
        .unwrap();
    });
    let address = Url::parse(&format!("http://127.0.0.1:{port}")).unwrap();
    (st, admin, address)
}

/// The connector program's library, running: paired with the Rollcall at an
/// address through a code an admin made, and holding its tunnel.
struct RealConnector {
    /// Which connector it is in Rollcall.
    id: Uuid,
    /// The pairing code it was given.
    code: String,
    store: Arc<Store>,
    status: watch::Receiver<LinkStatus>,
    /// How often it connected to Rollcall for the tunnel.
    connects: Arc<AtomicUsize>,
    shutdown: CancellationToken,
    task: JoinHandle<()>,
}

impl RealConnector {
    /// Pairs a connector called `name` in Rollcall, with `list` as its own
    /// list, and starts its tunnel.
    async fn start(admin: &Router, address: &Url, name: &str, list: Vec<Entry>) -> RealConnector {
        // The customer's part: a code made in Rollcall's Settings.
        let (id, code) = new_code(admin, name).await;
        // The connector's: a data folder of its own, and the code typed in.
        let dir = run_dir().join(format!("connector-{}", Uuid::new_v4().simple()));
        let store = Arc::new(Store::open(&dir).unwrap());
        store
            .update(|state| {
                state.name = name.to_owned();
                state.list = list;
            })
            .unwrap();
        let paired = pair::pair_plain(address, &code).await.unwrap();
        assert_eq!(paired.connector_id.to_string(), id);
        store
            .update(|state| state.address = Some(pair::text(address)))
            .unwrap();
        store.set_key(Some(&paired.key)).unwrap();

        let (status_in, status) = watch::channel(LinkStatus::Unpaired);
        let connects = Arc::new(AtomicUsize::new(0));
        let shutdown = CancellationToken::new();
        let task = tokio::spawn(link::run_with_loopback_for_tests(
            store.clone(),
            Arc::new(Counted(connects.clone())),
            status_in,
            shutdown.clone(),
        ));
        RealConnector {
            id: id.parse().unwrap(),
            code,
            store,
            status,
            connects,
            shutdown,
            task,
        }
    }

    /// Waits until the connector says of itself what `is` takes, for at most
    /// `within`.
    async fn until(&mut self, within: Duration, what: &str, is: impl Fn(&LinkStatus) -> bool) {
        let waited = tokio::time::timeout(within, self.status.wait_for(|s| is(s)))
            .await
            .map(|waited| waited.is_ok());
        let stopped = match waited {
            Ok(true) => return,
            Ok(false) => true,
            Err(_) => false,
        };
        let status = self.status.borrow().clone();
        panic!("{what}: not within {within:?} (stopped: {stopped}): {status:?}");
    }

    /// Waits until the tunnel is up at both ends and Rollcall has a list
    /// of `entries` entries from it.
    async fn connected(&mut self, st: &AppState, entries: usize) {
        let up = |s: &LinkStatus| matches!(s, LinkStatus::Connected { .. });
        self.until(Duration::from_secs(10), "connected", up).await;
        let id = self.id;
        until("the Rollcall Connector's list in Rollcall", || async {
            let lists = st.connectors.lists();
            lists.iter().any(|l| l.0 == id && l.2.len() == entries)
        })
        .await;
    }

    /// Stops the connector as its program is stopped.
    async fn stop(self) {
        self.shutdown.cancel();
        self.task.await.unwrap();
    }
}

/// An entry of the connector's list for a Klipper printer on this machine,
/// at `port`: what only a test may list.
fn on_this_machine(port: u16) -> Entry {
    Entry {
        id: Uuid::new_v4(),
        kind: ConnectionKind::Moonraker,
        host: "127.0.0.1".parse().unwrap(),
        ports: vec![port],
        name: Some("Voron".into()),
        serial: None,
        model: None,
    }
}

/// The connector `id` as `GET /connectors` (Settings) shows it.
async fn shown(admin: &Router, id: Uuid) -> Value {
    let (status, body) = call(admin, Method::GET, "/connectors", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let all = body.as_array().unwrap();
    let found = all.iter().find(|h| h["id"] == json!(id.to_string()));
    found.cloned().unwrap_or(Value::Null)
}

/// A Klipper printer in Rollcall at `host` through the connector `connector`.
async fn printer_through(admin: &Router, connector: Uuid, host: &str) -> Uuid {
    let (status, printer) = call(
        admin,
        Method::POST,
        "/printers",
        Some(json!({"name": host})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{printer}");
    let printer: Uuid = printer["id"].as_str().unwrap().parse().unwrap();
    let connection = json!({"kind": "moonraker", "host": host, "secret": "secret-key", "connector_id": connector});
    let uri = format!("/printers/{printer}/connection");
    let (status, body) = call(admin, Method::PUT, &uri, Some(connection)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    printer
}

/// The printer's card, once it is in `state`.
async fn card(st: &AppState, printer: Uuid, state: LinkState) -> Live {
    let mut live = Live::default();
    for _ in 0..400 {
        live = st.printers.live(printer).await;
        if live.state == state && (state == LinkState::Online || live.message.is_some()) {
            return live;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("the printer never was {state:?}: {live:?}");
}

/// A code made in Rollcall and typed into the connector is all it takes: the
/// connector has its key, connects by itself, and Settings shows it
/// connected, with what it runs on and its version.
#[tokio::test]
async fn pairs_and_connects() {
    let (st, admin, address) = rollcall().await;
    let mut connector = RealConnector::start(&admin, &address, "Workshop", Vec::new()).await;
    connector.connected(&st, 0).await;

    assert!(st.connectors.connected(connector.id));
    let row = shown(&admin, connector.id).await;
    assert_eq!(row["name"], "Workshop", "{row}");
    assert_eq!(row["connected"], true, "{row}");
    assert_eq!(row["platform"], json!(rollcall_connector::platform()));
    assert_eq!(row["version"], rollcall_connector::VERSION);
    // It connected once, and the code it used is spent.
    assert_eq!(connector.connects.load(Ordering::SeqCst), 1);
    let again = pair::pair_plain(&address, &connector.code).await;
    assert_eq!(again, Err(pair::PairError::Code));

    // Stopped, it says so to Rollcall, which shows it as not connected.
    let id = connector.id;
    connector.stop().await;
    until("the Rollcall Connector gone", || async {
        !st.connectors.connected(id)
    })
    .await;
    assert_eq!(shown(&admin, id).await["connected"], false);
}

/// A printer on the connector's list is followed through the real connector:
/// its card goes live, and what Rollcall says reaches the printer.
#[tokio::test]
async fn dials_a_listed_printer_through_the_real_connector() {
    let (st, admin, address) = rollcall().await;
    let sim = sim_moonraker_ws::Printer::default();
    let port = sim_moonraker_ws::start(sim.clone()).await;
    let list = vec![on_this_machine(port)];
    let mut connector = RealConnector::start(&admin, &address, "Workshop", list).await;
    connector.connected(&st, 1).await;
    // Rollcall has the list as the connector keeps it.
    let lists = st.connectors.lists();
    let entry = &lists.iter().find(|l| l.0 == connector.id).unwrap().2[0];
    assert_eq!(
        (entry.kind.as_str(), entry.host.as_str(), &entry.ports),
        ("moonraker", "127.0.0.1", &vec![port])
    );

    let printer = printer_through(&admin, connector.id, &format!("127.0.0.1:{port}")).await;
    card(&st, printer, LinkState::Online).await;
    // Through the connector, all the way: the printer was spoken to.
    assert!(sim.sockets.load(Ordering::SeqCst) >= 1);
    assert!(
        sim.methods()
            .iter()
            .any(|m| m == "printer.objects.subscribe")
    );

    // Taken off the connector's list in its page, the printer is refused
    // the next time it is connected to; put back, it is followed again.
    connector.store.update(|state| state.list.clear()).unwrap();
    let id = connector.id;
    until("the list taken away", || async {
        st.connectors
            .lists()
            .iter()
            .any(|l| l.0 == id && l.2.is_empty())
    })
    .await;
    st.printers.reload(printer).await;
    assert_eq!(
        card(&st, printer, LinkState::Offline).await.message,
        Some(REFUSED.to_string())
    );
    connector
        .store
        .update(|state| state.list = vec![on_this_machine(port)])
        .unwrap();
    card(&st, printer, LinkState::Online).await;

    st.printers.stop(printer).await;
    connector.stop().await;
}

/// What isn't on the connector's list isn't connected to: the printer's
/// card says the connector refused it, and a Rollcall that asked all the
/// same is told "not listed" by the connector itself, which connects to
/// nothing.
#[tokio::test]
async fn unlisted_printer_is_refused_with_the_right_text() {
    let (st, admin, address) = rollcall().await;
    let sim = sim_moonraker_ws::Printer::default();
    let listed = sim_moonraker_ws::start(sim.clone()).await;
    // Something else on the connector's machine, which nobody put on a list.
    let other = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let unlisted = other.local_addr().unwrap().port();
    let list = vec![on_this_machine(listed)];
    let mut connector = RealConnector::start(&admin, &address, "Workshop", list).await;
    connector.connected(&st, 1).await;

    let printer = printer_through(&admin, connector.id, &format!("127.0.0.1:{unlisted}")).await;
    let live = card(&st, printer, LinkState::Offline).await;
    assert_eq!(live.message, Some(REFUSED.to_string()));

    // Past Rollcall's own check: the connector goes by its list.
    let tunnel = st.connectors.get(connector.id).unwrap();
    let more = [
        ("127.0.0.1", unlisted),
        ("localhost", listed),
        ("192.168.1.50", listed),
        ("93.184.216.34", 80),
        ("::1", listed),
    ];
    for (host, port) in more {
        match tunnel.open(host, port).await {
            Err(OpenError::Refused(refusal)) => {
                assert_eq!(refusal.code, RefusalCode::NotListed, "{host}:{port}")
            }
            Err(e) => panic!("{host}:{port}: {e}"),
            Ok(_) => panic!("{host}:{port} was opened"),
        }
    }
    let came = tokio::time::timeout(Duration::from_millis(300), other.accept()).await;
    assert!(came.is_err(), "something connected");
    assert_eq!(sim.sockets.load(Ordering::SeqCst), 0);

    // What is on the list opens, and bytes pass both ways.
    let mut stream = tunnel.open("127.0.0.1", listed).await.unwrap();
    stream
        .write_all(b"GET /nothing HTTP/1.1\r\nHost: voron\r\nConnection: close\r\n\r\n")
        .await
        .unwrap();
    let mut answer = [0u8; 8];
    stream.read_exact(&mut answer).await.unwrap();
    assert_eq!(&answer, b"HTTP/1.1");

    st.printers.stop(printer).await;
    connector.stop().await;
}

/// Removed in Rollcall, the connector is told (1008), tries once more, is
/// answered 401, and stops for good: it says it was removed, keeps its
/// list, and doesn't connect again.
///
/// On a real clock, because Rollcall here is on a real port: the try
/// after the removal comes 6 to 7.2 seconds later. That nothing is tried
/// for a day after it is the connector's own test, on a paused clock
/// (`a_removed_connector_stops_and_keeps_its_list`); here it is a moment.
#[tokio::test]
async fn removed_connector_stops_and_says_so() {
    let (st, admin, address) = rollcall().await;
    let list = vec![on_this_machine(7125)];
    let mut connector = RealConnector::start(&admin, &address, "Workshop", list.clone()).await;
    connector.connected(&st, 1).await;
    assert_eq!(connector.connects.load(Ordering::SeqCst), 1);

    let uri = format!("/connectors/{}", connector.id);
    let (status, body) = call(&admin, Method::DELETE, &uri, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(!st.connectors.connected(connector.id));

    // It doesn't know yet which it was, removed or connected again from
    // elsewhere: the next try tells.
    let waiting = |s: &LinkStatus| matches!(s, LinkStatus::Waiting { reason, .. } if reason == link::reason::REPLACED);
    connector
        .until(Duration::from_secs(3), "told", waiting)
        .await;
    assert_eq!(connector.connects.load(Ordering::SeqCst), 1);
    let removed = |s: &LinkStatus| *s == LinkStatus::Removed;
    connector
        .until(Duration::from_secs(20), "removed", removed)
        .await;
    assert_eq!(connector.connects.load(Ordering::SeqCst), 2);

    // Nothing more is tried, it still says so, and it kept its list and
    // its key: only pairing it again changes that.
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(connector.connects.load(Ordering::SeqCst), 2);
    assert_eq!(*connector.status.borrow(), LinkStatus::Removed);
    assert!(!connector.task.is_finished());
    assert_eq!(connector.store.get().list, list);
    assert!(connector.store.key().is_some());
    assert_eq!(shown(&admin, connector.id).await, Value::Null);
    assert!(!st.connectors.connected(connector.id));
    connector.stop().await;
}

#[tokio::test]
async fn a_slice_goes_from_the_real_connector_to_the_prints_page() {
    use rollcall_connector::slices::{Slice, Slices};

    let (_st, admin, address) = rollcall().await;
    let connector = RealConnector::start(&admin, &address, "Garage", Vec::new()).await;
    let slices = Slices::plain_for_tests(connector.store.clone()).unwrap();
    let slice = Slice {
        id: Uuid::new_v4(),
        name: "Dragon.gcode".into(),
        sliced_at: chrono::Utc::now() - chrono::Duration::hours(2),
        gcode: orca_gcode(&[("Generic PLA", "12.5")]),
    };
    let pc = Uuid::new_v4();
    slices.add(slice.clone(), pc).unwrap();

    // Nobody is chosen for its slices yet: it stays, and says why.
    assert!(!slices.flush().await);
    assert!(
        slices
            .status()
            .why
            .unwrap()
            .starts_with("Choose an account")
    );
    let (_, me) = call(&admin, Method::GET, "/users", None).await;
    let (status, body) = call(
        &admin,
        Method::PATCH,
        &format!("/connectors/{}", connector.id),
        Some(json!({ "slices_owner_id": me[0]["id"] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(slices.flush().await);
    // Again, as after a lost answer.
    slices.add(slice, pc).unwrap();
    assert!(slices.flush().await);

    let (_, prints) = call(&admin, Method::GET, "/prints", None).await;
    assert_eq!(prints.as_array().unwrap().len(), 1, "{prints}");
    assert_eq!(prints[0]["name"], json!("Dragon"));
    assert_eq!(prints[0]["awaiting_print"], json!(true));
    connector.shutdown.cancel();
}
