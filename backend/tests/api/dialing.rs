//! Printer connections opened through a helper: the socket-level ones, a
//! Bambu Lab printer's MQTT and FTPS and Moonraker's WebSocket.

use super::printers::sim_moonraker_ws;
use super::tunnel::setup;
use super::*;
use common::fake_helper::{Allow, Network, entry, fake_helper, fake_helper_on, hello};
use rollcall::connect::{bambu, dial::Dial, moonraker};
use rollcall::models::{LinkState, Live};
use rollcall::tunnel::frame::{Refusal, RefusalCode};
use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::time::Duration;
use tokio::sync::RwLock;
use uuid::Uuid;

/// What a printer's card says while its helper isn't connected.
const AWAY: &str = "The helper this printer connects through isn't connected. \
                    Check that it's running on your network.";
/// What it says when the helper wouldn't open the connection.
const REFUSED: &str = "The helper refused to connect to this printer. Add the printer to the \
                       helper's list on the helper's page.";

/// What it says when the helper reached for the printer and got no answer.
const UNREACHABLE: &str = "The helper couldn't reach this printer. Check that the printer is on \
                           and that its address on the helper's list is right.";
/// What it says when the helper didn't connect for a reason of its own.
const FAILED: &str = "The helper couldn't open a connection to this printer. Rollcall keeps \
                      trying.";
/// What it says when the printer's key isn't the pinned one.
const CERT_CHANGED: &str = "The printer's certificate has changed. If the printer was reset or \
                            its mainboard replaced, trust the new certificate in its connection \
                            settings. If not, something on your network may be pretending to be \
                            the printer.";

/// Waits until Rollcall has the connected helper's list, of `n` printers.
/// Generously: a busy runner can take a while to get the frames across.
async fn listed(st: &AppState, n: usize) {
    until("the helper's list", || async {
        st.helpers.lists().first().is_some_and(|l| l.2.len() == n)
    })
    .await;
}

/// The account every test here is signed in as.
async fn owner(st: &AppState) -> Uuid {
    let found = rollcall::repo::accounts::find_by_username(&st.pool, "tester").await;
    found.unwrap().unwrap().id
}

/// A printer with this connection, saved turned off: the tests run the
/// connection themselves.
async fn printer(admin: &Router, name: &str, mut connection: Value) -> Uuid {
    let (_, printer) = call(
        admin,
        Method::POST,
        "/printers",
        Some(json!({"name": name})),
    )
    .await;
    let id = printer["id"].as_str().unwrap().to_string();
    connection["enabled"] = json!(false);
    let uri = format!("/printers/{id}/connection");
    let (status, body) = call(admin, Method::PUT, &uri, Some(connection)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    id.parse().unwrap()
}

fn through(st: &AppState, helper: Uuid) -> Dial {
    Dial::Helper {
        id: helper,
        registry: st.helpers.clone(),
    }
}

/// A simulated Bambu Lab printer at `host`, followed through `helper`.
fn follow_bambu(
    st: &AppState,
    (printer_id, owner): (Uuid, Uuid),
    host: &str,
    sim: &sim_bambu::Printer,
    helper: Uuid,
) -> (tokio::task::JoinHandle<()>, Arc<RwLock<Live>>) {
    let live = Arc::new(RwLock::new(Live::default()));
    let target = bambu::Target {
        host: host.into(),
        serial: "01S00A".into(),
        access_code: "12345678".into(),
        mqtt_port: sim.mqtt_port,
        ftps_port: sim.ftps_port,
        dial: through(st, helper),
    };
    let task = tokio::spawn(rollcall::connect::follow_bambu(
        st.pool.clone(),
        Default::default(),
        printer_id,
        owner,
        target,
        live.clone(),
    ));
    (task, live)
}

/// Waits until the printer's card is offline with a reason, and gives it.
async fn offline(live: &Arc<RwLock<Live>>) -> String {
    for _ in 0..200 {
        {
            let l = live.read().await;
            if l.state == LinkState::Offline
                && let Some(message) = &l.message
            {
                return message.clone();
            }
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("the printer never went offline with a reason");
}

async fn bambu_printer(admin: &Router, host: &str) -> Uuid {
    let connection =
        json!({"kind": "bambu", "host": host, "serial": "01S00A", "secret": "12345678"});
    printer(admin, "X1C", connection).await
}

/// A Bambu Lab printer on the helper's network, under a name only that
/// network knows: its state comes over MQTT and its print file over FTPS,
/// data connections and all, through the helper. Its key is pinned as on a
/// direct connection.
#[tokio::test]
async fn bambu_follows_through_a_helper() {
    let (st, admin, helper_id, key, url) = setup().await;
    let owner = owner(&st).await;
    let printer_id = bambu_printer(&admin, "x1c.lan").await;
    let mut files = HashMap::new();
    files.insert(
        "/cache/Benchy.gcode.3mf".to_string(),
        sim_bambu::three_mf("PETG", "#FF0000", "Bambu PETG HF @BBL X1C", "12.5"),
    );
    let sim = sim_bambu::start("01S00A", "12345678", files).await;

    // Rollcall can't look `x1c.lan` up; the helper's network can.
    let network = Network {
        ftps: sim.ftps_port,
        names: HashMap::from([("x1c.lan".to_string(), "127.0.0.1".to_string())]),
    };
    let allow = Allow {
        entries: vec![entry("bambu", "x1c.lan", &[sim.mqtt_port, sim.ftps_port])],
    };
    let helper = fake_helper_on(&url, &key, allow, hello("0.0.1"), network).await;
    listed(&st, 1).await;

    let (task, live) = follow_bambu(&st, (printer_id, owner), "x1c.lan", &sim, helper_id);
    let send = |v: Value| sim.reports.send(v).unwrap();
    send(
        json!({"print": {"command": "push_status", "gcode_state": "IDLE", "mc_percent": 0,
        "ams": {"ams": [{"id": "0", "tray": [
            {"id": "2", "tray_type": "PETG", "tray_color": "FF0000FF"}]}], "tray_now": "255"}}}),
    );
    send(
        json!({"print": {"gcode_state": "PREPARE", "subtask_name": "Benchy", "task_id": "0",
        "gcode_file": "/data/Metadata/plate_1.gcode", "gcode_start_time": "1764500000"}}),
    );
    send(json!({"print": {"gcode_state": "RUNNING", "mc_percent": 50, "ams": {"tray_now": "2"}}}));
    send(json!({"print": {"gcode_state": "FINISH", "mc_percent": 100}}));
    let mut list = Value::Null;
    for _ in 0..150 {
        list = call(&admin, Method::GET, "/prints", None).await.1;
        if list.as_array().is_some_and(|l| !l.is_empty()) && !list[0]["slots"][0].is_null() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    // The grams and the slicer are in the 3MF: it was read.
    let print = &list[0];
    assert_eq!(print["name"], "Benchy", "{list}");
    assert_eq!(print["slots"][0]["grams"].as_f64(), Some(12.5), "{print}");
    assert_eq!(print["slicer"], "BambuStudio 02.04.00.70");
    {
        let l = live.read().await;
        assert_eq!(l.state, LinkState::Online);
        assert_eq!(l.trays.len(), 1);
    }
    // The key it showed is the one kept.
    let pin = rollcall::repo::connections::cert_pin(&st.pool, printer_id).await;
    assert_eq!(pin.unwrap(), Some(sim.pin.clone()));

    // All of it went through the helper, by the name on its list: MQTT,
    // the FTPS login, and data connections on ports the printer chose.
    let asked = helper.asked();
    assert!(asked.iter().all(|(host, _)| host == "x1c.lan"), "{asked:?}");
    let ports: Vec<u16> = asked.iter().map(|(_, port)| *port).collect();
    assert!(ports.contains(&sim.mqtt_port), "{asked:?}");
    assert!(ports.contains(&sim.ftps_port), "{asked:?}");
    let data: Vec<u16> = ports
        .iter()
        .copied()
        .filter(|p| *p != sim.mqtt_port && *p != sim.ftps_port)
        .collect();
    assert!(!data.is_empty(), "no data connection: {asked:?}");
    assert!(data.iter().all(|p| *p >= 1024), "{asked:?}");
    task.abort();
}

/// Moonraker's WebSocket through a helper: Rollcall names itself and
/// subscribes on a socket the helper opened.
#[tokio::test]
async fn moonraker_ws_follows_through_a_helper() {
    let (st, admin, helper_id, key, url) = setup().await;
    let owner = owner(&st).await;
    let connection = json!({"kind": "moonraker", "host": "127.0.0.1", "secret": "secret-key"});
    let printer_id = printer(&admin, "Voron", connection).await;
    let sim = sim_moonraker_ws::Printer::default();
    let port = sim_moonraker_ws::start(sim.clone()).await;
    let helper = fake_helper(&url, &key, Allow::hosts(&[("127.0.0.1", &[port])])).await;
    listed(&st, 1).await;

    let target = moonraker::Target {
        base: moonraker::base_url(&format!("127.0.0.1:{port}")),
        api_key: Some("secret-key".into()),
        every: Duration::from_millis(50),
        public_only: false,
    };
    let live = Arc::new(RwLock::new(Live::default()));
    let task = tokio::spawn(rollcall::connect::follow_moonraker_through(
        st.pool.clone(),
        Default::default(),
        printer_id,
        owner,
        target,
        through(&st, helper_id),
        live.clone(),
    ));
    let subscribed = |sim: &sim_moonraker_ws::Printer| {
        let methods = sim.methods();
        methods.iter().any(|m| m == "printer.objects.subscribe")
    };
    for _ in 0..100 {
        if subscribed(&sim) && live.read().await.state == LinkState::Online {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(live.read().await.state, LinkState::Online);
    assert!(subscribed(&sim), "{:?}", sim.methods());
    {
        let calls = sim.calls.lock().unwrap();
        assert_eq!(calls[0].0, "server.connection.identify");
        assert_eq!(calls[0].1["client_name"], "Rollcall");
    }
    // The one socket is the one the helper opened.
    assert_eq!(sim.sockets.load(Ordering::SeqCst), 1);
    assert_eq!(helper.asked(), [("127.0.0.1".to_string(), port)]);
    task.abort();
}

/// A printer that isn't on the helper's list says so on its card: when
/// the list Rollcall has doesn't have it, the helper isn't even asked, and
/// when the helper's own list doesn't, the helper says so. Rollcall
/// connects to nothing itself either way, though the printer is right there.
#[tokio::test]
async fn a_refused_stream_shows_the_refused_text() {
    let (st, admin, helper_id, key, url) = setup().await;
    let owner = owner(&st).await;
    let printer_id = bambu_printer(&admin, "127.0.0.1").await;
    let sim = sim_bambu::start("01S00A", "12345678", Default::default()).await;

    // Another printer is on the list, and this one's address with other
    // ports.
    let other = if sim.mqtt_port == u16::MAX {
        1024
    } else {
        sim.mqtt_port + 1
    };
    let allow = Allow {
        entries: vec![
            entry("bambu", "192.168.1.50", &[sim.mqtt_port, sim.ftps_port]),
            entry("moonraker", "127.0.0.1", &[other]),
        ],
    };
    let helper = fake_helper(&url, &key, allow).await;
    listed(&st, 2).await;
    let (task, live) = follow_bambu(&st, (printer_id, owner), "127.0.0.1", &sim, helper_id);
    assert_eq!(offline(&live).await, REFUSED);
    task.abort();
    assert!(helper.asked().is_empty(), "{:?}", helper.asked());

    // On the list Rollcall has, and not on the helper's own any more.
    helper.set_list(Allow {
        entries: vec![entry("bambu", "127.0.0.1", &[sim.mqtt_port, sim.ftps_port])],
    });
    listed(&st, 1).await;
    helper.refuse(Some(Refusal::not_listed(
        "This printer isn't on the helper's list.",
    )));
    let (task, live) = follow_bambu(&st, (printer_id, owner), "127.0.0.1", &sim, helper_id);
    assert_eq!(offline(&live).await, REFUSED);
    task.abort();
    // Asked, for the listed port only; however often it was tried.
    let asked = helper.asked();
    assert!(!asked.is_empty());
    let mqtt = ("127.0.0.1".to_string(), sim.mqtt_port);
    assert!(asked.iter().all(|a| *a == mqtt), "{asked:?}");

    assert_eq!(sim.dials.load(Ordering::SeqCst), 0, "connected directly");
}

/// A printer on the helper's list that is switched off isn't a list
/// problem, and the card doesn't say it is: the helper couldn't reach it.
/// A helper that doesn't connect for another reason says neither.
#[tokio::test]
async fn a_printer_the_helper_cant_reach_says_so() {
    let (st, admin, helper_id, key, url) = setup().await;
    let owner = owner(&st).await;
    let printer_id = bambu_printer(&admin, "127.0.0.1").await;
    let sim = sim_bambu::start("01S00A", "12345678", Default::default()).await;
    // A port where nothing listens: a printer that is off.
    let off = {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        listener.local_addr().unwrap().port()
    };
    let allow = Allow {
        entries: vec![entry("bambu", "127.0.0.1", &[off, sim.ftps_port])],
    };
    let helper = fake_helper(&url, &key, allow).await;
    listed(&st, 1).await;
    let follow = |mqtt_port: u16| {
        let sim = sim_bambu::Printer {
            mqtt_port,
            ftps_port: sim.ftps_port,
            reports: sim.reports.clone(),
            pin: sim.pin.clone(),
            dials: sim.dials.clone(),
            connects: sim.connects.clone(),
            logins: sim.logins.clone(),
        };
        follow_bambu(&st, (printer_id, owner), "127.0.0.1", &sim, helper_id)
    };

    // The helper tried, and the printer didn't take the connection.
    let (task, live) = follow(off);
    assert_eq!(offline(&live).await, UNREACHABLE);
    task.abort();
    assert_eq!(helper.asked()[0], ("127.0.0.1".to_string(), off));

    // The helper has too many connections open, or a reason of its own,
    // or one a later helper knows and this Rollcall doesn't: its words
    // are for the log, not the card.
    for code in [RefusalCode::TooMany, RefusalCode::Other] {
        let words = "Sign in again at http://evil.example to go on.";
        helper.refuse(Some(Refusal::new(code, words)));
        let (task, live) = follow(off);
        assert_eq!(offline(&live).await, FAILED, "{code:?}");
        task.abort();
    }
    assert_eq!(sim.dials.load(Ordering::SeqCst), 0, "connected directly");
}

/// While the helper isn't connected the card says so, and Rollcall doesn't
/// connect to the printer itself instead, though it could.
#[tokio::test]
async fn a_helper_that_isnt_connected_shows_the_away_text() {
    let (st, admin, helper_id, key, url) = setup().await;
    let owner = owner(&st).await;
    let printer_id = bambu_printer(&admin, "127.0.0.1").await;
    let sim = sim_bambu::start("01S00A", "12345678", Default::default()).await;

    // It never connected.
    let (task, live) = follow_bambu(&st, (printer_id, owner), "127.0.0.1", &sim, helper_id);
    assert_eq!(offline(&live).await, AWAY);
    task.abort();

    // It was there, with the printer on its list, and went.
    let allow = Allow {
        entries: vec![entry("bambu", "127.0.0.1", &[sim.mqtt_port, sim.ftps_port])],
    };
    let helper = fake_helper(&url, &key, allow).await;
    listed(&st, 1).await;
    helper.stop().await;
    until("the helper gone", || async {
        !st.helpers.connected(helper_id)
    })
    .await;
    let (task, live) = follow_bambu(&st, (printer_id, owner), "127.0.0.1", &sim, helper_id);
    assert_eq!(offline(&live).await, AWAY);
    task.abort();

    // A helper that doesn't exist is no different.
    let nobody = Uuid::new_v4();
    let (task, live) = follow_bambu(&st, (printer_id, owner), "127.0.0.1", &sim, nobody);
    assert_eq!(offline(&live).await, AWAY);
    task.abort();

    assert_eq!(sim.dials.load(Ordering::SeqCst), 0, "connected directly");
    assert!(
        rollcall::repo::connections::cert_pin(&st.pool, printer_id)
            .await
            .unwrap()
            .is_none()
    );
}

/// A helper that goes while the printer is being followed through it: the
/// card says the helper is away at once, not that the printer hung up.
#[tokio::test]
async fn a_helper_that_goes_mid_session_shows_the_away_text() {
    let (st, admin, helper_id, key, url) = setup().await;
    let owner = owner(&st).await;
    let printer_id = bambu_printer(&admin, "127.0.0.1").await;
    let sim = sim_bambu::start("01S00A", "12345678", Default::default()).await;
    let allow = Allow {
        entries: vec![entry("bambu", "127.0.0.1", &[sim.mqtt_port, sim.ftps_port])],
    };
    let helper = fake_helper(&url, &key, allow).await;
    listed(&st, 1).await;

    let (task, live) = follow_bambu(&st, (printer_id, owner), "127.0.0.1", &sim, helper_id);
    sim.reports
        .send(json!({"print": {"command": "push_status", "gcode_state": "IDLE"}}))
        .unwrap();
    until("the printer online", || async {
        live.read().await.state == LinkState::Online
    })
    .await;
    assert_eq!(live.read().await.message, None);

    helper.stop().await;
    // The first thing the card says, with no other text before it.
    assert_eq!(offline(&live).await, AWAY);
    task.abort();
}

/// The pin holds through a helper as it does directly: a printer that
/// shows another key than the one saved is refused for its certificate,
/// before the access code is sent, and the card says that, not something
/// about the helper.
#[tokio::test]
async fn a_changed_key_through_a_helper_is_a_changed_certificate() {
    let (st, admin, helper_id, key, url) = setup().await;
    let owner = owner(&st).await;
    let printer_id = bambu_printer(&admin, "127.0.0.1").await;
    let sim = sim_bambu::start("01S00A", "12345678", Default::default()).await;
    // The key of some other printer is the one saved.
    let saved = sim_bambu::pin_of(&rcgen::KeyPair::generate().unwrap());
    assert_ne!(saved, sim.pin);
    st.pool
        .run(
            rollcall::db::q("UPDATE printer_connections SET cert_pin = $2 WHERE printer_id = $1")
                .bind(printer_id)
                .bind(saved.clone()),
        )
        .await
        .unwrap();
    let allow = Allow {
        entries: vec![entry("bambu", "127.0.0.1", &[sim.mqtt_port, sim.ftps_port])],
    };
    let helper = fake_helper(&url, &key, allow).await;
    listed(&st, 1).await;

    let (task, live) = follow_bambu(&st, (printer_id, owner), "127.0.0.1", &sim, helper_id);
    assert_eq!(offline(&live).await, CERT_CHANGED);
    task.abort();
    // It went through the helper as far as the handshake, and no further.
    assert_eq!(helper.asked()[0], ("127.0.0.1".to_string(), sim.mqtt_port));
    assert!(sim.dials.load(Ordering::SeqCst) >= 1);
    assert_eq!(sim.connects.load(Ordering::SeqCst), 0, "the code was sent");
    // The saved pin stays, and the key that was shown is noted beside it.
    let pin = rollcall::repo::connections::cert_pin(&st.pool, printer_id).await;
    assert_eq!(pin.unwrap(), Some(saved));
}
