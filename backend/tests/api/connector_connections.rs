//! A printer's connection that names the connector it goes through: who may
//! save one, what is checked about it, and how it follows its connector as
//! that comes and goes.

use super::printers::sim_moonraker_ws;
use super::tunnel::setup;
use super::*;
use common::fake_connector::{Allow, FakeConnector, Network, entry, fake_connector_on, hello};
use rollcall::db::q;
use rollcall::models::{LinkState, Live, Role};
use rollcall::repo::{accounts, connections};
use rollcall::tunnel::frame::RefusalCode;
use rollcall::tunnel::mux::OpenError;
use std::collections::HashMap;
use std::time::Duration;
use uuid::Uuid;

/// What a printer's card says while its connector isn't connected.
const AWAY: &str = "The Rollcall Connector this printer connects through isn't connected. \
                    Check that it's running on your network.";
/// What it says when it isn't on its connector's list.
const REFUSED: &str = "The Rollcall Connector refused to connect to this printer. Add the \
                       printer to the Rollcall Connector's list on the Rollcall Connector's \
                       page.";
/// What a member is told while only admins may use a connector.
const ADMINS_ONLY: &str = "Only an admin can connect printers through a Rollcall Connector \
                           while local network addresses are off for everyone else.";
/// What saving says of a connector that isn't there, or isn't paired yet.
const NO_CONNECTOR: &str =
    "That Rollcall Connector isn't in Rollcall. Choose another one for this printer.";
/// What saving says when it isn't said how the printer is reached.
const NO_WAY: &str = "Choose a Rollcall Connector, or none.";

const PIN: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

/// How long something that needs no retry timer may take: less than the
/// shortest wait before a lost connection is tried again (four seconds).
const NO_TIMER: Duration = Duration::from_secs(3);

async fn new_printer(app: &Router, name: &str) -> Uuid {
    let (status, printer) = call(app, Method::POST, "/printers", Some(json!({"name": name}))).await;
    assert_eq!(status, StatusCode::CREATED, "{printer}");
    printer["id"].as_str().unwrap().parse().unwrap()
}

async fn save(app: &Router, printer: Uuid, body: Value) -> (StatusCode, Value) {
    let uri = format!("/printers/{printer}/connection");
    call(app, Method::PUT, &uri, Some(body)).await
}

/// An account with this role, signed in through a token of its own, in
/// the same Rollcall as everyone else in the test.
async fn as_role(st: &AppState, username: &str, role: Role) -> (Router, Uuid) {
    let (app, id) = as_user_in(st.clone(), username).await;
    let id: Uuid = id.parse().unwrap();
    if role != Role::Member {
        st.pool
            .run(
                q("UPDATE users SET role = $2 WHERE id = $1")
                    .bind(id)
                    .bind(role),
            )
            .await
            .unwrap();
    }
    (app, id)
}

/// A Klipper printer through `connector`, turned off: nothing follows it.
fn klipper(connector: Uuid) -> Value {
    json!({"kind": "moonraker", "host": "192.168.1.9", "connector_id": connector, "enabled": false})
}

/// The printer's card, once it is offline with a reason.
async fn offline(st: &AppState, printer: Uuid) -> String {
    let mut live = Live::default();
    for _ in 0..400 {
        live = st.printers.live(printer).await;
        if live.state == LinkState::Offline
            && let Some(message) = live.message
        {
            return message;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("the printer never went offline with a reason: {live:?}");
}

/// Waits until the printer is online, for at most `within`.
async fn online_within(st: &AppState, printer: Uuid, within: Duration, when: &str) {
    let online = async {
        while st.printers.live(printer).await.state != LinkState::Online {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    if tokio::time::timeout(within, online).await.is_err() {
        let live = st.printers.live(printer).await;
        panic!("{when}: the printer wasn't online within {within:?}: {live:?}");
    }
}

/// A fake connector on a network where `name` is this machine, with `name`
/// and these ports on its list as a Klipper printer.
async fn connector_at(
    st: &AppState,
    url: &str,
    key: &str,
    name: &str,
    ports: &[u16],
) -> FakeConnector {
    let network = Network {
        names: HashMap::from([(name.to_string(), "127.0.0.1".to_string())]),
        ..Default::default()
    };
    let allow = Allow {
        entries: vec![entry("moonraker", name, ports)],
    };
    let connector = fake_connector_on(url, key, allow, hello("0.0.1"), network).await;
    until("the Rollcall Connector's list", || async {
        st.connectors
            .lists()
            .first()
            .is_some_and(|l| l.2.len() == 1)
    })
    .await;
    connector
}

/// Whether anything connects to `listener` in the next moment.
async fn nothing_came(listener: &tokio::net::TcpListener) -> bool {
    tokio::time::timeout(Duration::from_millis(300), listener.accept())
        .await
        .is_err()
}

/// A connector reaches local network addresses, so while an admin has those
/// off for everyone else, only an admin connects a printer through one.
#[tokio::test]
async fn a_member_cannot_use_a_connector_while_local_addresses_are_off() {
    let (st, admin, connector, _, _) = setup().await;
    accounts::set_local_network_for_all(&st.pool, false)
        .await
        .unwrap();
    let (mel, _) = as_role(&st, "mel", Role::Member).await;
    let printer = new_printer(&mel, "Voron").await;

    let (status, body) = save(&mel, printer, klipper(connector)).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["error"]["message"], ADMINS_ONLY);
    let saved = connections::get(&st.pool, printer).await.unwrap();
    assert!(saved.is_none(), "{saved:?}");

    // An admin may, for a printer of its own.
    let own = new_printer(&admin, "X1C").await;
    let (status, body) = save(&admin, own, klipper(connector)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["connector"]["id"], json!(connector.to_string()));
    assert_eq!(body["connector"]["name"], "Workshop");
}

#[tokio::test]
async fn a_member_can_when_on() {
    let (st, _admin, connector, _, _) = setup().await;
    accounts::set_local_network_for_all(&st.pool, true)
        .await
        .unwrap();
    let (mel, _) = as_role(&st, "mel", Role::Member).await;
    let printer = new_printer(&mel, "Voron").await;

    let (status, body) = save(&mel, printer, klipper(connector)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        body["connector"],
        json!({"id": connector.to_string(), "name": "Workshop"})
    );
    let saved = connections::get(&st.pool, printer).await.unwrap().unwrap();
    assert_eq!(saved.connector_id, Some(connector));
    // And the list says so too.
    let (_, list) = call(&mel, Method::GET, "/printer-connections", None).await;
    assert_eq!(list[0]["connector"]["name"], "Workshop", "{list}");
}

/// A view-only account connects no printer, through a connector either,
/// whatever the switch says.
#[tokio::test]
async fn a_viewer_never() {
    let (st, _admin, connector, _, _) = setup().await;
    accounts::set_local_network_for_all(&st.pool, true)
        .await
        .unwrap();
    // It had a printer before it became view-only.
    let (vic, _) = as_role(&st, "vic", Role::Member).await;
    let printer = new_printer(&vic, "Voron").await;
    st.pool
        .run(q("UPDATE users SET role = $1 WHERE username = 'vic'").bind(Role::Viewer))
        .await
        .unwrap();

    let (status, body) = save(&vic, printer, klipper(connector)).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    let saved = connections::get(&st.pool, printer).await.unwrap();
    assert!(saved.is_none(), "{saved:?}");
}

/// The address of a connection through a connector is on the connector's
/// network, not Rollcall's: it isn't held to what the account may connect
/// to from here, and nothing connects to it from here. Taking the connector
/// away again brings the check back.
#[tokio::test]
async fn a_connector_connection_skips_the_address_check() {
    let (st, _admin, connector, _, _) = setup().await;
    accounts::set_local_network_for_all(&st.pool, true)
        .await
        .unwrap();
    let (mel, _) = as_role(&st, "mel", Role::Member).await;
    let printer = new_printer(&mel, "Voron").await;
    // On the machine Rollcall runs on: a member may never connect there.
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let here = listener.local_addr().unwrap().to_string();

    let direct = json!({"connector_id": null, "kind": "moonraker", "host": here, "enabled": true});
    let (status, body) = save(&mel, printer, direct.clone()).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");

    let mut through = direct.clone();
    through["connector_id"] = json!(connector);
    let (status, body) = save(&mel, printer, through).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["connector"]["id"], json!(connector.to_string()));
    // It waits for its connector, and Rollcall itself went nowhere.
    assert_eq!(offline(&st, printer).await, AWAY);
    assert!(nothing_came(&listener).await, "Rollcall connected itself");

    // Without the connector the address is Rollcall's to reach again, and is
    // checked: the connection stays as it was.
    let (status, body) = save(&mel, printer, direct).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    let saved = connections::get(&st.pool, printer).await.unwrap().unwrap();
    assert_eq!(saved.connector_id, Some(connector));
    assert!(nothing_came(&listener).await, "Rollcall connected itself");
}

/// A save says how the printer is reached: through the connector it names,
/// or, naming none, from Rollcall itself. A connector that isn't there (it
/// was removed while the form was open) or that never paired is refused,
/// and nothing about the connection changes. Another connector keeps the
/// printer's certificate.
#[tokio::test]
async fn a_save_names_its_connector() {
    let (st, admin, connector, _, _) = setup().await;
    let nobody = routes::api(st.clone());
    let (second, _) = super::connectors::paired_connector(&admin, &nobody, "Garage").await;
    let second: Uuid = second.parse().unwrap();
    let (waiting, _) = super::connectors::new_code(&admin, "Shed").await;
    let waiting: Uuid = waiting.parse().unwrap();
    let printer = new_printer(&admin, "X1C").await;
    let bambu = |connector: Value| {
        json!({"kind": "bambu", "host": "192.168.1.50", "serial": "01S00A",
               "secret": "12345678", "connector_id": connector, "enabled": false})
    };

    let (status, body) = save(&admin, printer, bambu(json!(connector))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(
        connections::learn_pin(&st.pool, printer, "192.168.1.50", "01S00A", PIN)
            .await
            .unwrap()
    );
    let stored = || async { connections::get(&st.pool, printer).await.unwrap().unwrap() };

    // A connector nobody has, and one still waiting for its code.
    for missing in [Uuid::new_v4(), waiting] {
        let (status, body) = save(&admin, printer, bambu(json!(missing))).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        assert_eq!(body["error"]["message"], NO_CONNECTOR);
        let c = stored().await;
        assert_eq!(c.connector_id, Some(connector));
        assert_eq!(c.cert_pin.as_deref(), Some(PIN));
    }

    // Another connector is another way to the same printer.
    let (status, body) = save(&admin, printer, bambu(json!(second))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["connector"]["name"], "Garage");
    assert_eq!(body["certificate"], PIN);
    assert_eq!(stored().await.connector_id, Some(second));

    // Removed while a form still names it: the save is refused, and the
    // connection stays off and without a connector.
    let (status, removed) = call(
        &admin,
        Method::DELETE,
        &format!("/connectors/{second}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{removed}");
    assert_eq!(removed["disabled"], json!([printer.to_string()]));
    let mut again = bambu(json!(second));
    again["enabled"] = json!(true);
    let (status, body) = save(&admin, printer, again).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"]["message"], NO_CONNECTOR);
    let c = stored().await;
    assert_eq!((c.connector_id, c.enabled), (None, false));
    assert_eq!(st.printers.live(printer).await.state, LinkState::Off);

    // Naming none is choosing to connect from Rollcall itself.
    let (status, body) = save(&admin, printer, bambu(json!(connector))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = save(&admin, printer, bambu(Value::Null)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["connector"], Value::Null);
    let c = stored().await;
    assert_eq!(c.connector_id, None);
    assert_eq!(c.cert_pin.as_deref(), Some(PIN));
}

/// Every save says how the printer is reached. One that leaves it out,
/// as a script written before there were connectors does, is refused: it
/// doesn't get to turn a connector's printer into one Rollcall connects to
/// itself, and nothing is connected to.
#[tokio::test]
async fn a_save_says_how_the_printer_is_reached() {
    let (st, admin, connector, _, _) = setup().await;
    // An address Rollcall could connect to itself: an admin's reach goes
    // anywhere.
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let here = listener.local_addr().unwrap().to_string();
    let unsaid = json!({"kind": "moonraker", "host": here, "enabled": true});

    // A printer with no connection yet gets none.
    let printer = new_printer(&admin, "Voron").await;
    let (status, body) = save(&admin, printer, unsaid.clone()).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"]["message"], NO_WAY);
    assert!(
        connections::get(&st.pool, printer).await.unwrap().is_none(),
        "something was saved"
    );

    // One that goes through a connector stays as it is.
    let mut through = unsaid.clone();
    through["connector_id"] = json!(connector);
    through["secret"] = json!("secret-key");
    let (status, body) = save(&admin, printer, through).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(offline(&st, printer).await, AWAY);
    let (status, body) = save(&admin, printer, unsaid.clone()).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"]["message"], NO_WAY);
    let c = connections::get(&st.pool, printer).await.unwrap().unwrap();
    assert_eq!(c.connector_id, Some(connector));
    assert_eq!(offline(&st, printer).await, AWAY);
    assert!(nothing_came(&listener).await, "Rollcall connected itself");

    // Said, it is saved: `null` is Rollcall itself. The secret the connector
    // sent isn't Rollcall's to send: Moonraker's key is optional, so the
    // save goes through and the key is forgotten.
    let mut direct = unsaid.clone();
    direct["connector_id"] = Value::Null;
    direct["enabled"] = json!(false);
    let (status, body) = save(&admin, printer, direct).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["connector"], Value::Null);
    assert_eq!(body["has_secret"], false, "{body}");
    let mut back = unsaid;
    back["connector_id"] = json!(connector);
    back["enabled"] = json!(false);
    let (status, body) = save(&admin, printer, back).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["has_secret"], false, "{body}");
    st.printers.stop(printer).await;
}

const NEEDS_PASSWORD: &str = "a Prusa printer needs its PrusaLink password or API key";

/// The secret as it is stored, unsealed.
async fn stored_secret(st: &AppState, printer: Uuid) -> Option<String> {
    let c = connections::get(&st.pool, printer).await.unwrap().unwrap();
    c.secret
}

/// A saved secret was entered for one way to the printer: the connector's
/// network, or Rollcall's own. A save that moves the connection from one
/// to the other, at the same address, forgets it: the address may be
/// another machine from there. Such a save needs the secret anew, as a
/// new connection does.
#[tokio::test]
async fn crossing_between_a_connector_and_direct_forgets_the_secret() {
    let (st, admin, connector, _, _) = setup().await;
    let host = "192.168.1.70";
    let printer = new_printer(&admin, "Prusa").await;
    let through = json!({"kind": "prusalink", "host": host, "username": "maker",
                         "connector_id": connector, "enabled": false});
    let direct = json!({"kind": "prusalink", "host": host, "username": "maker",
                        "connector_id": null, "enabled": false});
    let with = |mut body: Value, secret: &str| {
        body["secret"] = json!(secret);
        body
    };

    let (status, body) = save(&admin, printer, with(through.clone(), "connector-side")).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    // The same way again keeps it.
    let (status, body) = save(&admin, printer, through.clone()).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        stored_secret(&st, printer).await.as_deref(),
        Some("connector-side")
    );

    // Connector to direct: refused without the secret, and nothing changes.
    let (status, body) = save(&admin, printer, direct.clone()).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"]["message"], NEEDS_PASSWORD);
    let c = connections::get(&st.pool, printer).await.unwrap().unwrap();
    assert_eq!(c.connector_id, Some(connector));
    assert_eq!(
        stored_secret(&st, printer).await.as_deref(),
        Some("connector-side")
    );
    // With one, it is saved, and that one is the secret.
    let (status, body) = save(&admin, printer, with(direct.clone(), "direct-side")).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["connector"], Value::Null);
    assert_eq!(
        stored_secret(&st, printer).await.as_deref(),
        Some("direct-side")
    );
    // Direct again keeps it.
    let (status, body) = save(&admin, printer, direct).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        stored_secret(&st, printer).await.as_deref(),
        Some("direct-side")
    );

    // Direct to a connector: the same.
    let (status, body) = save(&admin, printer, through.clone()).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"]["message"], NEEDS_PASSWORD);
    let c = connections::get(&st.pool, printer).await.unwrap().unwrap();
    assert_eq!(c.connector_id, None);
    assert_eq!(
        stored_secret(&st, printer).await.as_deref(),
        Some("direct-side")
    );
    let (status, body) = save(&admin, printer, with(through, "connector-again")).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["connector"]["id"], connector.to_string());
    assert_eq!(
        stored_secret(&st, printer).await.as_deref(),
        Some("connector-again")
    );
}

/// Another connector is another way on the same side: the secret stays, as
/// it does for a connection whose connector was removed and that goes on
/// through another. Directly, that connection needs it anew: it was a
/// connector's.
#[tokio::test]
async fn another_connector_keeps_the_secret() {
    let (st, admin, connector, _, _) = setup().await;
    let nobody = routes::api(st.clone());
    let (second, _) = super::connectors::paired_connector(&admin, &nobody, "Garage").await;
    let (third, _) = super::connectors::paired_connector(&admin, &nobody, "Shed").await;
    let host = "192.168.1.70";
    let printer = new_printer(&admin, "Prusa").await;
    let through = |connector: Value| {
        json!({"kind": "prusalink", "host": host, "username": "maker",
               "connector_id": connector, "enabled": false})
    };
    let mut first = through(json!(connector));
    first["secret"] = json!("connector-side");
    let (status, body) = save(&admin, printer, first).await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let (status, body) = save(&admin, printer, through(json!(second))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["connector"]["id"], second.to_string());
    assert_eq!(body["has_secret"], true, "{body}");
    assert_eq!(
        stored_secret(&st, printer).await.as_deref(),
        Some("connector-side")
    );

    // Its connector removed, the connection names none, and was a connector's.
    let (status, removed) = call(
        &admin,
        Method::DELETE,
        &format!("/connectors/{second}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{removed}");
    let mut direct = through(Value::Null);
    direct["direct"] = json!(true);
    let (status, body) = save(&admin, printer, direct.clone()).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"]["message"], NEEDS_PASSWORD);
    // Left off without a choice, it is still a connector's, and keeps it.
    let (status, body) = save(&admin, printer, through(Value::Null)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["connector_removed"], true, "{body}");
    assert_eq!(
        stored_secret(&st, printer).await.as_deref(),
        Some("connector-side")
    );
    // Through another connector it goes on with it.
    let (status, body) = save(&admin, printer, through(json!(third))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["connector_removed"], false, "{body}");
    assert_eq!(
        stored_secret(&st, printer).await.as_deref(),
        Some("connector-side")
    );

    // Removed again and chosen directly, with the secret entered anew.
    let (status, removed) = call(
        &admin,
        Method::DELETE,
        &format!("/connectors/{third}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{removed}");
    direct["secret"] = json!("direct-side");
    let (status, body) = save(&admin, printer, direct).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["connector_removed"], false, "{body}");
    assert_eq!(
        stored_secret(&st, printer).await.as_deref(),
        Some("direct-side")
    );
}

/// A form that was open while its connector was removed still names it. Its
/// save is refused, the connection stays off and without a connector, and
/// nothing is connected to, though the address is one Rollcall could
/// reach itself.
#[tokio::test]
async fn a_stale_save_cant_name_a_removed_connector() {
    let (st, admin, connector, _, _) = setup().await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let here = listener.local_addr().unwrap().to_string();
    let printer = new_printer(&admin, "Voron").await;
    let stale = json!({"kind": "moonraker", "host": here, "secret": "secret-key",
                       "connector_id": connector, "enabled": true});
    let (status, body) = save(&admin, printer, stale.clone()).await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let (status, removed) = call(
        &admin,
        Method::DELETE,
        &format!("/connectors/{connector}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{removed}");
    assert_eq!(removed["disabled"], json!([printer.to_string()]));

    let (status, body) = save(&admin, printer, stale).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["error"]["message"], NO_CONNECTOR);
    let c = connections::get(&st.pool, printer).await.unwrap().unwrap();
    assert_eq!((c.connector_id, c.enabled), (None, false), "{c:?}");
    assert_eq!(st.printers.live(printer).await.state, LinkState::Off);
    assert!(nothing_came(&listener).await, "Rollcall connected itself");
}

/// An admin's token without full access acts as a member, here too: it
/// saves a connector connection only while a member may.
#[tokio::test]
async fn an_admins_narrower_token_saves_as_a_member() {
    let (st, admin, connector, _, _) = setup().await;
    let nobody = routes::api(st.clone());
    let (status, token) = call(
        &admin,
        Method::POST,
        "/account/tokens",
        Some(json!({"name": "script", "scope": "write"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{token}");
    let bearer = format!("Bearer {}", token["secret"].as_str().unwrap());
    let token = (axum::http::header::AUTHORIZATION, bearer);
    let printer = new_printer(&admin, "Voron").await;
    let uri = format!("/printers/{printer}/connection");

    accounts::set_local_network_for_all(&st.pool, false)
        .await
        .unwrap();
    let body = Some(klipper(connector));
    let (status, _, answer) = send(
        &nobody,
        Method::PUT,
        &uri,
        body.clone(),
        Some(token.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{answer}");
    assert_eq!(answer["error"]["code"], "token_scope");
    assert!(
        connections::get(&st.pool, printer).await.unwrap().is_none(),
        "something was saved"
    );

    accounts::set_local_network_for_all(&st.pool, true)
        .await
        .unwrap();
    let (status, _, answer) = send(&nobody, Method::PUT, &uri, body, Some(token)).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    assert_eq!(answer["connector"]["id"], json!(connector.to_string()));
}

/// A printer whose connector isn't connected waits, and is followed the
/// moment the connector is there: when it first connects, and when it comes
/// back after going away, with no wait for the next try.
#[tokio::test]
async fn a_connector_coming_back_wakes_its_printers() {
    let (st, admin, connector_id, key, url) = setup().await;
    let sim = sim_moonraker_ws::Printer::default();
    let port = sim_moonraker_ws::start(sim.clone()).await;
    let printer = new_printer(&admin, "Voron").await;
    let connection = json!({"kind": "moonraker", "host": format!("voron.lan:{port}"),
                            "secret": "secret-key", "connector_id": connector_id});
    let (status, body) = save(&admin, printer, connection).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(offline(&st, printer).await, AWAY);

    let connector = connector_at(&st, &url, &key, "voron.lan", &[port]).await;
    online_within(&st, printer, NO_TIMER, "the Rollcall Connector connected").await;
    let asked = connector.asked();
    let voron = ("voron.lan".to_string(), port);
    assert!(
        !asked.is_empty() && asked.iter().all(|a| *a == voron),
        "{asked:?}"
    );

    // The connector's computer goes off: the printer says so.
    connector.stop().await;
    assert_eq!(offline(&st, printer).await, AWAY);
    // And on again: followed at once, not when the next try comes round.
    let connector = connector_at(&st, &url, &key, "voron.lan", &[port]).await;
    online_within(&st, printer, NO_TIMER, "the Rollcall Connector came back").await;

    // Taken off the connector's list, it says so; put back, it is followed.
    connector.set_list(Allow::default());
    until("the list taken away", || async {
        st.connectors
            .lists()
            .first()
            .is_some_and(|l| l.2.is_empty())
    })
    .await;
    // Its open connections stay: the list is asked when one is opened.
    st.printers.reload(printer).await;
    assert_eq!(offline(&st, printer).await, REFUSED);
    connector.set_list(Allow {
        entries: vec![entry("moonraker", "voron.lan", &[port])],
    });
    online_within(&st, printer, NO_TIMER, "the printer listed again").await;
    st.printers.stop(printer).await;
}

/// A list that changes without end doesn't restart a printer that is
/// being followed, or one whose address the changes don't touch.
#[tokio::test]
async fn a_changing_list_leaves_followed_printers_alone() {
    use std::sync::atomic::Ordering;
    let (st, admin, connector_id, key, url) = setup().await;
    let sim = sim_moonraker_ws::Printer::default();
    let port = sim_moonraker_ws::start(sim.clone()).await;
    let printer = new_printer(&admin, "Voron").await;
    let connection = json!({"kind": "moonraker", "host": format!("voron.lan:{port}"),
                            "secret": "secret-key", "connector_id": connector_id});
    let (status, body) = save(&admin, printer, connection).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let connector = connector_at(&st, &url, &key, "voron.lan", &[port]).await;
    online_within(&st, printer, NO_TIMER, "the Rollcall Connector connected").await;
    until("the socket", || async {
        sim.sockets.load(Ordering::SeqCst) == 1
    })
    .await;

    let mut changes = st.connectors.changed();
    let before = *changes.borrow_and_update();
    for n in 0..40u16 {
        let other = entry("moonraker", "other.lan", &[7000 + n]);
        connector.set_list(Allow {
            entries: vec![entry("moonraker", "voron.lan", &[port]), other],
        });
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    until("the lists to arrive", || async {
        *st.connectors.changed().borrow() > before + 5
    })
    .await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(st.printers.live(printer).await.state, LinkState::Online);
    assert_eq!(sim.sockets.load(Ordering::SeqCst), 1, "it was restarted");
    st.printers.stop(printer).await;
}

/// A connector whose list changes without end for a printer that isn't
/// being followed doesn't have that printer started again at every
/// change: it is started again at most about once a second. The change
/// that came last still counts, with nothing more needed to bring it on.
#[tokio::test]
async fn a_flapping_list_restarts_a_waiting_printer_slowly() {
    let (st, admin, connector_id, key, url) = setup().await;
    // A port on the connector's list that nothing answers at.
    let (_reserved, dead) = common::fake_connector::closed_port();
    let printer = new_printer(&admin, "Voron").await;
    let connection = json!({"kind": "moonraker", "host": format!("voron.lan:{dead}"),
                            "secret": "secret-key", "connector_id": connector_id});
    let (status, body) = save(&admin, printer, connection).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let connector = connector_at(&st, &url, &key, "voron.lan", &[dead]).await;
    until("the first try", || async { !connector.asked().is_empty() }).await;
    tokio::time::sleep(Duration::from_millis(1100)).await;

    // Each list has something else for the printer's address.
    let listed = |n: u16| Allow {
        entries: vec![entry("moonraker", "voron.lan", &[dead, 1 + n])],
    };
    let before = connector.asked().len();
    for n in 0..12 {
        connector.set_list(listed(n));
        tokio::time::sleep(Duration::from_millis(150)).await;
    }
    let tries = connector.asked().len() - before;
    assert!(
        (1..=3).contains(&tries),
        "started again {tries} times in under two seconds"
    );

    // The last change comes while the printer may not be started again
    // yet, and nothing follows it: it is taken up all the same, before
    // the connection's own next try.
    let before = connector.asked().len();
    connector.set_list(listed(100));
    let taken_up = async {
        while connector.asked().len() == before {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    assert!(
        tokio::time::timeout(NO_TIMER, taken_up).await.is_ok(),
        "the last change was never taken up"
    );
    st.printers.stop(printer).await;
}

/// Rollcall asks a connector only for what is on the connector's list, and the
/// connector connects only to that: an address that isn't on it, a port that
/// isn't, and an internet address are refused, the printer's card says
/// the connector refused, and nothing is connected to. (The connector program
/// holds to its list itself; the fake one here does the same.)
#[tokio::test]
async fn the_connector_cant_be_asked_for_more() {
    let (st, admin, connector_id, key, url) = setup().await;
    let sim = sim_moonraker_ws::Printer::default();
    let listed = sim_moonraker_ws::start(sim.clone()).await;
    // Something else on the connector's network, which nobody put on a list.
    let other = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let unlisted = other.local_addr().unwrap().port();
    let connector = connector_at(&st, &url, &key, "voron.lan", &[listed]).await;

    let mut printers = Vec::new();
    for host in [
        format!("127.0.0.1:{unlisted}"),
        format!("voron.lan:{unlisted}"),
        "93.184.216.34".to_string(),
        format!("localhost:{listed}"),
    ] {
        let printer = new_printer(&admin, &host).await;
        let connection =
            json!({"kind": "moonraker", "host": host, "secret": "k", "connector_id": connector_id});
        let (status, body) = save(&admin, printer, connection).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        printers.push((printer, host));
    }
    for (printer, host) in &printers {
        assert_eq!(offline(&st, *printer).await, REFUSED, "{host}");
    }
    // Rollcall didn't so much as ask.
    assert_eq!(connector.asked(), []);
    assert!(nothing_came(&other).await, "something connected");
    assert_eq!(sim.sockets.load(std::sync::atomic::Ordering::SeqCst), 0);

    // A Rollcall that asked all the same, past its own check, gets
    // nowhere: the connector goes by its list.
    let tunnel = st.connectors.get(connector_id).unwrap();
    let more = [
        ("127.0.0.1", unlisted),
        ("voron.lan", unlisted),
        ("93.184.216.34", 80),
        ("localhost", listed),
        ("voron.lan.", listed),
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
    assert_eq!(connector.asked().len(), more.len());
    assert!(nothing_came(&other).await, "something connected");
    // What is on the list opens.
    assert!(tunnel.open("voron.lan", listed).await.is_ok());
    for (printer, _) in printers {
        st.printers.stop(printer).await;
    }
}

/// Removing a connector turns its printers off where they stand: the tunnel
/// closes at once, the connections are off and without a connector, and none
/// of them is tried from Rollcall itself, which here could reach them.
#[tokio::test]
async fn removing_a_connector_parks_its_printers_without_dialling() {
    let (st, admin, connector_id, key, url) = setup().await;
    // Two printers at addresses Rollcall could connect to itself: an
    // admin's reach goes anywhere.
    let mut printers = Vec::new();
    let mut sims = Vec::new();
    let mut entries = Vec::new();
    for name in ["Voron", "Trident"] {
        let sim = sim_moonraker_ws::Printer::default();
        let port = sim_moonraker_ws::start(sim.clone()).await;
        let printer = new_printer(&admin, name).await;
        let connection = json!({"kind": "moonraker", "host": format!("127.0.0.1:{port}"),
                                "secret": "secret-key", "connector_id": connector_id});
        let (status, body) = save(&admin, printer, connection).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        entries.push(port);
        printers.push(printer);
        sims.push(sim);
    }
    let allow = Allow {
        entries: vec![entry("moonraker", "127.0.0.1", &entries)],
    };
    let connector = fake_connector_on(&url, &key, allow, hello("0.0.1"), Network::default()).await;
    for printer in &printers {
        online_within(&st, *printer, NO_TIMER, "the Rollcall Connector connected").await;
    }
    let sockets = |sims: &[sim_moonraker_ws::Printer]| -> Vec<u32> {
        sims.iter()
            .map(|s| s.sockets.load(std::sync::atomic::Ordering::SeqCst))
            .collect()
    };
    let queries = |sims: &[sim_moonraker_ws::Printer]| -> Vec<u32> {
        sims.iter()
            .map(|s| s.status_queries.load(std::sync::atomic::Ordering::SeqCst))
            .collect()
    };
    until("both sockets", || async { sockets(&sims) == [1, 1] }).await;

    let removed_at = tokio::time::Instant::now();
    let (status, removed) = call(
        &admin,
        Method::DELETE,
        &format!("/connectors/{connector_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{removed}");
    let mut disabled: Vec<String> = removed["disabled"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p.as_str().unwrap().to_string())
        .collect();
    disabled.sort();
    let mut want: Vec<String> = printers.iter().map(Uuid::to_string).collect();
    want.sort();
    assert_eq!(disabled, want);

    // The tunnel is closed within a second, for good.
    let (_, closed) = connector.closed().await;
    assert!(
        removed_at.elapsed() < Duration::from_secs(1),
        "the tunnel took {:?} to close",
        removed_at.elapsed()
    );
    assert_eq!(closed.map(|c| c.0), Some(1008));
    assert!(!st.connectors.connected(connector_id));

    let asked_before = queries(&sims);
    for printer in &printers {
        let c = connections::get(&st.pool, *printer).await.unwrap().unwrap();
        assert_eq!((c.enabled, c.connector_id), (false, None), "{c:?}");
        assert_eq!(st.printers.live(*printer).await.state, LinkState::Off);
    }
    // Nothing takes the connector's place: no new socket, no request, though
    // every address is one Rollcall could reach.
    tokio::time::sleep(Duration::from_millis(700)).await;
    assert_eq!(
        sockets(&sims),
        [1, 1],
        "a printer was connected to directly"
    );
    assert_eq!(queries(&sims), asked_before, "a printer was asked directly");
    // The list says so.
    let (_, list) = call(&admin, Method::GET, "/printer-connections", None).await;
    for c in list.as_array().unwrap() {
        assert_eq!(c["enabled"], false, "{c}");
        assert_eq!(c["connector"], Value::Null, "{c}");
        assert_eq!(c["live"]["state"], "off", "{c}");
    }
}

/// A member's printer goes through a connector only while the member may
/// use one: with local network addresses turned off for everyone else, it
/// stops where it stands, as a direct connection to such an address does.
#[tokio::test]
async fn a_members_connector_printer_stops_when_local_addresses_go_off() {
    let (st, admin, connector_id, key, url) = setup().await;
    let switch = |on: bool| {
        let admin = admin.clone();
        async move {
            let body = json!({"local_network_for_all": on});
            let (status, body) = call(&admin, Method::PUT, "/admin/settings", Some(body)).await;
            assert_eq!(status, StatusCode::OK, "{body}");
        }
    };
    switch(true).await;
    let (mel, _) = as_role(&st, "mel", Role::Member).await;
    let sim = sim_moonraker_ws::Printer::default();
    let port = sim_moonraker_ws::start(sim.clone()).await;
    let printer = new_printer(&mel, "Voron").await;
    let connection = json!({"kind": "moonraker", "host": format!("voron.lan:{port}"),
                            "secret": "secret-key", "connector_id": connector_id});
    let (status, body) = save(&mel, printer, connection).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let connector = connector_at(&st, &url, &key, "voron.lan", &[port]).await;
    online_within(&st, printer, NO_TIMER, "the Rollcall Connector connected").await;

    switch(false).await;
    assert_eq!(
        offline(&st, printer).await,
        "An admin has turned off local network addresses for non-admins."
    );
    let asked = connector.asked().len();
    // The connector's list changing wakes nobody who may not use it.
    connector.set_list(Allow {
        entries: vec![entry("moonraker", "voron.lan", &[port, 7125])],
    });
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert_eq!(
        connector.asked().len(),
        asked,
        "the Rollcall Connector was asked again"
    );
    assert_eq!(st.printers.live(printer).await.state, LinkState::Offline);

    switch(true).await;
    online_within(&st, printer, NO_TIMER, "local addresses on again").await;
    st.printers.stop(printer).await;
}

/// What an account may reach is checked when its printers' connections
/// start, so a change of its role starts them again: an admin made a
/// member while local addresses are off for everyone else stops being
/// followed through a connector at once, not at the next restart.
#[tokio::test]
async fn a_role_change_restarts_the_accounts_printers() {
    let (st, admin, connector_id, key, url) = setup().await;
    accounts::set_local_network_for_all(&st.pool, false)
        .await
        .unwrap();
    let (bea, bea_id) = as_role(&st, "bea", Role::Member).await;
    let role = |role: &'static str| {
        let admin = admin.clone();
        async move {
            let uri = format!("/users/{bea_id}");
            let (status, body) = call(&admin, Method::PUT, &uri, Some(json!({"role": role}))).await;
            assert_eq!(status, StatusCode::OK, "{body}");
        }
    };
    role("admin").await;
    let sim = sim_moonraker_ws::Printer::default();
    let port = sim_moonraker_ws::start(sim.clone()).await;
    let printer = new_printer(&bea, "Voron").await;
    let connection = json!({"kind": "moonraker", "host": format!("voron.lan:{port}"),
                            "secret": "secret-key", "connector_id": connector_id});
    let (status, body) = save(&bea, printer, connection).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    // The admin's own printer, which the change isn't about.
    let own = new_printer(&admin, "Trident").await;
    let connection = json!({"kind": "moonraker", "host": format!("voron.lan:{port}"),
                            "secret": "secret-key", "connector_id": connector_id});
    let (status, body) = save(&admin, own, connection).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let _connector = connector_at(&st, &url, &key, "voron.lan", &[port]).await;
    online_within(&st, printer, NO_TIMER, "the Rollcall Connector connected").await;
    online_within(&st, own, NO_TIMER, "the Rollcall Connector connected").await;
    until("both sockets", || async {
        sim.sockets.load(std::sync::atomic::Ordering::SeqCst) == 2
    })
    .await;

    role("member").await;
    assert_eq!(
        offline(&st, printer).await,
        "An admin has turned off local network addresses for non-admins."
    );
    role("admin").await;
    online_within(&st, printer, NO_TIMER, "an admin again").await;
    // Nobody else's printer was touched: three sockets, not four.
    assert_eq!(st.printers.live(own).await.state, LinkState::Online);
    assert_eq!(sim.sockets.load(std::sync::atomic::Ordering::SeqCst), 3);
    st.printers.stop(printer).await;
    st.printers.stop(own).await;
}

/// A view-only account never uses a connector: one made view-only stops
/// being followed through a connector, with the reason on the card, also
/// while local addresses are on for everyone. A member again, it is
/// followed again.
#[tokio::test]
async fn a_view_only_accounts_connector_printer_is_parked() {
    let (st, admin, connector_id, key, url) = setup().await;
    accounts::set_local_network_for_all(&st.pool, true)
        .await
        .unwrap();
    let (vic, vic_id) = as_role(&st, "vic", Role::Member).await;
    let sim = sim_moonraker_ws::Printer::default();
    let port = sim_moonraker_ws::start(sim.clone()).await;
    let printer = new_printer(&vic, "Voron").await;
    let connection = json!({"kind": "moonraker", "host": format!("voron.lan:{port}"),
                            "secret": "secret-key", "connector_id": connector_id});
    let (status, body) = save(&vic, printer, connection).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let connector = connector_at(&st, &url, &key, "voron.lan", &[port]).await;
    online_within(&st, printer, NO_TIMER, "the Rollcall Connector connected").await;

    let role = |role: &'static str| {
        let admin = admin.clone();
        async move {
            let uri = format!("/users/{vic_id}");
            let (status, body) = call(&admin, Method::PUT, &uri, Some(json!({"role": role}))).await;
            assert_eq!(status, StatusCode::OK, "{body}");
        }
    };
    role("viewer").await;
    assert_eq!(
        offline(&st, printer).await,
        "A view-only account can't connect printers through a Rollcall Connector."
    );
    // The connector's list changing wakes nobody who may not use it.
    let asked = connector.asked().len();
    connector.set_list(Allow {
        entries: vec![entry("moonraker", "voron.lan", &[port, 7125])],
    });
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert_eq!(
        connector.asked().len(),
        asked,
        "the Rollcall Connector was asked again"
    );
    // As at a restart of Rollcall.
    st.printers.restart_all().await;
    assert_eq!(
        offline(&st, printer).await,
        "A view-only account can't connect printers through a Rollcall Connector."
    );
    assert_eq!(
        connector.asked().len(),
        asked,
        "the Rollcall Connector was asked again"
    );

    role("member").await;
    online_within(&st, printer, NO_TIMER, "a member again").await;
    st.printers.stop(printer).await;
}

/// What saving says of a printer that lost its connector and is turned on
/// without saying how it is reached now.
const CHOOSE_A_WAY: &str = "This printer's Rollcall Connector was removed. Choose how Rollcall \
                            reaches it before you turn it on: through a Rollcall Connector, or \
                            directly.";
/// What saving says when it names a connector and a direct connection.
const BOTH_WAYS: &str = "Choose a Rollcall Connector or a direct connection, not both.";

/// The printer's connection as its owner is shown it.
async fn shown_connection(app: &Router, printer: Uuid) -> Value {
    let (status, all) = call(app, Method::GET, "/printer-connections", None).await;
    assert_eq!(status, StatusCode::OK, "{all}");
    let all = all.as_array().unwrap();
    let mine = all.iter().find(|c| c["printer_id"] == json!(printer));
    mine.cloned().unwrap_or(Value::Null)
}

/// A printer whose connector was removed is remembered as that. It is off,
/// and it isn't turned on again by a save that doesn't say how the printer
/// is reached now: `connector_id: null` alone isn't a choice there, since the
/// form and every script send it for a connection without a connector. A
/// connector's id is a choice, and so is `direct: true`. Either clears it.
#[tokio::test]
async fn a_printer_whose_connector_was_removed_must_choose_a_way() {
    let (st, admin, connector, _, _) = setup().await;
    let nobody = routes::api(st.clone());
    let (other, _) = super::connectors::paired_connector(&admin, &nobody, "Garage").await;
    let other: Uuid = other.parse().unwrap();
    // An address of this machine with nothing at it: a connection from
    // Rollcall itself would be refused at once, and is allowed to an admin.
    let (_closed, port) = common::fake_connector::closed_port();
    let host = format!("127.0.0.1:{port}");
    let voron = new_printer(&admin, "Voron").await;
    let trident = new_printer(&admin, "Trident").await;
    for printer in [voron, trident] {
        let body = json!({"kind": "moonraker", "host": host, "connector_id": connector});
        let (status, saved) = save(&admin, printer, body).await;
        assert_eq!(status, StatusCode::OK, "{saved}");
        assert_eq!(saved["connector_removed"], false, "{saved}");
    }

    let (status, removed) = call(
        &admin,
        Method::DELETE,
        &format!("/connectors/{connector}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{removed}");
    for printer in [voron, trident] {
        let shown = shown_connection(&admin, printer).await;
        assert_eq!(shown["connector_removed"], true, "{shown}");
        assert_eq!(shown["enabled"], false, "{shown}");
        assert!(shown["connector"].is_null(), "{shown}");
    }

    // Turned on with no way said: refused, and nothing changes. Left out,
    // `enabled` means on.
    for body in [
        json!({"kind": "moonraker", "host": host, "connector_id": null, "enabled": true}),
        json!({"kind": "moonraker", "host": host, "connector_id": null}),
        json!({"kind": "moonraker", "host": host, "connector_id": null, "direct": false}),
    ] {
        let (status, answer) = save(&admin, voron, body).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{answer}");
        assert_eq!(answer["error"]["message"], CHOOSE_A_WAY);
    }
    let row = connections::get(&st.pool, voron).await.unwrap().unwrap();
    assert_eq!(
        (row.enabled, row.connector_id, row.connector_removed),
        (false, None, true)
    );

    // Saved while it stays off: it still has to choose.
    let body = json!({"kind": "moonraker", "host": host, "connector_id": null, "enabled": false});
    let (status, saved) = save(&admin, voron, body).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["connector_removed"], true, "{saved}");
    assert_eq!(saved["enabled"], false, "{saved}");

    // Both ways at once is no choice.
    let body = json!({"kind": "moonraker", "host": host, "connector_id": other, "direct": true});
    let (status, answer) = save(&admin, voron, body).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{answer}");
    assert_eq!(answer["error"]["message"], BOTH_WAYS);

    // Directly, said so: it is on, from Rollcall itself.
    let body = json!({"kind": "moonraker", "host": host, "connector_id": null, "direct": true});
    let (status, saved) = save(&admin, voron, body).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["connector_removed"], false, "{saved}");
    assert_eq!(saved["enabled"], true, "{saved}");
    assert!(saved["connector"].is_null(), "{saved}");
    // From here on it is a connection like any other without a connector.
    let body = json!({"kind": "moonraker", "host": host, "connector_id": null});
    let (status, saved) = save(&admin, voron, body).await;
    assert_eq!(status, StatusCode::OK, "{saved}");

    // Through another connector: on, and waiting for that connector.
    let body = json!({"kind": "moonraker", "host": host, "connector_id": other});
    let (status, saved) = save(&admin, trident, body).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["connector_removed"], false, "{saved}");
    assert_eq!(saved["connector"]["name"], "Garage", "{saved}");
    assert_eq!(offline(&st, trident).await, AWAY);
    let row = connections::get(&st.pool, trident).await.unwrap().unwrap();
    assert_eq!(
        (row.enabled, row.connector_id, row.connector_removed),
        (true, Some(other), false)
    );
}

/// Removing a connector turns its printers off, and remembers of each whether
/// it was on: the form ticks Connected from that. It is forgotten by the
/// save that chooses a way, and kept by one that leaves the choice open.
#[tokio::test]
async fn removal_remembers_whether_a_connection_was_on() {
    let (st, admin, connector, _, _) = setup().await;
    let (_closed, port) = common::fake_connector::closed_port();
    let host = format!("127.0.0.1:{port}");
    let on = new_printer(&admin, "Voron").await;
    let off = new_printer(&admin, "Trident").await;
    for (printer, enabled) in [(on, true), (off, false)] {
        let body = json!({"kind": "moonraker", "host": host, "connector_id": connector,
                          "enabled": enabled});
        let (status, saved) = save(&admin, printer, body).await;
        assert_eq!(status, StatusCode::OK, "{saved}");
        assert_eq!(saved["enabled_before_removal"], false, "{saved}");
    }

    let (status, removed) = call(
        &admin,
        Method::DELETE,
        &format!("/connectors/{connector}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{removed}");
    for (printer, was_on) in [(on, true), (off, false)] {
        let shown = shown_connection(&admin, printer).await;
        assert_eq!(shown["connector_removed"], true, "{shown}");
        assert_eq!(shown["enabled"], false, "{shown}");
        assert_eq!(shown["enabled_before_removal"], was_on, "{shown}");
    }

    // Saved while it stays off, with no way chosen: still remembered.
    let body = json!({"kind": "moonraker", "host": host, "connector_id": null, "enabled": false});
    let (status, saved) = save(&admin, on, body).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["connector_removed"], true, "{saved}");
    assert_eq!(saved["enabled_before_removal"], true, "{saved}");

    // A way is chosen: it is a connection like any other, with nothing to
    // remember, also when the save leaves it off.
    let body = json!({"kind": "moonraker", "host": host, "connector_id": null, "direct": true,
                      "enabled": false});
    let (status, saved) = save(&admin, on, body).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["connector_removed"], false, "{saved}");
    assert_eq!(saved["enabled_before_removal"], false, "{saved}");
    let row = connections::get(&st.pool, on).await.unwrap().unwrap();
    assert!(!row.enabled_before_removal, "{row:?}");
}

/// A direct connection chosen for a printer that lost its connector is held
/// to where the account may connect from Rollcall, like any other.
#[tokio::test]
async fn choosing_directly_brings_the_address_check_back() {
    let (st, admin, connector, _, _) = setup().await;
    accounts::set_local_network_for_all(&st.pool, true)
        .await
        .unwrap();
    let (mel, _) = as_role(&st, "mel", Role::Member).await;
    let printer = new_printer(&mel, "Voron").await;
    let body = json!({"kind": "moonraker", "host": "127.0.0.1", "connector_id": connector,
                      "enabled": false});
    let (status, saved) = save(&mel, printer, body).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let (status, _) = call(
        &admin,
        Method::DELETE,
        &format!("/connectors/{connector}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    accounts::set_local_network_for_all(&st.pool, false)
        .await
        .unwrap();

    let body = json!({"kind": "moonraker", "host": "127.0.0.1", "connector_id": null,
                      "direct": true});
    let (status, answer) = save(&mel, printer, body).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{answer}");
    let row = connections::get(&st.pool, printer).await.unwrap().unwrap();
    assert_eq!((row.enabled, row.connector_removed), (false, true));
}

/// An account that may no longer use a connector can still turn its connector
/// printer off, as long as the save changes nothing else. Turning it on,
/// or changing anything about it, takes the right.
#[tokio::test]
async fn a_connector_printer_can_be_turned_off_without_the_right() {
    let (st, admin, connector, _, _) = setup().await;
    let nobody = routes::api(st.clone());
    let (other_connector, _) = super::connectors::paired_connector(&admin, &nobody, "Garage").await;
    accounts::set_local_network_for_all(&st.pool, true)
        .await
        .unwrap();
    let (mel, _) = as_role(&st, "mel", Role::Member).await;
    let printer = new_printer(&mel, "Prusa").await;
    let on = json!({"kind": "prusalink", "host": "192.168.1.70", "username": "maker",
                    "secret": "pw", "connector_id": connector});
    let (status, saved) = save(&mel, printer, on.clone()).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    accounts::set_local_network_for_all(&st.pool, false)
        .await
        .unwrap();

    let with = |change: Value| {
        let mut body = json!({"kind": "prusalink", "host": "192.168.1.70", "username": "maker",
                              "connector_id": connector, "enabled": false});
        for (key, value) in change.as_object().unwrap() {
            body[key] = value.clone();
        }
        body
    };
    // Anything but turning it off, as it is, is still checked.
    for change in [
        json!({"enabled": true}),
        json!({"host": "192.168.1.71"}),
        json!({"kind": "octoprint"}),
        json!({"username": "other"}),
        json!({"secret": "another"}),
        json!({"serial": "01S00A"}),
        json!({"connector_id": other_connector}),
    ] {
        let (status, answer) = save(&mel, printer, with(change.clone())).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{change}: {answer}");
        assert_eq!(answer["error"]["message"], ADMINS_ONLY, "{change}");
    }
    let row = connections::get(&st.pool, printer).await.unwrap().unwrap();
    assert!(row.enabled && row.has_secret(), "{row:?}");

    // Off, with the address as it was typed then: saved.
    let (status, saved) = save(&mel, printer, with(json!({"host": " 192.168.1.70 "}))).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let row = connections::get(&st.pool, printer).await.unwrap().unwrap();
    assert_eq!((row.enabled, row.connector_id), (false, Some(connector)));
    assert!(row.has_secret(), "the saved password stays");
    // Saved again while off, the same: still allowed.
    let (status, saved) = save(&mel, printer, with(json!({}))).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    // Not onto another printer's connector connection, or a new one.
    let other = new_printer(&mel, "Mini").await;
    let (status, answer) = save(&mel, other, with(json!({}))).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{answer}");
    // And not back on.
    let (status, answer) = save(&mel, printer, on).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{answer}");
}

/// A connection that lost its connector is never followed, also when it is
/// stored as turned on, as only a backup written by hand could have it:
/// it waits and says why, and nothing connects to its address from
/// Rollcall itself.
#[tokio::test]
async fn a_printer_that_lost_its_connector_is_never_followed_directly() {
    let (st, admin, connector, _, _) = setup().await;
    let direct = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let host = format!("127.0.0.1:{}", direct.local_addr().unwrap().port());
    let printer = new_printer(&admin, "Voron").await;
    let body =
        json!({"kind": "moonraker", "host": host, "connector_id": connector, "enabled": false});
    let (status, saved) = save(&admin, printer, body).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let (status, _) = call(
        &admin,
        Method::DELETE,
        &format!("/connectors/{connector}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    st.pool
        .run(
            q("UPDATE printer_connections SET enabled = $2 WHERE printer_id = $1")
                .bind(printer)
                .bind(true),
        )
        .await
        .unwrap();

    st.printers.restart_all().await;
    assert_eq!(
        offline(&st, printer).await,
        "The Rollcall Connector this printer connected through was removed. Choose how Rollcall \
         reaches the printer in its connection."
    );
    assert!(nothing_came(&direct).await, "something connected");
}

/// A view-only account changes nothing, its own connector connection
/// included: turning it off is refused like any other save. Its connector
/// printers wait by themselves, so nothing is reached meanwhile.
#[tokio::test]
async fn a_view_only_account_cant_turn_its_connector_printer_off() {
    let (st, _admin, connector, _, _) = setup().await;
    accounts::set_local_network_for_all(&st.pool, true)
        .await
        .unwrap();
    let (vic, vic_id) = as_role(&st, "vic", Role::Member).await;
    let printer = new_printer(&vic, "Voron").await;
    let (status, saved) = save(&vic, printer, klipper(connector)).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let on = json!({"kind": "moonraker", "host": "192.168.1.9", "connector_id": connector});
    let (status, saved) = save(&vic, printer, on).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    st.pool
        .run(
            q("UPDATE users SET role = $2 WHERE id = $1")
                .bind(vic_id)
                .bind(Role::Viewer),
        )
        .await
        .unwrap();

    // The very save a member who lost the right may still make.
    let (status, answer) = save(&vic, printer, klipper(connector)).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{answer}");
    assert_eq!(answer["error"]["code"], "view_only", "{answer}");
    let row = connections::get(&st.pool, printer).await.unwrap().unwrap();
    assert_eq!((row.enabled, row.connector_id), (true, Some(connector)));
}
