//! The connectors' tunnel: `GET /connector/tunnel` with a connector's key, and
//! what Rollcall knows about the connectors that are connected.

use super::connectors::paired_connector;
use super::*;
use common::fake_connector::{
    Allow, FTPS, FakeConnector, dial, entry, fake_connector, fake_connector_as,
};
use futures_util::{SinkExt, StreamExt};
use rollcall::tunnel::NEEDS_UPDATE;
use rollcall::tunnel::frame::{Frame, Hello};
use rollcall::tunnel::mux::{Ended, OpenError};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio_tungstenite::tungstenite::Message;
use uuid::Uuid;

/// How long something that should happen at once may take.
const SOON: Duration = Duration::from_secs(1);

/// The API on a real port: the address of its tunnel.
pub(crate) async fn serve(st: AppState) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let router = routes::api(st);
    tokio::spawn(async move {
        axum::serve(
            listener,
            router.into_make_service_with_connect_info::<std::net::SocketAddr>(),
        )
        .await
        .unwrap();
    });
    format!("ws://127.0.0.1:{port}/connector/tunnel")
}

/// A Rollcall with an admin signed in, a paired connector called Workshop
/// (its id and key) and the address of the tunnel.
pub(crate) async fn setup() -> (AppState, Router, Uuid, String, String) {
    let st = state(test_db().await);
    let admin = signed_in(st.clone()).await;
    let nobody = routes::api(st.clone());
    let (id, key) = paired_connector(&admin, &nobody, "Workshop").await;
    let url = serve(st.clone()).await;
    (st, admin, id.parse().unwrap(), key, url)
}

/// Waits until `done` says so, for at most [`SOON`].
pub(crate) async fn soon(what: &str, done: impl Fn() -> bool) {
    let until = tokio::time::Instant::now() + SOON;
    while !done() {
        assert!(
            tokio::time::Instant::now() < until,
            "{what}: not within {SOON:?}"
        );
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

/// The connector `id` as `GET /connectors` shows it.
async fn shown(admin: &Router, id: Uuid) -> Value {
    let (status, body) = call(admin, Method::GET, "/connectors", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let all = body.as_array().unwrap();
    let found = all.iter().find(|h| h["id"] == json!(id.to_string()));
    found.cloned().unwrap_or(Value::Null)
}

type Changes = tokio::sync::broadcast::Receiver<Arc<rollcall::events::Change>>;

/// Waits until the open pages are told the connectors changed, for at most
/// [`SOON`].
async fn told(events: &mut Changes, what: &str) {
    let heard = async { while events.recv().await.unwrap().topic != "connectors" {} };
    tokio::time::timeout(SOON, heard)
        .await
        .unwrap_or_else(|_| panic!("the open pages weren't told {what}"));
}

/// What a request to open the tunnel from the address `ip` is answered,
/// with this header and no other sign-in. It opens nothing: the router is
/// asked without a connection to upgrade.
async fn ask(st: &AppState, ip: &str, with: (header::HeaderName, String)) -> StatusCode {
    let mut request = Request::builder()
        .uri("/connector/tunnel")
        .header(with.0, with.1)
        .header(header::UPGRADE, "websocket")
        .header(header::CONNECTION, "upgrade")
        .header(header::SEC_WEBSOCKET_VERSION, "13")
        .header(header::SEC_WEBSOCKET_KEY, "dGhlIHNhbXBsZSBub25jZQ==")
        .body(Body::empty())
        .unwrap();
    let from = std::net::SocketAddr::new(ip.parse().unwrap(), 40000);
    request
        .extensions_mut()
        .insert(axum::extract::ConnectInfo(from));
    let answer = routes::api(st.clone()).oneshot(request).await.unwrap();
    answer.status()
}

/// What a connector that speaks the protocol says first.
fn hello_frame(protocol: u16) -> Message {
    let hello = Hello {
        protocol,
        name: "raw".into(),
        platform: "test-os".into(),
        version: "0.0.1".into(),
    };
    Message::Binary(Frame::Hello(hello).encode().into())
}

/// The close Rollcall sends on `socket`: its code and text. None when the
/// connection just ends.
async fn close_of(socket: &mut common::fake_connector::Socket) -> Option<(u16, String)> {
    let wait = async {
        loop {
            match socket.next().await {
                Some(Ok(Message::Close(frame))) => {
                    return frame.map(|f| (u16::from(f.code), f.reason.to_string()));
                }
                Some(Ok(_)) => {}
                Some(Err(_)) | None => return None,
            }
        }
    };
    tokio::time::timeout(Duration::from_secs(10), wait)
        .await
        .expect("the socket was still open after 10 seconds")
}

#[tokio::test]
async fn a_paired_connector_connects_and_shows_connected() {
    let (st, admin, id, key, url) = setup().await;
    let before = shown(&admin, id).await;
    assert_eq!(before["connected"], json!(false));
    assert_eq!(before["protocol"], Value::Null);
    assert!(!st.connectors.connected(id));
    assert!(st.connectors.get(id).is_none());
    let mut events = st.events.subscribe();

    let connector = fake_connector(&url, &key, Allow::default()).await;
    soon("connected", || st.connectors.connected(id)).await;
    // The pages are told once what it said is kept, so they read it.
    told(&mut events, "it came").await;
    let now = shown(&admin, id).await;
    assert_eq!(now["connected"], json!(true), "{now}");
    // What it said it is this time, and that it was just here.
    assert_eq!(now["platform"], json!("test-os"));
    assert_eq!(now["version"], json!("0.0.1"));
    assert_eq!(now["protocol"], json!(1));
    assert_ne!(now["last_seen_at"], before["last_seen_at"]);
    // Its name stays the one it was given in Rollcall.
    assert_eq!(now["name"], json!("Workshop"));
    assert_eq!(st.connectors.get(id).unwrap().hello().version, "0.0.1");

    connector.stop().await;
    soon("gone", || !st.connectors.connected(id)).await;
    assert!(st.connectors.get(id).is_none());
    // The pages are told once it is off the list.
    told(&mut events, "it went").await;
    assert!(!st.connectors.connected(id));
    let after = shown(&admin, id).await;
    assert_eq!(after["connected"], json!(false));
}

#[tokio::test]
async fn an_unknown_or_removed_key_is_refused() {
    let (st, admin, id, key, url) = setup().await;
    let unauthorized = Some(tokio_tungstenite::tungstenite::http::StatusCode::UNAUTHORIZED);

    // No key, a key no connector has, half a key, and an account's API token.
    let unknown = rollcall::auth::new_connector_key();
    let token = rollcall::auth::new_secret();
    let tester = rollcall::repo::accounts::find_by_username(&st.pool, "tester")
        .await
        .unwrap()
        .unwrap();
    let hash = rollcall::auth::hash_secret(&token);
    rollcall::repo::accounts::create_token(&st.pool, tester.id, "mine", &hash)
        .await
        .unwrap();
    for wrong in [None, Some(unknown.as_str())] {
        let answer = dial(&url, wrong).await.err();
        assert_eq!(answer, unauthorized, "{wrong:?}");
    }
    for (n, wrong) in [&key[..40], &token].into_iter().enumerate() {
        let bearer = (header::AUTHORIZATION, format!("Bearer {wrong}"));
        let status = ask(&st, &format!("203.0.113.{n}"), bearer).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{wrong}");
    }
    // The key belongs in the header: in the address it opens nothing.
    for address in [format!("{url}?key={key}"), format!("{url}/{key}")] {
        let answer = dial(&address, None).await.err();
        assert!(
            matches!(answer.map(|s| s.as_u16()), Some(401 | 404)),
            "{answer:?}"
        );
    }
    // Not as a cookie either.
    let cookie = (header::COOKIE, format!("rollcall_session={key}"));
    let status = ask(&st, "203.0.113.9", cookie).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    // A request with the key that isn't a WebSocket's gets no tunnel.
    let plain = Request::builder()
        .uri("/connector/tunnel")
        .header(header::AUTHORIZATION, format!("Bearer {key}"))
        .body(Body::empty())
        .unwrap();
    let answer = routes::api(st.clone()).oneshot(plain).await.unwrap();
    assert!(answer.status().is_client_error(), "{}", answer.status());
    assert!(!st.connectors.connected(id));

    // The real key works, until the connector is removed.
    let connector = fake_connector(&url, &key, Allow::default()).await;
    soon("connected", || st.connectors.connected(id)).await;
    connector.stop().await;
    let (status, _) = call(&admin, Method::DELETE, &format!("/connectors/{id}"), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(dial(&url, Some(&key)).await.err(), unauthorized);
    assert!(!st.connectors.connected(id));
}

#[tokio::test]
async fn removing_a_connector_closes_its_tunnel() {
    let (st, admin, id, key, url) = setup().await;
    let connector = fake_connector(&url, &key, Allow::default()).await;
    soon("connected", || st.connectors.connected(id)).await;

    let (status, _) = call(&admin, Method::DELETE, &format!("/connectors/{id}"), None).await;
    assert_eq!(status, StatusCode::OK);
    // At once: it isn't connected by the time the removal has answered.
    assert!(!st.connectors.connected(id));
    assert!(st.connectors.get(id).is_none());
    let (_, closed) = tokio::time::timeout(SOON, connector.closed())
        .await
        .expect("the tunnel was still open a second after the removal");
    let (code, _) = closed.expect("the tunnel ended without a close");
    assert_eq!(code, 1008);
}

/// The removal lands after the key was checked and before the connector has
/// said hello, when there is no tunnel yet for it to close.
#[tokio::test]
async fn a_connector_removed_while_it_shakes_hands_gets_no_tunnel() {
    let (st, admin, id, key, url) = setup().await;
    let mut socket = dial(&url, Some(&key)).await.unwrap();
    let (status, _) = call(&admin, Method::DELETE, &format!("/connectors/{id}"), None).await;
    assert_eq!(status, StatusCode::OK);
    socket.send(hello_frame(1)).await.unwrap();
    let closed = close_of(&mut socket).await;
    assert_eq!(closed.map(|(code, _)| code), Some(1008));
    assert!(!st.connectors.connected(id));
    assert!(st.connectors.get(id).is_none());
    assert!(st.connectors.lists().is_empty());
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(!st.connectors.connected(id));
}

/// The same with a restore that doesn't have the connector.
#[tokio::test]
async fn a_connector_restored_away_while_it_shakes_hands_gets_no_tunnel() {
    let st = state(test_db().await);
    let admin = signed_in(st.clone()).await;
    let nobody = routes::api(st.clone());
    let url = serve(st.clone()).await;
    let (status, file) = call(&admin, Method::POST, "/admin/backups", None).await;
    assert_eq!(status, StatusCode::CREATED, "{file}");
    let name = file["name"].as_str().unwrap().to_string();
    let (id, key) = paired_connector(&admin, &nobody, "Garage").await;
    let id: Uuid = id.parse().unwrap();

    let mut socket = dial(&url, Some(&key)).await.unwrap();
    let (status, r) = call(
        &admin,
        Method::POST,
        &format!("/admin/backups/{name}/restore"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{r}");
    socket.send(hello_frame(1)).await.unwrap();
    let closed = close_of(&mut socket).await;
    assert_eq!(closed.map(|(code, _)| code), Some(1008));
    assert!(!st.connectors.connected(id));
    assert!(st.connectors.get(id).is_none());
}

/// A key is good for one tunnel: only two connections of a connector may be
/// open without having said hello.
#[tokio::test]
async fn a_connector_holds_two_silent_connections_at_most() {
    let (st, admin, id, key, url) = setup().await;
    let nobody = routes::api(st.clone());
    let (_, other_key) = paired_connector(&admin, &nobody, "Garage").await;
    let too_many = tokio_tungstenite::tungstenite::http::StatusCode::TOO_MANY_REQUESTS;

    let mut first = dial(&url, Some(&key)).await.unwrap();
    let second = dial(&url, Some(&key)).await.unwrap();
    assert_eq!(dial(&url, Some(&key)).await.err(), Some(too_many));
    assert_eq!(dial(&url, Some(&key)).await.err(), Some(too_many));
    // Another connector isn't held up by it.
    let other = dial(&url, Some(&other_key)).await.unwrap();
    drop(other);

    // One says hello: there is room for one more to wait.
    first.send(hello_frame(1)).await.unwrap();
    soon("connected", || st.connectors.connected(id)).await;
    let third = dial(&url, Some(&key)).await.unwrap();
    assert_eq!(dial(&url, Some(&key)).await.err(), Some(too_many));
    // One goes away without a word: its place is free again.
    drop(second);
    let mut fourth = None;
    for _ in 0..100 {
        tokio::time::sleep(Duration::from_millis(10)).await;
        if let Ok(socket) = dial(&url, Some(&key)).await {
            fourth = Some(socket);
            break;
        }
    }
    assert!(fourth.is_some(), "a connection that went still counted");
    assert!(st.connectors.connected(id));
    drop(third);
}

/// A connector that comes again and again is told to wait: each time costs
/// a write and tells every open page.
#[tokio::test]
async fn a_connector_that_connects_too_often_is_told_to_wait() {
    let (st, admin, id, key, url) = setup().await;
    let nobody = routes::api(st.clone());
    let (other, other_key) = paired_connector(&admin, &nobody, "Garage").await;
    let other: Uuid = other.parse().unwrap();
    let too_many = tokio_tungstenite::tungstenite::http::StatusCode::TOO_MANY_REQUESTS;

    for _ in 0..10 {
        let connector = fake_connector(&url, &key, Allow::default()).await;
        soon("connected", || st.connectors.connected(id)).await;
        connector.stop().await;
        soon("gone", || !st.connectors.connected(id)).await;
    }
    assert_eq!(dial(&url, Some(&key)).await.err(), Some(too_many));
    assert!(!st.connectors.connected(id));
    // It is this connector that waits, not the address it comes from.
    let connector = fake_connector(&url, &other_key, Allow::default()).await;
    soon("the other connected", || st.connectors.connected(other)).await;
    connector.stop().await;
}

/// A connector that keeps coming, whatever it is told, is refused each time
/// and gets one line in the log for it, not one a try.
#[tokio::test]
async fn a_connector_that_is_refused_again_and_again_is_logged_once() {
    let (_st, _admin, id, key, url) = setup().await;
    let too_many = tokio_tungstenite::tungstenite::http::StatusCode::TOO_MANY_REQUESTS;

    #[derive(Clone, Default)]
    struct Kept(Arc<std::sync::Mutex<Vec<u8>>>);
    impl std::io::Write for Kept {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let log = Kept::default();
    let writer = log.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::INFO)
        .with_ansi(false)
        .with_writer(move || writer.clone())
        .finish();
    {
        // The test's runtime has one thread, so the server logs here too.
        let _on = tracing::subscriber::set_default(subscriber);
        // Two that say nothing, then every further one is refused.
        let _first = dial(&url, Some(&key)).await.unwrap();
        let _second = dial(&url, Some(&key)).await.unwrap();
        for _ in 0..20 {
            assert_eq!(dial(&url, Some(&key)).await.err(), Some(too_many));
        }
        // And when it has come too often, that is refused without
        // another line.
        drop((_first, _second));
        let mut refused = 0;
        for _ in 0..40 {
            match dial(&url, Some(&key)).await {
                Ok(socket) => drop(socket),
                Err(status) => {
                    assert_eq!(status, too_many);
                    refused += 1;
                }
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        assert!(refused >= 20, "only {refused} were refused");
    }
    let log = String::from_utf8(log.0.lock().unwrap().clone()).unwrap();
    let lines = |what: &str| log.lines().filter(|l| l.contains(what)).count();
    let said = lines("haven't said hello") + lines("connects too often");
    assert_eq!(said, 1, "{log}");
    assert!(log.contains(&id.to_string()), "{log}");
    assert!(!log.contains("rch_"), "{log}");
}

/// A connector that is connected and comes again saying the same about
/// itself only changed tunnels: nothing is written and no page is told.
#[tokio::test]
async fn a_connector_that_only_changes_tunnels_tells_nobody() {
    let (st, admin, id, key, url) = setup().await;
    let mut events = st.events.subscribe();
    let first = fake_connector(&url, &key, Allow::default()).await;
    soon("connected", || st.connectors.connected(id)).await;
    told(&mut events, "it came").await;
    let before = shown(&admin, id).await;

    let second = fake_connector(&url, &key, Allow::default()).await;
    let (_, closed) = tokio::time::timeout(SOON, first.closed()).await.unwrap();
    assert_eq!(closed.map(|(code, _)| code), Some(1008));
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(st.connectors.connected(id));
    while let Ok(change) = events.try_recv() {
        assert_ne!(change.topic, "connectors", "the pages were told of nothing");
    }
    let after = shown(&admin, id).await;
    assert_eq!(after, before);

    // When it goes, that is news.
    second.stop().await;
    told(&mut events, "it went").await;
    assert_ne!(
        shown(&admin, id).await["last_seen_at"],
        before["last_seen_at"]
    );
}

/// Wrong keys are counted for each address: after five in ten minutes a
/// wrong key is told to wait. A right key is never held up by them.
#[tokio::test]
async fn wrong_keys_are_rate_limited_and_a_right_one_never() {
    let (st, _admin, id, key, url) = setup().await;
    let http = |code: u16| tokio_tungstenite::tungstenite::http::StatusCode::from_u16(code).ok();
    for n in 0..8 {
        let wrong = rollcall::auth::new_connector_key();
        let answer = dial(&url, Some(&wrong)).await.err();
        assert_eq!(answer, http(if n < 5 { 401 } else { 429 }), "{n}");
    }
    assert_eq!(dial(&url, None).await.err(), http(429));
    // The right key still connects, from the same address.
    let connector = fake_connector(&url, &key, Allow::default()).await;
    soon("connected", || st.connectors.connected(id)).await;
    connector.stop().await;
}

#[tokio::test]
async fn a_second_tunnel_replaces_the_first() {
    let (st, _admin, id, key, url) = setup().await;
    let first = fake_connector_as(
        &url,
        &key,
        Allow::default(),
        common::fake_connector::hello("1"),
    )
    .await;
    soon("connected", || st.connectors.connected(id)).await;
    let mut events = st.events.subscribe();
    let second = fake_connector_as(
        &url,
        &key,
        Allow::default(),
        common::fake_connector::hello("2"),
    )
    .await;

    let (_, closed) = tokio::time::timeout(SOON, first.closed())
        .await
        .expect("the first tunnel was still open a second after the second came");
    assert_eq!(closed.map(|(code, _)| code), Some(1008));
    soon("the second", || {
        st.connectors
            .get(id)
            .is_some_and(|mux| mux.hello().version == "2")
    })
    .await;
    // The first one's end doesn't take the second one off the list.
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(st.connectors.connected(id));
    assert_eq!(st.connectors.get(id).unwrap().hello().version, "2");
    assert!(!st.connectors.get(id).unwrap().is_gone());
    told(&mut events, "it came again").await;
    second.stop().await;
    soon("gone", || !st.connectors.connected(id)).await;
}

#[tokio::test]
async fn an_old_protocol_is_told_to_update() {
    let (st, admin, id, key, url) = setup().await;
    for protocol in [0, 2, 700] {
        let mut socket = dial(&url, Some(&key)).await.unwrap();
        socket.send(hello_frame(protocol)).await.unwrap();
        let closed = close_of(&mut socket).await;
        assert_eq!(closed, Some((1002, NEEDS_UPDATE.to_string())), "{protocol}");
        assert!(!st.connectors.connected(id));
    }
    assert_eq!(shown(&admin, id).await["connected"], json!(false));

    // Something that isn't a hello at all gets no tunnel either.
    let mut socket = dial(&url, Some(&key)).await.unwrap();
    socket
        .send(Message::Binary(vec![9, 0, 0, 0, 1].into()))
        .await
        .unwrap();
    let closed = close_of(&mut socket).await;
    assert_eq!(closed.map(|(code, _)| code), Some(1002));
    assert!(!st.connectors.connected(id));
}

#[tokio::test]
async fn a_silent_connector_is_gone_after_the_timeout() {
    let (st, admin, id, key, url) = setup().await;
    let nobody = routes::api(st.clone());
    let (quiet, quiet_key) = paired_connector(&admin, &nobody, "Garage").await;
    let quiet: Uuid = quiet.parse().unwrap();
    // A ping every 50 ms, and gone after 300 ms with nothing heard.
    st.connectors
        .set_patience(Duration::from_millis(50), Duration::from_millis(300));

    // One that answers its pings and has nothing else to say stays.
    let alive = fake_connector(&url, &quiet_key, Allow::default()).await;
    // One that shook hands and then stopped listening and answering.
    let mut silent = dial(&url, Some(&key)).await.unwrap();
    silent.send(hello_frame(1)).await.unwrap();
    let welcome = silent.next().await.unwrap().unwrap();
    assert_eq!(
        Frame::decode(&welcome.into_data()).unwrap(),
        Frame::Welcome { protocol: 1 }
    );
    soon("both connected", || {
        st.connectors.connected(id) && st.connectors.connected(quiet)
    })
    .await;

    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(st.connectors.connected(id), "gone before the timeout");
    soon("the silent one gone", || !st.connectors.connected(id)).await;
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert!(
        st.connectors.connected(quiet),
        "the one that answers went too"
    );
    assert_eq!(shown(&admin, id).await["connected"], json!(false));
    assert_eq!(shown(&admin, quiet).await["connected"], json!(true));
    alive.stop().await;
}

/// A tunnel that is on the list of the connected ones while its key is
/// still being looked up again: every connection of the pool is held, so
/// the lookup waits until one is let go. The connector's id, its socket, and
/// the held connections.
async fn waiting_for_its_key() -> (
    AppState,
    Uuid,
    common::fake_connector::Socket,
    Vec<rollcall::db::Tx>,
) {
    let (st, _, id, key, url) = setup().await;
    let mut socket = dial(&url, Some(&key)).await.unwrap();
    let mut held = Vec::new();
    for _ in 0..st.pool.pool_stats().2 {
        held.push(st.pool.begin().await.unwrap());
    }
    socket.send(hello_frame(1)).await.unwrap();
    soon("on the list", || st.connectors.connected(id)).await;
    (st, id, socket, held)
}

/// A restore closes every tunnel while one still waits for its key to be
/// looked up again, and the backup doesn't have that key. The connector is
/// told of the restore, not that it was removed.
#[tokio::test]
async fn a_restore_while_the_key_is_looked_up_says_so() {
    let (st, id, mut socket, mut held) = waiting_for_its_key().await;
    let mut restore = held.pop().unwrap();
    let gone = rollcall::db::q("DELETE FROM helpers WHERE id = $1").bind(id);
    assert_eq!(restore.run(gone).await.unwrap(), 1);
    st.connectors.close_all();
    // Only now can the lookup go on, and it finds nothing.
    restore.commit().await.unwrap();
    let closed = close_of(&mut socket).await;
    assert_eq!(closed.map(|(code, _)| code), Some(1012));
    assert!(!st.connectors.connected(id));
}

/// The same when the lookup fails.
#[tokio::test]
async fn a_restore_while_the_key_lookup_fails_says_so() {
    let (st, id, mut socket, held) = waiting_for_its_key().await;
    st.connectors.close_all();
    // A closed pool gives the lookup an error. Closing it waits for the
    // held connections, so that is done beside the test.
    let pool = st.pool.clone();
    let closing = tokio::spawn(async move { pool.close().await });
    let closed = close_of(&mut socket).await;
    assert_eq!(closed.map(|(code, _)| code), Some(1012));
    assert!(!st.connectors.connected(id));
    drop(held);
    closing.await.unwrap();
}

#[tokio::test]
async fn a_restore_without_the_key_closes_the_tunnel() {
    let st = state(test_db().await);
    let admin = signed_in(st.clone()).await;
    let nobody = routes::api(st.clone());
    let url = serve(st.clone()).await;
    // One connector is in the backup; the other is added after it.
    let (kept, kept_key) = paired_connector(&admin, &nobody, "Workshop").await;
    let (status, file) = call(&admin, Method::POST, "/admin/backups", None).await;
    assert_eq!(status, StatusCode::CREATED, "{file}");
    let name = file["name"].as_str().unwrap().to_string();
    let (later, later_key) = paired_connector(&admin, &nobody, "Garage").await;
    let (kept, later): (Uuid, Uuid) = (kept.parse().unwrap(), later.parse().unwrap());

    let in_backup = fake_connector(&url, &kept_key, Allow::default()).await;
    let since = fake_connector(&url, &later_key, Allow::default()).await;
    soon("connected", || {
        st.connectors.connected(kept) && st.connectors.connected(later)
    })
    .await;
    // On the list, a tunnel still has its key looked up once more. What the
    // connector said it is is kept after that, so these two are past it: a
    // lookup that only runs once the restore is saved finds no key.
    for id in [kept, later] {
        let until = tokio::time::Instant::now() + Duration::from_secs(10);
        while shown(&admin, id).await["version"].is_null() {
            assert!(tokio::time::Instant::now() < until, "{id} said nothing");
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }

    let (status, r) = call(
        &admin,
        Method::POST,
        &format!("/admin/backups/{name}/restore"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{r}");
    // Every tunnel is closed by the time the restore has answered: the
    // connectors in it are whoever the backup says.
    assert!(!st.connectors.connected(later));
    assert!(!st.connectors.connected(kept));
    for connector in [since, in_backup] {
        let (_, closed) = tokio::time::timeout(SOON, connector.closed())
            .await
            .expect("a tunnel was still open a second after the restore");
        // Not the code a removed connector gets: this one should try again.
        assert_eq!(closed.map(|(code, _)| code), Some(1012));
    }
    // The one whose key the backup doesn't have can't come back.
    let unauthorized = tokio_tungstenite::tungstenite::http::StatusCode::UNAUTHORIZED;
    assert_eq!(dial(&url, Some(&later_key)).await.err(), Some(unauthorized));
    // The one it has connects again.
    let again = fake_connector(&url, &kept_key, Allow::default()).await;
    soon("connected again", || st.connectors.connected(kept)).await;
    again.stop().await;
}

/// A connector removed since a backup was made doesn't come back with it: its
/// key may have been revoked because it leaked. The restore drops it as a
/// removal would, and its printers lose their connector. A connector that wasn't
/// removed comes back as usual.
#[tokio::test]
async fn a_restore_doesnt_bring_back_a_removed_connector() {
    use super::connectors::{bambu_printer, through};
    use rollcall::repo::{connections, connectors};
    let st = state(test_db().await);
    let admin = signed_in(st.clone()).await;
    let nobody = routes::api(st.clone());
    let url = serve(st.clone()).await;
    let (gone, gone_key) = paired_connector(&admin, &nobody, "Workshop").await;
    let (kept, kept_key) = paired_connector(&admin, &nobody, "Garage").await;
    let (gone, kept): (Uuid, Uuid) = (gone.parse().unwrap(), kept.parse().unwrap());
    let printer = bambu_printer(&admin, "X1C").await;
    let elsewhere = bambu_printer(&admin, "P1S").await;
    through(&st.pool, printer, gone).await;
    through(&st.pool, elsewhere, kept).await;
    let (status, file) = call(&admin, Method::POST, "/admin/backups", None).await;
    assert_eq!(status, StatusCode::CREATED, "{file}");
    let name = file["name"].as_str().unwrap().to_string();

    let (status, body) = call(&admin, Method::DELETE, &format!("/connectors/{gone}"), None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, r) = call(
        &admin,
        Method::POST,
        &format!("/admin/backups/{name}/restore"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{r}");

    // Only the one that wasn't removed is listed, and only its key works.
    let (status, list) = call(&admin, Method::GET, "/connectors", None).await;
    assert_eq!(status, StatusCode::OK, "{list}");
    let ids: Vec<_> = list.as_array().unwrap().iter().map(|h| &h["id"]).collect();
    assert_eq!(ids, vec![&json!(kept.to_string())]);
    let gone_hash = rollcall::auth::hash_secret(&gone_key);
    assert!(
        connectors::by_key(&st.pool, &gone_hash)
            .await
            .unwrap()
            .is_none()
    );
    let unauthorized = tokio_tungstenite::tungstenite::http::StatusCode::UNAUTHORIZED;
    assert_eq!(dial(&url, Some(&gone_key)).await.err(), Some(unauthorized));
    let again = fake_connector(&url, &kept_key, Allow::default()).await;
    soon("connected again", || st.connectors.connected(kept)).await;
    again.stop().await;

    // The printer that went through it is off and has lost its connector, as
    // a removal leaves it; whether it was on in the backup is kept.
    let c = connections::get(&st.pool, printer).await.unwrap().unwrap();
    assert_eq!(
        (c.enabled, c.connector_id, c.connector_removed),
        (false, None, true)
    );
    assert!(c.enabled_before_removal, "{c:?}");
    let c = connections::get(&st.pool, elsewhere)
        .await
        .unwrap()
        .unwrap();
    assert_eq!((c.enabled, c.connector_id), (true, Some(kept)));

    // Its key is still remembered after the restore: a second restore of
    // the same backup drops it again.
    let (status, r) = call(
        &admin,
        Method::POST,
        &format!("/admin/backups/{name}/restore"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{r}");
    assert!(
        connectors::by_key(&st.pool, &gone_hash)
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        connectors::by_key(&st.pool, &rollcall::auth::hash_secret(&kept_key))
            .await
            .unwrap()
            .is_some()
    );
}

#[tokio::test]
async fn the_connectors_list_reaches_the_server() {
    let (st, admin, id, key, url) = setup().await;
    assert!(st.connectors.lists().is_empty());
    let mut x1c = entry("bambu", "192.168.1.50", &[8883, FTPS]);
    x1c.name = Some("X1C".into());
    x1c.serial = Some("01S00A123456789".into());
    x1c.model = Some("X1 Carbon".into());
    let voron = entry("moonraker", "voron.local", &[7125]);
    let listed = Allow {
        entries: vec![
            x1c.clone(),
            // Kinds Rollcall doesn't know, and addresses that aren't one.
            entry("teapot", "192.168.1.51", &[80]),
            entry("Bambu", "192.168.1.52", &[8883]),
            entry("moonraker", "192.168.1.53/../admin", &[80]),
            entry("moonraker", "user@192.168.1.54", &[80]),
            entry("moonraker", "two words", &[80]),
            entry("moonraker", "192.168.1.55:8080", &[80]),
            entry("moonraker", "-dash.local", &[80]),
            entry("moonraker", "bücher.local", &[80]),
            // No port to connect to.
            entry("octoprint", "192.168.1.56", &[]),
            entry("octoprint", "192.168.1.57", &[0]),
            voron.clone(),
            // Listed twice.
            voron.clone(),
        ],
    };
    let connector = fake_connector(&url, &key, listed.clone()).await;
    soon("the list", || {
        st.connectors
            .lists()
            .first()
            .is_some_and(|l| !l.2.is_empty())
    })
    .await;
    let lists = st.connectors.lists();
    assert_eq!(lists.len(), 1);
    assert_eq!((lists[0].0, lists[0].1.as_str()), (id, "Workshop"));
    assert_eq!(lists[0].2, vec![x1c.clone(), voron.clone()]);

    // The same list again changes nothing, and wakes nobody.
    let mut changed = st.connectors.changed();
    changed.borrow_and_update();
    connector.set_list(listed);
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(!changed.has_changed().unwrap());

    // Another list does.
    let prusa = entry("prusalink", "fd00::1", &[80]);
    connector.set_list(Allow {
        entries: vec![voron.clone(), prusa.clone()],
    });
    tokio::time::timeout(SOON, changed.changed())
        .await
        .expect("a new list woke nobody")
        .unwrap();
    assert_eq!(st.connectors.lists()[0].2, vec![voron, prusa]);

    // The list goes under the name the connector has now.
    let (status, _) = call(
        &admin,
        Method::PATCH,
        &format!("/connectors/{id}"),
        Some(json!({"name": "Garage"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(st.connectors.lists()[0].1, "Garage");

    // It goes with the connector, which wakes who was waiting too.
    changed.borrow_and_update();
    connector.stop().await;
    tokio::time::timeout(SOON, changed.changed())
        .await
        .expect("the Rollcall Connector's going woke nobody")
        .unwrap();
    assert!(st.connectors.lists().is_empty());
}

#[tokio::test]
async fn a_message_that_is_too_large_ends_the_tunnel() {
    let (st, _admin, id, key, url) = setup().await;
    let mut socket = dial(&url, Some(&key)).await.unwrap();
    socket.send(hello_frame(1)).await.unwrap();
    soon("connected", || st.connectors.connected(id)).await;
    // Text and other messages that aren't frames are passed over.
    socket.send(Message::Text("hello".into())).await.unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(st.connectors.connected(id));
    // One byte more than a frame can be. The WebSocket itself refuses it,
    // as it starts to arrive: the tunnel never sees it, so this isn't the
    // close a frame that breaks the protocol gets.
    let _ = socket
        .send(Message::Binary(vec![7; 64 * 1024 + 1].into()))
        .await;
    soon("gone", || !st.connectors.connected(id)).await;
    let closed = close_of(&mut socket).await;
    assert_eq!(closed.map(|(code, _)| code), Some(1009));
}

#[tokio::test]
async fn a_frame_that_isnt_one_ends_the_tunnel() {
    let (st, _admin, id, key, url) = setup().await;
    let mut socket = dial(&url, Some(&key)).await.unwrap();
    socket.send(hello_frame(1)).await.unwrap();
    soon("connected", || st.connectors.connected(id)).await;
    socket
        .send(Message::Binary(vec![200, 1, 2].into()))
        .await
        .unwrap();
    let closed = close_of(&mut socket).await;
    assert_eq!(closed.map(|(code, _)| code), Some(1002));
    assert!(!st.connectors.connected(id));
}

#[tokio::test]
async fn shutting_down_closes_every_tunnel() {
    let (st, admin, id, key, url) = setup().await;
    let mut events = st.events.subscribe();
    let connector: FakeConnector = fake_connector(&url, &key, Allow::default()).await;
    soon("connected", || st.connectors.connected(id)).await;
    told(&mut events, "it came").await;
    let before = shown(&admin, id).await;
    tokio::time::sleep(Duration::from_millis(20)).await;
    tokio::time::timeout(Duration::from_secs(5), st.connectors.shut_down())
        .await
        .expect("shutting down waited for more than 5 seconds");
    assert!(!st.connectors.connected(id));
    // It was here until Rollcall stopped, and that is kept.
    let after = shown(&admin, id).await;
    assert_ne!(after["last_seen_at"], before["last_seen_at"]);
    let (_, closed) = tokio::time::timeout(SOON, connector.closed())
        .await
        .unwrap();
    assert_eq!(closed.map(|(code, _)| code), Some(1001));
    // One that comes while Rollcall is going down is sent away the same way.
    let mut socket = dial(&url, Some(&key)).await.unwrap();
    socket.send(hello_frame(1)).await.unwrap();
    let closed = close_of(&mut socket).await;
    assert_eq!(closed.map(|(code, _)| code), Some(1001));
    assert!(!st.connectors.connected(id));
}

/// Rollcall reaches an address on the connector's list through the tunnel,
/// and no other.
#[tokio::test]
async fn a_stream_reaches_what_the_connector_lists() {
    let (st, _admin, id, key, url) = setup().await;
    let printer = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = printer.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((mut io, _)) = printer.accept().await {
            tokio::spawn(async move {
                let mut buf = [0u8; 64];
                while let Ok(n) = io.read(&mut buf).await {
                    if n == 0 || io.write_all(&buf[..n]).await.is_err() {
                        break;
                    }
                }
            });
        }
    });
    let allow = Allow::hosts(&[("127.0.0.1", &[port])]);
    let connector = fake_connector(&url, &key, allow).await;
    soon("connected", || st.connectors.connected(id)).await;
    let mux = st.connectors.get(id).unwrap();

    let mut stream = mux.open("127.0.0.1", port).await.unwrap();
    stream.write_all(b"M105").await.unwrap();
    let mut back = [0u8; 4];
    stream.read_exact(&mut back).await.unwrap();
    assert_eq!(&back, b"M105");

    let other = if port == 65535 { port - 1 } else { port + 1 };
    for (host, port) in [("127.0.0.1", other), ("localhost", port)] {
        let refused = mux.open(host, port).await.unwrap_err();
        // For not being on its list, which is what it says.
        let not_listed = rollcall::tunnel::frame::RefusalCode::NotListed;
        assert!(
            matches!(&refused, OpenError::Refused(r) if r.code == not_listed),
            "{refused:?}"
        );
    }

    // With the tunnel, its streams go.
    connector.stop().await;
    soon("gone", || !st.connectors.connected(id)).await;
    assert!(mux.is_gone());
    assert!(stream.read(&mut back).await.is_err());
    assert_eq!(
        mux.open("127.0.0.1", port).await.unwrap_err(),
        OpenError::Gone
    );
}

/// The fake connector's rule for a Bambu Lab printer's file transfers.
#[test]
fn the_fake_connector_allows_ftps_data_ports_only_during_a_transfer() {
    let allow = Allow {
        entries: vec![
            entry("bambu", "192.168.1.50", &[8883, FTPS]),
            entry("moonraker", "192.168.1.60", &[7125]),
        ],
    };
    assert!(allow.permits("192.168.1.50", 8883, false));
    assert!(allow.permits("192.168.1.50", FTPS, false));
    assert!(!allow.permits("192.168.1.50", 2024, false));
    assert!(allow.permits("192.168.1.50", 2024, true));
    assert!(allow.permits("192.168.1.50", 1024, true));
    // Never a port below 1024, another address, or one without FTPS.
    assert!(!allow.permits("192.168.1.50", 80, true));
    assert!(!allow.permits("192.168.1.51", 2024, true));
    assert!(!allow.permits("192.168.1.60", 2024, true));
    assert!(allow.permits("192.168.1.60", 7125, false));
}

/// Everything logged while a connector connects, at the most detailed level,
/// by the whole server as it is served: its key is not in it.
#[tokio::test]
async fn the_key_is_not_logged_by_the_tunnel() {
    let st = state(test_db().await);
    let admin = signed_in(st.clone()).await;
    let nobody = routes::api(st.clone());
    let (id, key) = paired_connector(&admin, &nobody, "Workshop").await;
    let id: Uuid = id.parse().unwrap();
    let config = rollcall::config::Config {
        setup_code_path: None,
        status_path: None,
        database_url: String::new(),
        database_max_connections: None,
        bind_addr: String::new(),
        static_dir: None,
        cors_origin: None,
        trusted_proxies: Default::default(),
        base_path: "/rollcall".into(),
        public_url: None,
        update_check: false,
        hosted: false,
        exchange_rates_url: rollcall::repo::rates::DEFAULT_URL.into(),
        frame_ancestors: rollcall::config::DEFAULT_FRAME_ANCESTORS.into(),
        scraper: ScraperConfig::default(),
        llm: None,
        upload_dir: test_upload_dir(),
        backup_dir: test_upload_dir(),
        library_dir: test_upload_dir().join("library"),
        catalog: Default::default(),
        ocr: Default::default(),
    };
    let server = routes::router(st.clone(), &config, None);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        axum::serve(
            listener,
            server.into_make_service_with_connect_info::<std::net::SocketAddr>(),
        )
        .await
        .unwrap();
    });
    let url = format!("ws://127.0.0.1:{port}/rollcall/api/connector/tunnel");

    #[derive(Clone, Default)]
    struct Kept(Arc<std::sync::Mutex<Vec<u8>>>);
    impl std::io::Write for Kept {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let log = Kept::default();
    let writer = log.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .with_ansi(false)
        .with_writer(move || writer.clone())
        .finish();
    {
        // The test's runtime has one thread, so the server's tasks log
        // here too.
        let _on = tracing::subscriber::set_default(subscriber);
        let connector = fake_connector(&url, &key, Allow::default()).await;
        soon("connected", || st.connectors.connected(id)).await;
        connector.stop().await;
        soon("gone", || !st.connectors.connected(id)).await;
        // A key that is wrong, and the right one where it doesn't belong.
        let wrong = rollcall::auth::new_connector_key();
        assert!(dial(&url, Some(&wrong)).await.is_err());
        assert!(dial(&format!("{url}?key={key}"), None).await.is_err());
        let again = fake_connector(&url, &key, Allow::default()).await;
        soon("connected", || st.connectors.connected(id)).await;
        let (status, _) = call(&admin, Method::DELETE, &format!("/connectors/{id}"), None).await;
        assert_eq!(status, StatusCode::OK);
        let (ended, _) = again.closed().await;
        assert!(!matches!(ended, Ended::Stopped), "{ended:?}");
    }
    let log = String::from_utf8(log.0.lock().unwrap().clone()).unwrap();
    // Something was logged: the request and the connector's coming and going.
    assert!(log.contains("/rollcall/api/connector/tunnel"), "{log}");
    assert!(log.contains(&id.to_string()), "{log}");
    assert!(!log.contains(&key), "the log has the key");
    assert!(!log.contains(key.strip_prefix("rch_").unwrap()), "{log}");
    assert!(!log.contains("rch_"), "{log}");
}
