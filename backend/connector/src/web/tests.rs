use super::*;
use crate::state::Store;
use crate::state::tests::Dir;
use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::{Request, StatusCode, header};
use axum::response::Response;
use serde_json::{Value, json};
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use tower::ServiceExt;
use tracing::subscriber::DefaultGuard;
use tracing_subscriber::fmt::MakeWriter;

/// What the connector logged while a test ran.
#[derive(Clone, Default)]
pub(crate) struct Logs(Arc<Mutex<Vec<u8>>>);

impl std::io::Write for Logs {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl<'a> MakeWriter<'a> for Logs {
    type Writer = Logs;
    fn make_writer(&'a self) -> Logs {
        self.clone()
    }
}

impl Logs {
    /// Everything at every level, to this test's thread.
    pub(crate) fn capture() -> (Logs, DefaultGuard) {
        let logs = Logs::default();
        let subscriber = tracing_subscriber::fmt()
            .with_max_level(tracing::Level::TRACE)
            .with_writer(logs.clone())
            .with_ansi(false)
            .finish();
        (logs.clone(), tracing::subscriber::set_default(subscriber))
    }

    pub(crate) fn text(&self) -> String {
        String::from_utf8(self.0.lock().unwrap().clone()).unwrap()
    }

    /// Each setup code logged.
    fn codes(&self) -> Vec<String> {
        let shape = regex::Regex::new(
            r"setup code ([2-9A-HJ-NP-Z]{4}-[2-9A-HJ-NP-Z]{4}-[2-9A-HJ-NP-Z]{4})\b",
        )
        .unwrap();
        shape
            .captures_iter(&self.text())
            .map(|c| c[1].to_owned())
            .collect()
    }
}

pub(crate) const HOME: &str = "192.168.1.20:50000";
const PASSWORD: &str = "correct horse battery";
const SCRIPT: &str = "document.documentElement.dataset.mode = 'dark';";

/// A connector's page, as at its first start.
pub(crate) struct Page {
    pub(crate) dir: Dir,
    _ui: Dir,
    pub(crate) store: Arc<Store>,
    pub(crate) app: axum::Router,
    code: String,
    pub(crate) logs: Logs,
    _guard: DefaultGuard,
}

fn ui() -> Dir {
    let ui = Dir::new();
    std::fs::create_dir_all(ui.0.join("_app/immutable")).unwrap();
    std::fs::write(
        ui.0.join("index.html"),
        format!("<!doctype html><script>{SCRIPT}</script><script src=\"/_app/a.js\"></script>"),
    )
    .unwrap();
    std::fs::write(ui.0.join("_app/immutable/a.js"), "console.log(1)").unwrap();
    ui
}

fn page() -> Page {
    page_with(None, Api::new)
}

/// A connector's page on `store` (a new one when none), with the API `api`
/// makes from it and a tunnel that isn't paired.
pub(crate) fn page_with(
    store: Option<Arc<Store>>,
    api: impl FnOnce(Arc<Store>, tokio::sync::watch::Receiver<crate::link::LinkStatus>) -> Api,
) -> Page {
    let (logs, guard) = Logs::capture();
    let dir = Dir::new();
    let ui = ui();
    let store = store.unwrap_or_else(|| Arc::new(Store::open(&dir.0).unwrap()));
    let auth = Auth::new(store.clone()).unwrap();
    let status = tokio::sync::watch::channel(crate::link::LinkStatus::Unpaired).1;
    let app = app(auth, api(store.clone(), status), &ui.0);
    let codes = logs.codes();
    assert_eq!(codes.len(), 1, "{}", logs.text());
    Page {
        dir,
        _ui: ui,
        store,
        app,
        code: codes[0].clone(),
        logs,
        _guard: guard,
    }
}

/// A request as the connector's page sends one, from `from`.
pub(crate) fn request(
    method: &str,
    uri: &str,
    body: Option<Value>,
    cookie: Option<&str>,
) -> Request<Body> {
    request_from(method, uri, body, cookie, HOME, true)
}

pub(crate) fn request_from(
    method: &str,
    uri: &str,
    body: Option<Value>,
    cookie: Option<&str>,
    from: &str,
    marked: bool,
) -> Request<Body> {
    let mut builder = Request::builder().method(method).uri(uri);
    if marked {
        builder = builder.header("x-requested-with", "rollcall-connector");
    }
    if let Some(cookie) = cookie {
        builder = builder.header(header::COOKIE, cookie);
    }
    let mut request = match body {
        Some(body) => builder
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string())),
        None => builder.body(Body::empty()),
    }
    .unwrap();
    let from: SocketAddr = from.parse().unwrap();
    request.extensions_mut().insert(ConnectInfo(from));
    request
}

pub(crate) async fn send(app: &axum::Router, request: Request<Body>) -> Response {
    app.clone().oneshot(request).await.unwrap()
}

pub(crate) async fn json_of(response: Response) -> Value {
    let bytes = axum::body::to_bytes(response.into_body(), 1 << 20)
        .await
        .unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

pub(crate) async fn message(response: Response) -> String {
    json_of(response).await["error"]["message"]
        .as_str()
        .unwrap()
        .to_owned()
}

/// The `name=value` of the session cookie a response sets.
fn cookie(response: &Response) -> String {
    let set = response
        .headers()
        .get(header::SET_COOKIE)
        .expect("a cookie")
        .to_str()
        .unwrap();
    set.split(';').next().unwrap().to_owned()
}

impl Page {
    /// Sets the password with the logged code: the cookie it signs in with.
    pub(crate) async fn set_up(&self) -> String {
        let response = send(
            &self.app,
            request(
                "POST",
                "/api/setup",
                Some(json!({ "code": self.code, "password": PASSWORD })),
                None,
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::NO_CONTENT);
        cookie(&response)
    }

    async fn login(&self, password: &str, from: &str) -> Response {
        send(
            &self.app,
            request_from(
                "POST",
                "/api/login",
                Some(json!({ "password": password })),
                None,
                from,
                true,
            ),
        )
        .await
    }

    async fn session(&self, cookie: Option<&str>) -> Value {
        json_of(send(&self.app, request("GET", "/api/session", None, cookie)).await).await
    }
}

#[tokio::test]
async fn first_start_logs_a_setup_code_once() {
    let page = page();
    // The shape Rollcall's own code has, and only its hash is kept.
    let state = std::fs::read_to_string(page.dir.0.join(crate::state::STATE_FILE)).unwrap();
    assert!(!state.contains(&page.code), "{state}");
    assert!(page.store.get().setup_code_hash.is_some());
    assert_eq!(
        page.session(None).await,
        json!({ "setup_needed": true, "signed_in": false })
    );

    // Restarted before the password was set: a new code, and the old one
    // no longer works.
    let (logs, guard) = Logs::capture();
    let auth = Auth::new(page.store.clone()).unwrap();
    let codes = logs.codes();
    assert_eq!(codes.len(), 1, "{}", logs.text());
    assert_ne!(codes[0], page.code);
    let status = tokio::sync::watch::channel(crate::link::LinkStatus::Unpaired).1;
    let app = app(auth, Api::new(page.store.clone(), status), &page._ui.0);
    let old = send(
        &app,
        request(
            "POST",
            "/api/setup",
            Some(json!({ "code": page.code, "password": PASSWORD })),
            None,
        ),
    )
    .await;
    assert_eq!(old.status(), StatusCode::UNAUTHORIZED);
    let new = send(
        &app,
        request(
            "POST",
            "/api/setup",
            Some(json!({ "code": codes[0], "password": PASSWORD })),
            None,
        ),
    )
    .await;
    assert_eq!(new.status(), StatusCode::NO_CONTENT);
    // Used: gone.
    assert_eq!(page.store.get().setup_code_hash, None);
    drop(guard);

    // Once a password is set, a start logs no code.
    let (logs, _guard) = Logs::capture();
    let store = Arc::new(Store::open(&page.dir.0).unwrap());
    let _auth = Auth::new(store.clone()).unwrap();
    assert!(!logs.text().contains("setup code"), "{}", logs.text());
    assert_eq!(store.get().setup_code_hash, None);
}

#[tokio::test]
async fn setup_needs_the_code_and_12_characters() {
    let page = page();
    let setup = |code: String, password: &str| {
        request(
            "POST",
            "/api/setup",
            Some(json!({ "code": code, "password": password })),
            None,
        )
    };
    let wrong = send(&page.app, setup("2222-3333-4444".into(), PASSWORD)).await;
    assert_eq!(wrong.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(
        message(wrong).await,
        "That setup code isn't right. It's in the container's log."
    );
    let short = send(&page.app, setup(page.code.clone(), "eleven char")).await;
    assert_eq!(short.status(), StatusCode::BAD_REQUEST);
    assert_eq!(message(short).await, "Use at least 12 characters.");
    assert!(page.store.get().password_hash.is_none());

    // The code as people type it.
    let typed = page.code.to_lowercase().replace('-', " ");
    let done = send(&page.app, setup(typed, PASSWORD)).await;
    assert_eq!(done.status(), StatusCode::NO_CONTENT);
    let hash = page.store.get().password_hash.unwrap();
    assert!(hash.starts_with("$argon2id$"), "{hash}");
    assert!(!hash.contains(PASSWORD));
    let signed_in = cookie(&done);
    assert_eq!(
        page.session(Some(&signed_in)).await,
        json!({ "setup_needed": false, "signed_in": true })
    );
    // Once only.
    let again = send(&page.app, setup(page.code.clone(), "another long password")).await;
    assert_eq!(again.status(), StatusCode::CONFLICT);
    assert_eq!(
        page.login(PASSWORD, HOME).await.status(),
        StatusCode::NO_CONTENT
    );
}

#[tokio::test]
async fn login_rate_limited_after_5() {
    let page = page();
    page.set_up().await;
    for _ in 0..5 {
        let response = page.login("not the password", HOME).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(message(response).await, "That password isn't right.");
    }
    // Even the right password, until the ten minutes are over.
    let held = page.login(PASSWORD, HOME).await;
    assert_eq!(held.status(), StatusCode::TOO_MANY_REQUESTS);
    let wait: u64 = held.headers()[header::RETRY_AFTER]
        .to_str()
        .unwrap()
        .parse()
        .unwrap();
    assert!((1..=600).contains(&wait), "{wait}");
    // Another address isn't held up, and a sign-in that works isn't
    // counted.
    for _ in 0..8 {
        let other = page.login(PASSWORD, "192.168.1.21:50000").await;
        assert_eq!(other.status(), StatusCode::NO_CONTENT);
    }

    // Wrong setup codes count toward the same limit.
    let page = self::page();
    for _ in 0..5 {
        let wrong = send(
            &page.app,
            request(
                "POST",
                "/api/setup",
                Some(json!({ "code": "2222-3333-4444", "password": PASSWORD })),
                None,
            ),
        )
        .await;
        assert_eq!(wrong.status(), StatusCode::UNAUTHORIZED);
    }
    let held = send(
        &page.app,
        request(
            "POST",
            "/api/setup",
            Some(json!({ "code": page.code, "password": PASSWORD })),
            None,
        ),
    )
    .await;
    assert_eq!(held.status(), StatusCode::TOO_MANY_REQUESTS);
    assert!(held.headers().contains_key(header::RETRY_AFTER));
}

#[tokio::test]
async fn api_needs_session_and_header() {
    let page = page();
    let signed_in = page.set_up().await;
    // No cookie, or one that isn't a session.
    for cookie in [None, Some("__Host-connector_session=00"), Some("other=1")] {
        let response = send(&page.app, request("POST", "/api/logout", None, cookie)).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{cookie:?}");
        let response = send(&page.app, request("GET", "/api/nothing", None, cookie)).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{cookie:?}");
    }
    // Signed in, an API path that isn't one is no page.
    let missing = send(
        &page.app,
        request("GET", "/api/nothing", None, Some(&signed_in)),
    )
    .await;
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);

    // A change without the header, signed in or not: a form on another
    // site can't send it.
    let password = json!({ "current": PASSWORD, "new": "a new long password" });
    let unmarked = [
        (
            "PUT",
            "/api/password",
            Some(password.clone()),
            Some(signed_in.as_str()),
        ),
        ("POST", "/api/logout", None, Some(signed_in.as_str())),
        (
            "POST",
            "/api/login",
            Some(json!({ "password": PASSWORD })),
            None,
        ),
        (
            "POST",
            "/api/setup",
            Some(json!({ "code": page.code, "password": PASSWORD })),
            None,
        ),
    ];
    for (method, uri, body, cookie) in unmarked {
        let response = send(
            &page.app,
            request_from(method, uri, body, cookie, HOME, false),
        )
        .await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN, "{method} {uri}");
    }
    // A read needs no header.
    let read = send(
        &page.app,
        request_from("GET", "/api/session", None, Some(&signed_in), HOME, false),
    )
    .await;
    assert_eq!(read.status(), StatusCode::OK);
    assert_eq!(
        read.headers()[header::CACHE_CONTROL],
        "no-store",
        "the API's answers aren't kept"
    );

    // With both, the password changes.
    let changed = send(
        &page.app,
        request("PUT", "/api/password", Some(password), Some(&signed_in)),
    )
    .await;
    assert_eq!(changed.status(), StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn cookie_is_secure_httponly_strict() {
    let page = page();
    let response = send(
        &page.app,
        request(
            "POST",
            "/api/setup",
            Some(json!({ "code": page.code, "password": PASSWORD })),
            None,
        ),
    )
    .await;
    let set = response.headers()[header::SET_COOKIE].to_str().unwrap();
    let mut parts = set.split(';').map(str::trim);
    let (name, value) = parts.next().unwrap().split_once('=').unwrap();
    assert_eq!(name, "__Host-connector_session");
    // 32 random bytes.
    assert_eq!(value.len(), 64, "{set}");
    assert!(value.bytes().all(|b| b.is_ascii_hexdigit()), "{set}");
    let attributes: Vec<String> = parts.map(str::to_ascii_lowercase).collect();
    for want in [
        "secure",
        "httponly",
        "samesite=strict",
        "path=/",
        "max-age=43200",
    ] {
        assert!(attributes.iter().any(|a| a == want), "{want}: {set}");
    }
    // A login gets a different one.
    let login = page.login(PASSWORD, HOME).await;
    assert_ne!(cookie(&login), format!("{name}={value}"));

    // Signing out ends that session, and tells the browser to forget it.
    let first = format!("{name}={value}");
    let out = send(
        &page.app,
        request("POST", "/api/logout", None, Some(&first)),
    )
    .await;
    assert_eq!(out.status(), StatusCode::NO_CONTENT);
    let cleared = out.headers()[header::SET_COOKIE].to_str().unwrap();
    assert!(
        cleared.starts_with("__Host-connector_session=;"),
        "{cleared}"
    );
    assert!(
        cleared.to_ascii_lowercase().contains("max-age=0"),
        "{cleared}"
    );
    assert_eq!(page.session(Some(&first)).await["signed_in"], false);
    assert_eq!(page.session(Some(&cookie(&login))).await["signed_in"], true);
}

#[tokio::test]
async fn a_new_password_ends_the_other_sessions() {
    let page = page();
    let here = page.set_up().await;
    let elsewhere = cookie(&page.login(PASSWORD, "192.168.1.30:1").await);
    let change = |current: &str, new: &str| {
        request(
            "PUT",
            "/api/password",
            Some(json!({ "current": current, "new": new })),
            Some(&here),
        )
    };
    let wrong = send(&page.app, change("not the password", "a new long password")).await;
    assert_eq!(wrong.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(message(wrong).await, "That password isn't right.");
    let short = send(&page.app, change(PASSWORD, "too short")).await;
    assert_eq!(short.status(), StatusCode::BAD_REQUEST);
    assert_eq!(message(short).await, "Use at least 12 characters.");
    let done = send(&page.app, change(PASSWORD, "a new long password")).await;
    assert_eq!(done.status(), StatusCode::NO_CONTENT);
    assert_eq!(page.session(Some(&here)).await["signed_in"], true);
    assert_eq!(page.session(Some(&elsewhere)).await["signed_in"], false);
    assert_eq!(
        page.login(PASSWORD, HOME).await.status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        page.login("a new long password", HOME).await.status(),
        StatusCode::NO_CONTENT
    );
}

#[tokio::test]
async fn nothing_secret_in_logs() {
    let page = page();
    let signed_in = page.set_up().await;
    let session = signed_in.split_once('=').unwrap().1.to_owned();
    page.login("zebra stripes 0451", HOME).await;
    let again = cookie(&page.login(PASSWORD, HOME).await);
    send(
        &page.app,
        request(
            "PUT",
            "/api/password",
            Some(json!({ "current": PASSWORD, "new": "the newer password" })),
            Some(&signed_in),
        ),
    )
    .await;
    send(
        &page.app,
        request("POST", "/api/logout", None, Some(&signed_in)),
    )
    .await;
    for _ in 0..6 {
        page.login("guess guess guess", HOME).await;
    }
    let _ = crate::web::tls(&page.dir.0).unwrap();
    let key = std::fs::read_to_string(page.dir.0.join("tls/key.pem")).unwrap();

    let logs = page.logs.text();
    // The one line that is meant to have the code, and nothing after it.
    assert_eq!(logs.matches(&page.code).count(), 1, "{logs}");
    let plain = page.code.replace('-', "");
    assert!(!logs.contains(&plain), "{logs}");
    for secret in [
        PASSWORD,
        "zebra stripes 0451",
        "the newer password",
        "guess guess guess",
        &session,
        again.split_once('=').unwrap().1,
    ] {
        assert!(!logs.contains(secret), "{secret}: {logs}");
    }
    let body: String = key.lines().filter(|l| !l.starts_with("-----")).collect();
    assert!(!logs.contains(&body[..40]), "{logs}");
    // It did log: the wrong tries, by address.
    assert!(logs.contains("192.168.1.20"), "{logs}");
    assert!(logs.contains("certificate fingerprint"), "{logs}");
}

#[tokio::test]
async fn serves_the_page_with_a_csp() {
    let page = page();
    for path in ["/", "/printers", "/index.html"] {
        let response = send(&page.app, request("GET", path, None, None)).await;
        assert_eq!(response.status(), StatusCode::OK, "{path}");
        let headers = response.headers();
        assert_eq!(headers[header::X_FRAME_OPTIONS], "DENY");
        assert_eq!(headers[header::REFERRER_POLICY], "no-referrer");
        let csp = headers[header::CONTENT_SECURITY_POLICY].to_str().unwrap();
        assert!(csp.starts_with("default-src 'self'"), "{csp}");
        use sha2::{Digest, Sha256};
        let hash = base64(&Sha256::digest(SCRIPT.as_bytes()));
        assert!(csp.contains(&format!("'sha256-{hash}'")), "{csp}");
        assert!(csp.contains("frame-ancestors 'none'"), "{csp}");
        let body = axum::body::to_bytes(response.into_body(), 1 << 20)
            .await
            .unwrap();
        assert!(body.starts_with(b"<!doctype html>"));
    }
    let asset = send(
        &page.app,
        request("GET", "/_app/immutable/a.js", None, None),
    )
    .await;
    assert_eq!(asset.status(), StatusCode::OK);
    assert!(
        asset.headers()[header::CONTENT_TYPE]
            .to_str()
            .unwrap()
            .contains("javascript")
    );
    assert_eq!(asset.headers()[header::X_FRAME_OPTIONS], "DENY");
    let missing = send(
        &page.app,
        request("GET", "/_app/immutable/b.js", None, None),
    )
    .await;
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn serves_https_with_the_logged_fingerprint() {
    let page = page();
    let (logs, _guard) = Logs::capture();
    let (tls, _) = crate::web::tls(&page.dir.0).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let shutdown = tokio_util::sync::CancellationToken::new();
    let server = tokio::spawn(serve(listener, tls, page.app.clone(), shutdown.clone()));

    let tcp = tokio::net::TcpStream::connect(addr).await.unwrap();
    let config = rollcall_link::tls::printer_config();
    let mut stream = rollcall_link::tls::wrap(&config, "localhost", tcp)
        .await
        .unwrap();
    let (_, connection) = stream.get_ref();
    assert_eq!(
        connection.protocol_version(),
        Some(rustls::ProtocolVersion::TLSv1_3)
    );
    let shown = cert::fingerprint(&connection.peer_certificates().unwrap()[0]);
    let logged = logs.text();
    assert!(
        logged.contains(&format!("certificate fingerprint {shown}")),
        "{shown}: {logged}"
    );

    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    stream
        .write_all(b"GET /api/session HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
        .await
        .unwrap();
    let mut answer = Vec::new();
    stream.read_to_end(&mut answer).await.unwrap_or_default();
    let answer = String::from_utf8_lossy(&answer);
    assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
    assert!(answer.contains(r#""setup_needed":true"#), "{answer}");

    // Told to stop, it stops.
    shutdown.cancel();
    tokio::time::timeout(std::time::Duration::from_secs(10), server)
        .await
        .unwrap()
        .unwrap();
}

#[tokio::test]
async fn a_password_is_at_most_200_characters() {
    let page = page();
    let long = "x".repeat(201);
    let setup = send(
        &page.app,
        request(
            "POST",
            "/api/setup",
            Some(json!({ "code": page.code, "password": long })),
            None,
        ),
    )
    .await;
    assert_eq!(setup.status(), StatusCode::BAD_REQUEST);
    assert_eq!(message(setup).await, "Use at most 200 characters.");
    let here = page.set_up().await;
    let change = send(
        &page.app,
        request(
            "PUT",
            "/api/password",
            Some(json!({ "current": PASSWORD, "new": long })),
            Some(&here),
        ),
    )
    .await;
    assert_eq!(change.status(), StatusCode::BAD_REQUEST);
    assert_eq!(message(change).await, "Use at most 200 characters.");
    // 200 is allowed.
    let most = "y".repeat(200);
    let change = send(
        &page.app,
        request(
            "PUT",
            "/api/password",
            Some(json!({ "current": PASSWORD, "new": most })),
            Some(&here),
        ),
    )
    .await;
    assert_eq!(change.status(), StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn a_body_that_cant_be_read_gets_the_api_error_shape() {
    let page = page();
    let mut bad = request("POST", "/api/login", None, None);
    *bad.body_mut() = Body::from("{not json");
    bad.headers_mut()
        .insert(header::CONTENT_TYPE, "application/json".parse().unwrap());
    let missing_field = request(
        "POST",
        "/api/setup",
        Some(json!({ "code": page.code })),
        None,
    );
    let mut no_type = request("POST", "/api/login", None, None);
    *no_type.body_mut() = Body::from(r#"{"password":"x"}"#);
    for req in [bad, missing_field, no_type] {
        let response = send(&page.app, req).await;
        assert!(response.status().is_client_error(), "{}", response.status());
        let body = json_of(response).await;
        assert_eq!(body["error"]["code"], "bad_request", "{body}");
        assert!(body["error"]["message"].is_string(), "{body}");
    }
}

#[tokio::test]
async fn wrong_current_passwords_count_toward_the_limit() {
    let page = page();
    let here = page.set_up().await;
    for _ in 0..5 {
        let wrong = send(
            &page.app,
            request(
                "PUT",
                "/api/password",
                Some(json!({ "current": "not the password", "new": "a new long password" })),
                Some(&here),
            ),
        )
        .await;
        assert_eq!(wrong.status(), StatusCode::UNAUTHORIZED);
    }
    let held = page.login(PASSWORD, HOME).await;
    assert_eq!(held.status(), StatusCode::TOO_MANY_REQUESTS);
    assert!(held.headers().contains_key(header::RETRY_AFTER));
}
