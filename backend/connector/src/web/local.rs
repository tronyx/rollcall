//! The page of a connector that is an app on someone's own computer, instead
//! of a container: plain HTTP on 127.0.0.1 only ([`super::listen_local`]),
//! with no password. The app opens it in the browser with a code that works
//! once ([`Local::open_url`]), and the page swaps the code for a session.
//!
//! - The code is in the address's fragment, which browsers keep to
//!   themselves, so it is in no request line and no log.
//! - The page sends its session in a header. A cookie would go to every
//!   program that listens on 127.0.0.1, whatever its port.
//! - Every request has to name the page's own address, so a website that
//!   gives a name of its own to 127.0.0.1 can't reach it.
//!
//! No line logged here has a code or a session in it.

use super::{
    auth::{Body, REQUESTED_WITH},
    error,
};
use axum::{
    Json, Router,
    extract::{Request, State},
    http::{HeaderMap, HeaderValue, Method, StatusCode, header},
    middleware::Next,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use rand_core::{OsRng, RngCore};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant},
};

/// The header the page sends its session in.
pub const SESSION_HEADER: &str = "x-connector-session";
/// How long a code for opening the page works.
pub const CODE_LENGTH: Duration = Duration::from_secs(60);
/// However much it is used, a session ends this long after it started.
pub const SESSION_LENGTH: Duration = super::auth::SESSION_LENGTH;
/// The most codes and the most sessions kept at once; past it, the oldest
/// ends.
const MOST: usize = 64;

const OPEN_IT: &str = "Open this page from the Rollcall Connector icon.";

/// Who may use the page. Cheap to clone.
#[derive(Clone)]
pub struct Local(Arc<Inner>);

struct Inner {
    /// The page's own address, as a browser names it: `127.0.0.1:<port>`.
    host: String,
    codes: Tokens,
    sessions: Tokens,
}

impl Local {
    /// For the page on `port` of this computer.
    pub fn new(port: u16) -> Local {
        Local(Arc::new(Inner {
            host: format!("127.0.0.1:{port}"),
            codes: Tokens::new(CODE_LENGTH),
            sessions: Tokens::new(SESSION_LENGTH),
        }))
    }

    /// An address that opens the page, once and within [`CODE_LENGTH`]. It
    /// lets whoever has it use the page: it is for the browser only, and
    /// never for the log.
    pub fn open_url(&self) -> String {
        let code = self.0.codes.make(Instant::now());
        format!("http://{}/#open={code}", self.0.host)
    }

    fn signed_in(&self, headers: &HeaderMap) -> bool {
        headers
            .get(SESSION_HEADER)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|token| self.0.sessions.has(token, Instant::now()))
    }
}

/// Random tokens that work for a while, each kept as its SHA-256 with when
/// it was made.
struct Tokens {
    length: Duration,
    made: Mutex<HashMap<[u8; 32], Instant>>,
}

impl Tokens {
    fn new(length: Duration) -> Tokens {
        Tokens {
            length,
            made: Mutex::default(),
        }
    }

    fn make(&self, now: Instant) -> String {
        let mut bytes = [0u8; 32];
        OsRng.fill_bytes(&mut bytes);
        let token: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        let mut made = self.live(now);
        if made.len() >= MOST
            && let Some(oldest) = made.iter().min_by_key(|(_, at)| **at).map(|(id, _)| *id)
        {
            made.remove(&oldest);
        }
        made.insert(id(&token), now);
        token
    }

    fn has(&self, token: &str, now: Instant) -> bool {
        self.live(now).contains_key(&id(token))
    }

    /// Whether `token` works, which it then no longer does.
    fn take(&self, token: &str, now: Instant) -> bool {
        self.live(now).remove(&id(token)).is_some()
    }

    /// The tokens, without those that have ended.
    fn live(&self, now: Instant) -> std::sync::MutexGuard<'_, HashMap<[u8; 32], Instant>> {
        let mut made = self.made.lock().unwrap_or_else(PoisonError::into_inner);
        made.retain(|_, at| now.saturating_duration_since(*at) < self.length);
        made
    }
}

fn id(token: &str) -> [u8; 32] {
    Sha256::digest(token.as_bytes()).into()
}

/// The routes of this module, for [`super::local_app`] to put behind
/// [`guard`].
pub(super) fn routes() -> Router<Local> {
    Router::new()
        .route("/api/session", get(session))
        .route("/api/open", post(open))
}

/// Every request, the page's files included: 403 unless it names the
/// page's own address.
pub(super) async fn own_address(State(local): State<Local>, req: Request, next: Next) -> Response {
    let named = req.headers().get(header::HOST);
    if named.is_some_and(|host| host.as_bytes() == local.0.host.as_bytes()) {
        next.run(req).await
    } else {
        error(StatusCode::FORBIDDEN, "forbidden", OPEN_IT)
    }
}

/// Every API request, as [`super::auth::guard`] has it: one that changes
/// something needs `X-Requested-With: rollcall-connector` (403 without), and
/// every route but the session's and the one that starts it needs a session
/// (401 without).
pub(super) async fn guard(State(local): State<Local>, req: Request, next: Next) -> Response {
    let reads = matches!(*req.method(), Method::GET | Method::HEAD | Method::OPTIONS);
    let marked = req
        .headers()
        .get("x-requested-with")
        .is_some_and(|v| v.as_bytes() == REQUESTED_WITH.as_bytes());
    let open = matches!(req.uri().path(), "/api/session" | "/api/open");
    let mut res = if !reads && !marked {
        error(
            StatusCode::FORBIDDEN,
            "forbidden",
            "This request needs the header X-Requested-With: rollcall-connector.",
        )
    } else if open || local.signed_in(req.headers()) {
        next.run(req).await
    } else {
        error(StatusCode::UNAUTHORIZED, "signed_out", OPEN_IT)
    };
    res.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    res
}

#[derive(Serialize)]
struct SessionState {
    /// There is no password to set or give: the page shows none of that.
    local: bool,
    setup_needed: bool,
    signed_in: bool,
}

async fn session(State(local): State<Local>, headers: HeaderMap) -> Json<SessionState> {
    Json(SessionState {
        local: true,
        setup_needed: false,
        signed_in: local.signed_in(&headers),
    })
}

// No `Debug` on either: they let whoever has them use the page.
#[derive(Deserialize)]
struct OpenBody {
    code: String,
}

#[derive(Serialize)]
struct Opened {
    session: String,
}

async fn open(State(local): State<Local>, Body(body): Body<OpenBody>) -> Response {
    let now = Instant::now();
    if !local.0.codes.take(&body.code, now) {
        return error(StatusCode::UNAUTHORIZED, "wrong_code", OPEN_IT);
    }
    Json(Opened {
        session: local.0.sessions.make(now),
    })
    .into_response()
}

#[cfg(test)]
mod tests {
    use super::super::tests::Logs;
    use super::super::{Api, local_app, static_files};
    use super::*;
    use crate::link::LinkStatus;
    use crate::state::{Store, tests::Dir};
    use axum::body::Body as Bytes;
    use serde_json::{Value, json};
    use tower::ServiceExt;

    const HOST: &str = "127.0.0.1:50123";

    struct Page {
        _dir: Dir,
        local: Local,
        app: Router,
    }

    fn page() -> Page {
        let dir = Dir::new();
        let store = Arc::new(Store::open(&dir.0).unwrap());
        let (_, status) = tokio::sync::watch::channel(LinkStatus::Unpaired);
        let local = Local::new(50123);
        let ui = static_files::embedded(&[("index.html", b"<html><p>page</p></html>")]);
        let app = local_app(local.clone(), Api::new(store, status), ui);
        Page {
            _dir: dir,
            local,
            app,
        }
    }

    /// The code in an address that opens the page.
    fn code(url: &str) -> &str {
        url.strip_prefix("http://127.0.0.1:50123/#open=")
            .expect("the page's address with a code")
    }

    impl Page {
        async fn send(&self, req: axum::http::request::Builder, body: Bytes) -> Response {
            self.app
                .clone()
                .oneshot(req.body(body).unwrap())
                .await
                .unwrap()
        }

        async fn get(&self, path: &str, host: &str, session: Option<&str>) -> Response {
            let mut req = Request::builder().uri(path).header(header::HOST, host);
            if let Some(session) = session {
                req = req.header(SESSION_HEADER, session);
            }
            self.send(req, Bytes::empty()).await
        }

        async fn open(&self, code: &str) -> Response {
            let req = Request::builder()
                .method(Method::POST)
                .uri("/api/open")
                .header(header::HOST, HOST)
                .header("x-requested-with", REQUESTED_WITH)
                .header(header::CONTENT_TYPE, "application/json");
            self.send(req, Bytes::from(json!({ "code": code }).to_string()))
                .await
        }
    }

    async fn json_of(res: Response) -> Value {
        let bytes = axum::body::to_bytes(res.into_body(), 1 << 20)
            .await
            .unwrap();
        serde_json::from_slice(&bytes).unwrap()
    }

    #[tokio::test]
    async fn a_code_opens_the_page_once_and_without_a_cookie() {
        let (logs, _guard) = Logs::capture();
        let page = page();
        let url = page.local.open_url();
        let res = page.open(code(&url)).await;
        assert_eq!(res.status(), StatusCode::OK);
        assert!(res.headers().get(header::SET_COOKIE).is_none());
        assert_eq!(res.headers()[header::CACHE_CONTROL], "no-store");
        let session = json_of(res).await["session"].as_str().unwrap().to_owned();

        let res = page.get("/api/state", HOST, Some(&session)).await;
        assert_eq!(res.status(), StatusCode::OK);
        let said = json_of(page.get("/api/session", HOST, Some(&session)).await).await;
        assert_eq!(
            said,
            json!({ "local": true, "setup_needed": false, "signed_in": true })
        );

        // Used: it opens nothing more, and the session it gave stays.
        let res = page.open(code(&url)).await;
        assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(json_of(res).await["error"]["code"], "wrong_code");
        let res = page.get("/api/state", HOST, Some(&session)).await;
        assert_eq!(res.status(), StatusCode::OK);

        let logged = logs.text();
        assert!(!logged.contains(code(&url)), "{logged}");
        assert!(!logged.contains(&session), "{logged}");
    }

    #[tokio::test]
    async fn without_a_session_there_is_no_api() {
        let page = page();
        for session in [None, Some(""), Some("00ff")] {
            let res = page.get("/api/state", HOST, session).await;
            assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
            assert_eq!(json_of(res).await["error"]["code"], "signed_out");
        }
        // A code is no session.
        let url = page.local.open_url();
        let res = page.get("/api/state", HOST, Some(code(&url))).await;
        assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(page.open("").await.status(), StatusCode::UNAUTHORIZED);
        // The password's routes aren't there.
        let req = Request::builder()
            .method(Method::POST)
            .uri("/api/setup")
            .header(header::HOST, HOST)
            .header("x-requested-with", REQUESTED_WITH);
        let res = page.send(req, Bytes::empty()).await;
        assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
        // The page itself is there, to say where to open it from.
        let res = page.get("/", HOST, None).await;
        assert_eq!(res.status(), StatusCode::OK);
        assert_eq!(res.headers()[header::X_FRAME_OPTIONS], "DENY");
    }

    #[tokio::test]
    async fn a_change_needs_the_mark() {
        let page = page();
        let url = page.local.open_url();
        let req = Request::builder()
            .method(Method::POST)
            .uri("/api/open")
            .header(header::HOST, HOST)
            .header(header::CONTENT_TYPE, "application/json");
        let body = json!({ "code": code(&url) }).to_string();
        let res = page.send(req, Bytes::from(body)).await;
        assert_eq!(res.status(), StatusCode::FORBIDDEN);
        // Refused before it was looked at, so the code still works.
        assert_eq!(page.open(code(&url)).await.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn only_the_pages_own_address_is_answered() {
        let page = page();
        for host in [
            "rebound.example:50123",
            "localhost:50123",
            "127.0.0.1",
            "127.0.0.1:50124",
        ] {
            for path in ["/", "/api/session", "/api/state"] {
                let res = page.get(path, host, None).await;
                assert_eq!(res.status(), StatusCode::FORBIDDEN, "{host} {path}");
            }
        }
        let res = page.send(Request::builder().uri("/"), Bytes::empty()).await;
        assert_eq!(res.status(), StatusCode::FORBIDDEN, "no Host");
    }

    #[test]
    fn a_token_ends() {
        let tokens = Tokens::new(CODE_LENGTH);
        let now = Instant::now();
        let token = tokens.make(now);
        assert!(tokens.has(&token, now + CODE_LENGTH - Duration::from_secs(1)));
        assert!(!tokens.has(&token, now + CODE_LENGTH));
        assert!(!tokens.take(&token, now));
    }

    #[test]
    fn the_oldest_token_makes_room() {
        let tokens = Tokens::new(CODE_LENGTH);
        let now = Instant::now();
        let all: Vec<String> = (0..=MOST)
            .map(|i| tokens.make(now + Duration::from_millis(i as u64)))
            .collect();
        let then = now + Duration::from_secs(1);
        assert!(!tokens.has(&all[0], then));
        assert!(all[1..].iter().all(|token| tokens.has(token, then)));
    }
}
