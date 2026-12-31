//! Printer connections opened through a connector: a Bambu Lab printer's MQTT
//! and FTPS, Moonraker's WebSocket, and the HTTP APIs of Moonraker,
//! OctoPrint and PrusaLink.

use super::printers::{sim_moonraker, sim_moonraker_ws, sim_octoprint, sim_prusalink};
use super::tunnel::setup;
use super::*;
use common::fake_connector::{
    Allow, FakeConnector, Network, closed_port, entry, fake_connector, fake_connector_on, hello,
};
use rollcall::connect::{bambu, dial::Dial, http, moonraker, octoprint, prusalink};
use rollcall::models::{LinkState, Live};
use rollcall::net::Reach;
use rollcall::tunnel::frame::{Refusal, RefusalCode};
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use tokio::sync::RwLock;
use uuid::Uuid;

/// What a printer's card says while its connector isn't connected.
const AWAY: &str = "The Rollcall Connector this printer connects through isn't connected. \
                    Check that it's running on your network.";
/// What it says when the connector wouldn't open the connection.
const REFUSED: &str = "The Rollcall Connector refused to connect to this printer. Add the \
                       printer to the Rollcall Connector's list on the Rollcall Connector's \
                       page.";

/// What it says when the connector reached for the printer and got no answer.
const UNREACHABLE: &str = "The Rollcall Connector couldn't reach this printer. Check that the \
                           printer is on and that its address on the Rollcall Connector's list \
                           is right.";
/// The same for a Bambu Lab printer, which refuses with LAN mode off.
const UNREACHABLE_BAMBU: &str = "The Rollcall Connector couldn't reach this printer. Check that \
                                 the printer is on, that LAN mode (or Developer Mode) is on, \
                                 and that its address on the Rollcall Connector's list is right.";
/// What it says when the connector has as many connections open as it may.
const FULL: &str = "The Rollcall Connector has too many printer connections open. Connect some \
                    of its printers through another Rollcall Connector.";
/// What it says when the connector didn't connect for a reason of its own.
const FAILED: &str = "The Rollcall Connector couldn't open a connection to this printer. \
                      Rollcall keeps trying.";
/// What it says when the printer's key isn't the pinned one.
const CERT_CHANGED: &str = "The printer's certificate has changed. If the printer was reset or \
                            its mainboard replaced, trust the new certificate in its connection \
                            settings. If not, something on your network may be pretending to be \
                            the printer.";

/// Waits until Rollcall has the connected connector's list, of `n` printers.
/// Generously: a busy runner can take a while to get the frames across.
async fn listed(st: &AppState, n: usize) {
    until("the Rollcall Connector's list", || async {
        st.connectors
            .lists()
            .first()
            .is_some_and(|l| l.2.len() == n)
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

fn through(st: &AppState, connector: Uuid) -> Dial {
    Dial::Connector {
        id: connector,
        registry: st.connectors.clone(),
    }
}

/// A simulated Bambu Lab printer at `host`, followed through `connector`.
fn follow_bambu(
    st: &AppState,
    (printer_id, owner): (Uuid, Uuid),
    host: &str,
    sim: &sim_bambu::Printer,
    connector: Uuid,
) -> (tokio::task::JoinHandle<()>, Arc<RwLock<Live>>) {
    let live = Arc::new(RwLock::new(Live::default()));
    let target = bambu::Target {
        host: host.into(),
        serial: "01S00A".into(),
        access_code: "12345678".into(),
        mqtt_port: sim.mqtt_port,
        ftps_port: sim.ftps_port,
        dial: through(st, connector),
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
    let connection = json!({"connector_id": null, "kind": "bambu", "host": host, "serial": "01S00A", "secret": "12345678"});
    printer(admin, "X1C", connection).await
}

/// A Bambu Lab printer on the connector's network, under a name only that
/// network knows: its state comes over MQTT and its print file over FTPS,
/// data connections and all, through the connector. Its key is pinned as on a
/// direct connection.
#[tokio::test]
async fn bambu_follows_through_a_connector() {
    let (st, admin, connector_id, key, url) = setup().await;
    let owner = owner(&st).await;
    let printer_id = bambu_printer(&admin, "x1c.lan").await;
    let mut files = HashMap::new();
    files.insert(
        "/cache/Benchy.gcode.3mf".to_string(),
        sim_bambu::three_mf("PETG", "#FF0000", "Bambu PETG HF @BBL X1C", "12.5"),
    );
    let sim = sim_bambu::start("01S00A", "12345678", files).await;

    // Rollcall can't look `x1c.lan` up; the connector's network can.
    let network = Network {
        ftps: sim.ftps_port,
        names: HashMap::from([("x1c.lan".to_string(), "127.0.0.1".to_string())]),
        ..Default::default()
    };
    let allow = Allow {
        entries: vec![entry("bambu", "x1c.lan", &[sim.mqtt_port, sim.ftps_port])],
    };
    let connector = fake_connector_on(&url, &key, allow, hello("0.0.1"), network).await;
    listed(&st, 1).await;

    let (task, live) = follow_bambu(&st, (printer_id, owner), "x1c.lan", &sim, connector_id);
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

    // All of it went through the connector, by the name on its list: MQTT,
    // the FTPS login, and data connections on ports the printer chose.
    let asked = connector.asked();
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

/// Moonraker through a connector, all of it: the one-time token is asked for
/// over HTTP, and Rollcall names itself and subscribes on a socket, each on
/// a connection the connector opened to a name only its network knows.
#[tokio::test]
async fn moonraker_ws_follows_through_a_connector() {
    let (st, admin, connector_id, key, url) = setup().await;
    let owner = owner(&st).await;
    let connection = json!({"connector_id": null, "kind": "moonraker", "host": "voron.lan", "secret": "secret-key"});
    let printer_id = printer(&admin, "Voron", connection).await;
    let sim = sim_moonraker_ws::Printer::default();
    let port = sim_moonraker_ws::start(sim.clone()).await;
    let connector = connector_at((&st, &url, &key), "moonraker", "voron.lan", &[port]).await;

    let target = moonraker::Target {
        base: moonraker::base_url(&format!("voron.lan:{port}")),
        api_key: Some("secret-key".into()),
        every: Duration::from_millis(50),
        dial: through(&st, connector_id),
    };
    let live = Arc::new(RwLock::new(Live::default()));
    let task = tokio::spawn(rollcall::connect::follow_moonraker(
        st.pool.clone(),
        Default::default(),
        printer_id,
        owner,
        target,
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
    // One socket, and it and every HTTP request went through the connector.
    assert_eq!(sim.sockets.load(Ordering::SeqCst), 1);
    let asked = connector.asked();
    let voron = ("voron.lan".to_string(), port);
    assert!(
        asked.len() > 2 && asked.iter().all(|a| *a == voron),
        "{asked:?}"
    );
    task.abort();
}

/// A printer that isn't on the connector's list says so on its card: when
/// the list Rollcall has doesn't have it, the connector isn't even asked, and
/// when the connector's own list doesn't, the connector says so. Rollcall
/// connects to nothing itself either way, though the printer is right there.
#[tokio::test]
async fn a_refused_stream_shows_the_refused_text() {
    let (st, admin, connector_id, key, url) = setup().await;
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
    let connector = fake_connector(&url, &key, allow).await;
    listed(&st, 2).await;
    let (task, live) = follow_bambu(&st, (printer_id, owner), "127.0.0.1", &sim, connector_id);
    assert_eq!(offline(&live).await, REFUSED);
    task.abort();
    assert!(connector.asked().is_empty(), "{:?}", connector.asked());

    // On the list Rollcall has, and not on the connector's own any more.
    connector.set_list(Allow {
        entries: vec![entry("bambu", "127.0.0.1", &[sim.mqtt_port, sim.ftps_port])],
    });
    listed(&st, 1).await;
    connector.refuse(Some(Refusal::not_listed(
        "This printer isn't on the Rollcall Connector's list.",
    )));
    let (task, live) = follow_bambu(&st, (printer_id, owner), "127.0.0.1", &sim, connector_id);
    assert_eq!(offline(&live).await, REFUSED);
    task.abort();
    // Asked, for the listed port only; however often it was tried.
    let asked = connector.asked();
    assert!(!asked.is_empty());
    let mqtt = ("127.0.0.1".to_string(), sim.mqtt_port);
    assert!(asked.iter().all(|a| *a == mqtt), "{asked:?}");

    assert_eq!(sim.dials.load(Ordering::SeqCst), 0, "connected directly");
}

/// A printer on the connector's list that is switched off isn't a list
/// problem, and the card doesn't say it is: the connector couldn't reach it.
/// A connector that doesn't connect for another reason says neither.
#[tokio::test]
async fn a_printer_the_connector_cant_reach_says_so() {
    let (st, admin, connector_id, key, url) = setup().await;
    let owner = owner(&st).await;
    let printer_id = bambu_printer(&admin, "127.0.0.1").await;
    let sim = sim_bambu::start("01S00A", "12345678", Default::default()).await;
    // A port where nothing listens: a printer that is off.
    let (_reserved, off) = closed_port();
    let allow = Allow {
        entries: vec![entry("bambu", "127.0.0.1", &[off, sim.ftps_port])],
    };
    let connector = fake_connector(&url, &key, allow).await;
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
        follow_bambu(&st, (printer_id, owner), "127.0.0.1", &sim, connector_id)
    };

    // The connector tried, and the printer didn't take the connection.
    let (task, live) = follow(off);
    assert_eq!(offline(&live).await, UNREACHABLE_BAMBU);
    task.abort();
    assert_eq!(connector.asked()[0], ("127.0.0.1".to_string(), off));

    // The connector has too many connections open, or a reason of its own,
    // or one a later connector knows and this Rollcall doesn't: its words
    // are for the log, not the card.
    for (code, text) in [(RefusalCode::TooMany, FULL), (RefusalCode::Other, FAILED)] {
        let words = "Sign in again at http://evil.example to go on.";
        connector.refuse(Some(Refusal::new(code, words)));
        let (task, live) = follow(off);
        assert_eq!(offline(&live).await, text, "{code:?}");
        task.abort();
    }
    assert_eq!(sim.dials.load(Ordering::SeqCst), 0, "connected directly");
}

/// While the connector isn't connected the card says so, and Rollcall doesn't
/// connect to the printer itself instead, though it could.
#[tokio::test]
async fn a_connector_that_isnt_connected_shows_the_away_text() {
    let (st, admin, connector_id, key, url) = setup().await;
    let owner = owner(&st).await;
    let printer_id = bambu_printer(&admin, "127.0.0.1").await;
    let sim = sim_bambu::start("01S00A", "12345678", Default::default()).await;

    // It never connected.
    let (task, live) = follow_bambu(&st, (printer_id, owner), "127.0.0.1", &sim, connector_id);
    assert_eq!(offline(&live).await, AWAY);
    task.abort();

    // It was there, with the printer on its list, and went.
    let allow = Allow {
        entries: vec![entry("bambu", "127.0.0.1", &[sim.mqtt_port, sim.ftps_port])],
    };
    let connector = fake_connector(&url, &key, allow).await;
    listed(&st, 1).await;
    connector.stop().await;
    until("the Rollcall Connector gone", || async {
        !st.connectors.connected(connector_id)
    })
    .await;
    let (task, live) = follow_bambu(&st, (printer_id, owner), "127.0.0.1", &sim, connector_id);
    assert_eq!(offline(&live).await, AWAY);
    task.abort();

    // A connector that doesn't exist is no different.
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

/// A connector that goes while the printer is being followed through it: the
/// card says the connector is away at once, not that the printer hung up.
#[tokio::test]
async fn a_connector_that_goes_mid_session_shows_the_away_text() {
    let (st, admin, connector_id, key, url) = setup().await;
    let owner = owner(&st).await;
    let printer_id = bambu_printer(&admin, "127.0.0.1").await;
    let sim = sim_bambu::start("01S00A", "12345678", Default::default()).await;
    let allow = Allow {
        entries: vec![entry("bambu", "127.0.0.1", &[sim.mqtt_port, sim.ftps_port])],
    };
    let connector = fake_connector(&url, &key, allow).await;
    listed(&st, 1).await;

    let (task, live) = follow_bambu(&st, (printer_id, owner), "127.0.0.1", &sim, connector_id);
    sim.reports
        .send(json!({"print": {"command": "push_status", "gcode_state": "IDLE"}}))
        .unwrap();
    until("the printer online", || async {
        live.read().await.state == LinkState::Online
    })
    .await;
    assert_eq!(live.read().await.message, None);

    connector.stop().await;
    // The first thing the card says, with no other text before it.
    assert_eq!(offline(&live).await, AWAY);
    task.abort();
}

/// The pin holds through a connector as it does directly: a printer that
/// shows another key than the one saved is refused for its certificate,
/// before the access code is sent, and the card says that, not something
/// about the connector.
#[tokio::test]
async fn a_changed_key_through_a_connector_is_a_changed_certificate() {
    let (st, admin, connector_id, key, url) = setup().await;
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
    let connector = fake_connector(&url, &key, allow).await;
    listed(&st, 1).await;

    let (task, live) = follow_bambu(&st, (printer_id, owner), "127.0.0.1", &sim, connector_id);
    assert_eq!(offline(&live).await, CERT_CHANGED);
    task.abort();
    // It went through the connector as far as the handshake, and no further.
    assert_eq!(
        connector.asked()[0],
        ("127.0.0.1".to_string(), sim.mqtt_port)
    );
    assert!(sim.dials.load(Ordering::SeqCst) >= 1);
    assert_eq!(sim.connects.load(Ordering::SeqCst), 0, "the code was sent");
    // The saved pin stays, and the key that was shown is noted beside it.
    let pin = rollcall::repo::connections::cert_pin(&st.pool, printer_id).await;
    assert_eq!(pin.unwrap(), Some(saved));
}

/// A fake connector whose network knows `name` as this machine, with
/// `name` and `ports` on its list as a printer of `kind`. Rollcall itself
/// can't look `name` up: what answers came through the connector.
async fn connector_at(
    (st, url, key): (&AppState, &str, &str),
    kind: &str,
    name: &str,
    ports: &[u16],
) -> FakeConnector {
    let network = Network {
        names: HashMap::from([(name.to_string(), "127.0.0.1".to_string())]),
        ..Default::default()
    };
    let allow = Allow {
        entries: vec![entry(kind, name, ports)],
    };
    let connector = fake_connector_on(url, key, allow, hello("0.0.1"), network).await;
    listed(st, 1).await;
    connector
}

/// Waits until the printer's card is online.
async fn online(live: &Arc<RwLock<Live>>) {
    until("the printer online", || async {
        live.read().await.state == LinkState::Online
    })
    .await;
}

/// Moonraker's HTTP API through a connector: the status, a request with a
/// query, a file read as it downloads, and the answers a printer gives to
/// a wrong key or for a file it doesn't have. Then the printer is followed
/// with every request made through the connector.
#[tokio::test]
async fn moonraker_http_through_a_connector() {
    let (st, admin, connector_id, key, url) = setup().await;
    let owner = owner(&st).await;
    let connection = json!({"connector_id": null, "kind": "moonraker", "host": "voron.lan", "secret": "secret-key"});
    let printer_id = printer(&admin, "Voron", connection).await;
    let sim = sim_moonraker::Printer::default();
    *sim.state.lock().unwrap() = "standby".into();
    sim.jobs.lock().unwrap().push(json!({
        "job_id": "000001", "filename": "Old.gcode", "exists": true, "status": "completed",
        "filament_used": 100.0, "metadata": {"filament_weights": [50.0]}}));
    *sim.gcode.lock().unwrap() = "; generated by PrusaSlicer 2.8.1 on 2026-11-30\n\
        G1 X1\n; filament used [g] = 8.00\n; prusaslicer_config = begin\n\
        ; filament_type = PETG\n; prusaslicer_config = end\n"
        .into();
    let port = sim_moonraker::start(sim.clone()).await;
    let connector = connector_at((&st, &url, &key), "moonraker", "voron.lan", &[port]).await;
    let target = |key: &str| moonraker::Target {
        base: moonraker::base_url(&format!("voron.lan:{port}")),
        api_key: Some(key.into()),
        every: Duration::from_millis(50),
        dial: through(&st, connector_id),
    };

    let client = moonraker::Client::new(target("secret-key"));
    assert_eq!(client.status().await.unwrap().state, "standby");
    assert_eq!(client.klipper().await.unwrap().tools, 2);
    let history = client.history(5).await.unwrap();
    assert_eq!(history.len(), 1, "{history:?}");
    // A path with a space in it, and a body read as it comes.
    let sliced = client
        .download("parts/Clip 2.gcode")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(sliced.slots[0].grams.to_string(), "8.00");
    // What the printer answers is what Rollcall sees.
    let missing = client.download("nope.gcode").await;
    assert!(
        matches!(missing, Err(moonraker::Error::Missing)),
        "{missing:?}"
    );
    let wrong = moonraker::Client::new(target("nope")).status().await;
    assert!(matches!(wrong, Err(moonraker::Error::Denied)), "{wrong:?}");

    let live = Arc::new(RwLock::new(Live::default()));
    let task = tokio::spawn(rollcall::connect::follow_moonraker(
        st.pool.clone(),
        Default::default(),
        printer_id,
        owner,
        target("secret-key"),
        live.clone(),
    ));
    online(&live).await;
    let before = *sim.queries.lock().unwrap();
    until("the printer asked again", || async {
        *sim.queries.lock().unwrap() > before + 2
    })
    .await;
    task.abort();
    let asked = connector.asked();
    let voron = ("voron.lan".to_string(), port);
    assert!(
        asked.len() > 6 && asked.iter().all(|a| *a == voron),
        "{asked:?}"
    );
}

/// OctoPrint through a connector.
#[tokio::test]
async fn octoprint_through_a_connector() {
    let (st, admin, connector_id, key, url) = setup().await;
    let owner = owner(&st).await;
    let connection = json!({"connector_id": null, "kind": "octoprint", "host": "octopi.lan", "secret": "octo-key"});
    let printer_id = printer(&admin, "Ender", connection).await;
    let sim = sim_octoprint::Printer::default();
    *sim.connected.lock().unwrap() = true;
    *sim.job.lock().unwrap() = sim_octoprint::job("Operational", None, None, Value::Null);
    let port = sim_octoprint::start(sim.clone()).await;
    let connector = connector_at((&st, &url, &key), "octoprint", "octopi.lan", &[port]).await;
    let target = |key: &str| octoprint::Target {
        base: http::base_url(&format!("octopi.lan:{port}"), None),
        api_key: key.into(),
        every: Duration::from_millis(40),
        dial: through(&st, connector_id),
    };

    let client = octoprint::Client::new(target("octo-key"));
    assert_eq!(client.job().await.unwrap().state, "Operational");
    assert_eq!(client.tools().await.unwrap(), 2);
    let state = client.printer().await.unwrap().state;
    assert_eq!(state.as_deref(), Some("Operational"));
    // A 409 is an answer, not an error, through a connector too.
    *sim.connected.lock().unwrap() = false;
    assert_eq!(client.printer().await.unwrap().state, None);
    *sim.connected.lock().unwrap() = true;
    let wrong = octoprint::Client::new(target("nope")).job().await;
    assert!(matches!(wrong, Err(http::Error::Denied)), "{wrong:?}");

    let live = Arc::new(RwLock::new(Live::default()));
    let task = tokio::spawn(rollcall::connect::follow_octoprint(
        st.pool.clone(),
        Default::default(),
        printer_id,
        owner,
        target("octo-key"),
        live.clone(),
    ));
    online(&live).await;
    assert_eq!(live.read().await.trays.len(), 2);
    task.abort();
    let asked = connector.asked();
    let octopi = ("octopi.lan".to_string(), port);
    assert!(
        asked.len() > 5 && asked.iter().all(|a| *a == octopi),
        "{asked:?}"
    );
}

/// PrusaLink through a connector: the printer asks for a Digest sign-in, and
/// Rollcall answers it on the next request, each on a connection of its
/// own through the connector.
#[tokio::test]
async fn prusalink_digest_through_a_connector() {
    let (st, admin, connector_id, key, url) = setup().await;
    let owner = owner(&st).await;
    let connection = json!({"connector_id": null, "kind": "prusalink", "host": "mk4.lan", "username": "maker",
        "secret": "pw"});
    let printer_id = printer(&admin, "MK4S", connection).await;
    let sim = sim_prusalink::Printer::default();
    *sim.state.lock().unwrap() = "IDLE".into();
    *sim.file.lock().unwrap() = sim_prusalink::bgcode("9.50");
    let port = sim_prusalink::start(sim.clone()).await;
    let connector = connector_at((&st, &url, &key), "prusalink", "mk4.lan", &[port]).await;
    let target = |pass: &str| prusalink::Target {
        base: http::base_url(&format!("mk4.lan:{port}"), None),
        username: Some("maker".into()),
        secret: Some(pass.into()),
        every: Duration::from_millis(50),
        dial: through(&st, connector_id),
    };

    let client = prusalink::Client::new(target("pw"));
    // Asked twice: once to be told how to sign in, once signed in.
    assert_eq!(client.status().await.unwrap().state, "IDLE");
    assert_eq!(connector.asked().len(), 2);
    // The sign-in is kept for the next request.
    assert_eq!(client.tools().await.unwrap(), 1);
    assert_eq!(connector.asked().len(), 3);
    // A 204 is an answer with nothing in it.
    assert!(client.job().await.unwrap().is_none());
    // A binary file, read as far as its metadata.
    let sliced = client.download("/usb/HOOK~1.BGC").await.unwrap().unwrap();
    assert_eq!(sliced.slots[0].grams.to_string(), "9.50");
    let wrong = prusalink::Client::new(target("nope")).status().await;
    assert!(matches!(wrong, Err(http::Error::Denied)), "{wrong:?}");

    let live = Arc::new(RwLock::new(Live::default()));
    let task = tokio::spawn(rollcall::connect::follow_prusalink(
        st.pool.clone(),
        Default::default(),
        printer_id,
        owner,
        target("pw"),
        live.clone(),
    ));
    online(&live).await;
    task.abort();
    let asked = connector.asked();
    let mk4 = ("mk4.lan".to_string(), port);
    assert!(asked.iter().all(|a| *a == mk4), "{asked:?}");
}

/// Something that answers every request with a redirect to `to`, and
/// counts the requests it got.
async fn redirecting(to: String) -> (u16, Arc<AtomicUsize>) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let hits = Arc::new(AtomicUsize::new(0));
    let counted = hits.clone();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let (to, counted) = (to.clone(), counted.clone());
            tokio::spawn(async move {
                let mut head = Vec::new();
                let mut byte = [0u8; 1];
                while !head.ends_with(b"\r\n\r\n") {
                    if stream.read_exact(&mut byte).await.is_err() {
                        return;
                    }
                    head.push(byte[0]);
                }
                counted.fetch_add(1, Ordering::SeqCst);
                let answer = format!(
                    "HTTP/1.1 302 Found\r\nLocation: {to}\r\nContent-Length: 0\r\n\
                     Connection: close\r\n\r\n"
                );
                let _ = stream.write_all(answer.as_bytes()).await;
            });
        }
    });
    (port, hits)
}

/// A printer that answers with a redirect is not followed there through a
/// connector, though the connector would connect to where it points: Rollcall
/// asks only for the address the person saved. Directly, an admin's
/// connection follows it to another port of the same host, key and all,
/// which is how this test knows the redirect works.
#[tokio::test]
async fn a_redirect_through_a_connector_is_not_followed() {
    let (st, _admin, connector_id, key, url) = setup().await;
    let sim = sim_octoprint::Printer::default();
    *sim.job.lock().unwrap() = sim_octoprint::job("Operational", None, None, Value::Null);
    let real = sim_octoprint::start(sim.clone()).await;
    let (front, hits) = redirecting(format!("http://127.0.0.1:{real}/api/job")).await;
    // Both are on the connector's list.
    let allow = Allow::hosts(&[("127.0.0.1", &[front, real])]);
    let connector = fake_connector(&url, &key, allow).await;
    listed(&st, 1).await;
    let target = |dial: Dial| octoprint::Target {
        base: http::base_url(&format!("127.0.0.1:{front}"), None),
        api_key: "octo-key".into(),
        every: Duration::from_millis(40),
        dial,
    };

    let direct = octoprint::Client::new(target(Reach::Anywhere.into()));
    assert_eq!(direct.job().await.unwrap().state, "Operational");
    assert_eq!(hits.load(Ordering::SeqCst), 1);

    let client = octoprint::Client::new(target(through(&st, connector_id)));
    let text = match client.job().await {
        Err(http::Error::Other(text)) => text,
        other => panic!("{other:?}"),
    };
    assert!(
        text.contains("through a Rollcall Connector Rollcall follows none"),
        "{text}"
    );
    assert_eq!(hits.load(Ordering::SeqCst), 2);
    assert_eq!(connector.asked(), [("127.0.0.1".to_string(), front)]);
}

/// A print file's address comes from the printer. One that points at
/// another host or port is not asked for, through a connector (though that
/// address is on the connector's list too) or directly: the printer's key or
/// password goes to the printer only.
#[tokio::test]
async fn a_printers_link_elsewhere_is_not_asked() {
    let (st, _admin, connector_id, key, url) = setup().await;
    let sim = sim_prusalink::Printer::default();
    *sim.state.lock().unwrap() = "IDLE".into();
    *sim.file.lock().unwrap() = sim_prusalink::bgcode("9.50");
    let port = sim_prusalink::start(sim.clone()).await;
    let (other, reached) = redirecting("http://127.0.0.1:9/".into()).await;
    let network = Network {
        names: HashMap::from([
            ("mk4.lan".to_string(), "127.0.0.1".to_string()),
            ("other.lan".to_string(), "127.0.0.1".to_string()),
        ]),
        ..Default::default()
    };
    let allow = Allow {
        entries: vec![
            entry("prusalink", "mk4.lan", &[port, other]),
            entry("moonraker", "other.lan", &[other, 80]),
        ],
    };
    let connector = fake_connector_on(&url, &key, allow, hello("0.0.1"), network).await;
    listed(&st, 2).await;
    let target = |host: &str, dial: Dial| prusalink::Target {
        base: http::base_url(&format!("{host}:{port}"), None),
        username: Some("maker".into()),
        secret: Some("pw".into()),
        every: Duration::from_millis(50),
        dial,
    };
    let links = [
        format!("@other.lan:{other}/usb/HOOK~1.BGC"),
        "@other.lan/usb/HOOK~1.BGC".to_string(),
        format!("@127.0.0.1:{other}/usb/HOOK~1.BGC"),
        format!(":{other}/usb/HOOK~1.BGC"),
        format!("http://other.lan:{other}/usb/HOOK~1.BGC"),
        format!("//other.lan:{other}/usb/HOOK~1.BGC"),
    ];
    let clients = [
        prusalink::Client::new(target("mk4.lan", through(&st, connector_id))),
        prusalink::Client::new(target("127.0.0.1", Reach::Anywhere.into())),
    ];
    for client in &clients {
        // Signed in, so there is a sign-in to send.
        assert_eq!(client.status().await.unwrap().state, "IDLE");
        let asked = connector.asked();
        for link in &links {
            let answer = client.download(link).await;
            match link.strip_prefix("//") {
                // A path on the printer, which has no such file.
                Some(_) => assert!(matches!(answer, Err(http::Error::Missing)), "{answer:?}"),
                None => assert!(matches!(answer, Err(http::Error::Other(_))), "{answer:?}"),
            }
        }
        // The printer's own file still comes.
        let sliced = client.download("/usb/HOOK~1.BGC").await.unwrap().unwrap();
        assert_eq!(sliced.slots[0].grams.to_string(), "9.50");
        let mk4 = ("mk4.lan".to_string(), port);
        let new: Vec<_> = connector.asked().into_iter().skip(asked.len()).collect();
        assert!(new.iter().all(|a| *a == mk4), "{new:?}");
    }
    assert_eq!(reached.load(Ordering::SeqCst), 0, "asked somewhere else");
}

/// A connector's own words for refusing never get to the person: not when a
/// print's file can't be fetched either, where the error's text goes on
/// the printer's card.
#[tokio::test]
async fn a_connectors_words_never_show() {
    let (st, _admin, connector_id, key, url) = setup().await;
    let sim = sim_prusalink::Printer::default();
    let port = sim_prusalink::start(sim.clone()).await;
    let connector = connector_at((&st, &url, &key), "prusalink", "mk4.lan", &[port]).await;
    let dial = through(&st, connector_id);
    let words = "Sign in again at http://evil.example to go on.";
    for (code, text) in [
        (RefusalCode::NotListed, REFUSED),
        (RefusalCode::Unreachable, UNREACHABLE),
        (RefusalCode::TooMany, FULL),
        (RefusalCode::Other, FAILED),
    ] {
        connector.refuse(Some(Refusal::new(code, words)));
        let klipper = moonraker::Client::new(moonraker::Target {
            base: moonraker::base_url(&format!("mk4.lan:{port}")),
            api_key: None,
            every: Duration::from_millis(50),
            dial: dial.clone(),
        });
        let prusa = prusalink::Client::new(prusalink::Target {
            base: http::base_url(&format!("mk4.lan:{port}"), None),
            username: None,
            secret: Some("a-key".into()),
            every: Duration::from_millis(50),
            dial: dial.clone(),
        });
        let errors = [
            klipper.download("parts/Clip 2.gcode").await.unwrap_err(),
            klipper.status().await.unwrap_err(),
            prusa.download("/usb/HOOK~1.BGC").await.unwrap_err(),
            prusa.status().await.unwrap_err(),
        ];
        for e in errors {
            // As the followers put it on the card when a download fails.
            let card = format!("Couldn't download \"Clip\" to read its filament: {e}");
            assert_eq!(e.to_string(), text, "{code:?}");
            for made in [card, format!("{e:?}")] {
                assert!(
                    !made.contains("evil") && !made.contains("Sign in"),
                    "{made}"
                );
            }
        }
    }
    assert!(!connector.asked().is_empty());
}

/// Something that takes connections and never answers.
async fn silent() -> u16 {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        let mut held = Vec::new();
        while let Ok((stream, _)) = listener.accept().await {
            held.push(stream);
        }
    });
    port
}

/// Each request's connection through the connector is closed with it: when
/// its answer is read, when the answer is dropped unread, and when the
/// request is given up before any answer. A Digest sign-in's two requests
/// are never open together.
#[tokio::test]
async fn a_requests_connection_closes_with_it() {
    let (st, _admin, connector_id, key, url) = setup().await;
    let sim = sim_prusalink::Printer::default();
    *sim.state.lock().unwrap() = "IDLE".into();
    // A file far bigger than a stream's window: most of it is never sent.
    let mut file = sim_prusalink::bgcode("9.50");
    file.extend(vec![b'G'; 4 * 1024 * 1024]);
    *sim.file.lock().unwrap() = file;
    let port = sim_prusalink::start(sim.clone()).await;
    let quiet = silent().await;
    let connector = connector_at((&st, &url, &key), "prusalink", "mk4.lan", &[port, quiet]).await;
    let target = |port: u16| prusalink::Target {
        base: http::base_url(&format!("mk4.lan:{port}"), None),
        username: Some("maker".into()),
        secret: Some("pw".into()),
        every: Duration::from_millis(50),
        dial: through(&st, connector_id),
    };
    let closed = || async {
        until("the Rollcall Connector's connections closed", || async {
            connector.open() == 0
        })
        .await;
    };

    // Read to its end, after a sign-in of two requests.
    let client = prusalink::Client::new(target(port));
    // The printer's first answer, a long page about signing in, is let go
    // before the second request is made.
    assert_eq!(client.status().await.unwrap().state, "IDLE");
    assert_eq!(connector.asked().len(), 2);
    assert_eq!(
        connector.most_open(),
        1,
        "two connections were open at once"
    );
    closed().await;

    // Left where the metadata ended, with megabytes still to come.
    assert!(client.download("/usb/HOOK~1.BGC").await.unwrap().is_some());
    closed().await;

    // Given up while the printer says nothing.
    let stuck = prusalink::Client::new(target(quiet));
    let waited = tokio::time::timeout(Duration::from_millis(300), stuck.status()).await;
    assert!(waited.is_err(), "{waited:?}");
    assert_eq!(connector.asked().last().unwrap().1, quiet);
    closed().await;
    assert_eq!(connector.most_open(), 1);
}

/// The connector's texts on the card of a printer that is asked over HTTP:
/// away, not on the list, and a printer the connector can't reach. Rollcall
/// connects to nothing itself, though the printer is right there.
#[tokio::test]
async fn an_http_printer_shows_the_connector_texts() {
    let (st, admin, connector_id, key, url) = setup().await;
    let owner = owner(&st).await;
    let (front, hits) = redirecting("http://127.0.0.1:9/".into()).await;
    let mut ids = Vec::new();
    for (kind, name) in [
        ("moonraker", "Voron"),
        ("octoprint", "Ender"),
        ("prusalink", "MK4S"),
    ] {
        let connection =
            json!({"connector_id": null, "kind": kind, "host": "127.0.0.1", "secret": "a-key"});
        ids.push(printer(&admin, name, connection).await);
    }
    // Follows each kind of printer at `port` through the connector, and gives
    // what each card says once it is offline.
    let cards = |port: u16| {
        let (st, ids) = (st.clone(), ids.clone());
        async move {
            let dial = through(&st, connector_id);
            let every = Duration::from_millis(50);
            let base = format!("http://127.0.0.1:{port}");
            let lives: Vec<_> = (0..3)
                .map(|_| Arc::new(RwLock::new(Live::default())))
                .collect();
            let pool = st.pool.clone();
            let tasks = [
                tokio::spawn(rollcall::connect::follow_moonraker(
                    pool.clone(),
                    Default::default(),
                    ids[0],
                    owner,
                    moonraker::Target {
                        base: base.clone(),
                        api_key: Some("a-key".into()),
                        every,
                        dial: dial.clone(),
                    },
                    lives[0].clone(),
                )),
                tokio::spawn(rollcall::connect::follow_octoprint(
                    pool.clone(),
                    Default::default(),
                    ids[1],
                    owner,
                    octoprint::Target {
                        base: base.clone(),
                        api_key: "a-key".into(),
                        every,
                        dial: dial.clone(),
                    },
                    lives[1].clone(),
                )),
                tokio::spawn(rollcall::connect::follow_prusalink(
                    pool.clone(),
                    Default::default(),
                    ids[2],
                    owner,
                    prusalink::Target {
                        base,
                        username: None,
                        secret: Some("a-key".into()),
                        every,
                        dial,
                    },
                    lives[2].clone(),
                )),
            ];
            let mut said = Vec::new();
            for live in &lives {
                said.push(offline(live).await);
            }
            for task in tasks {
                task.abort();
            }
            said
        }
    };

    // The connector never connected.
    assert_eq!(cards(front).await, [AWAY; 3]);

    // Connected, with the printer's address on its list under another port.
    let (_reserved, off) = closed_port();
    let connector = fake_connector(&url, &key, Allow::hosts(&[("127.0.0.1", &[off])])).await;
    listed(&st, 1).await;
    assert_eq!(cards(front).await, [REFUSED; 3]);
    assert!(connector.asked().is_empty(), "{:?}", connector.asked());

    // On the list, and nothing listens there: the printer is off.
    assert_eq!(cards(off).await, [UNREACHABLE; 3]);
    assert!(!connector.asked().is_empty());

    // A reason of the connector's own stays in the log.
    let words = "Sign in again at http://evil.example to go on.";
    connector.refuse(Some(Refusal::new(RefusalCode::Other, words)));
    assert_eq!(cards(off).await, [FAILED; 3]);

    // Gone again.
    connector.stop().await;
    until("the Rollcall Connector gone", || async {
        !st.connectors.connected(connector_id)
    })
    .await;
    assert_eq!(cards(front).await, [AWAY; 3]);

    assert_eq!(hits.load(Ordering::SeqCst), 0, "connected directly");
}
