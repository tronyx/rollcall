use crate::slices::Slices;
use crate::slices::tests::paired;
use crate::state::tests::Dir;
use crate::web::Api;
use crate::web::slices::{MAX_BODY, MAX_COMPUTERS, MAX_GCODE, Taking};
use crate::web::tests::{HOME, Page, json_of, message, page_with, request, request_from, send};
use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::{Request, StatusCode, header};
use serde_json::{Value, json};
use std::net::SocketAddr;
use std::sync::Arc;
use uuid::Uuid;

const PRINT: &str = "AB:CD";

struct Setup {
    page: Page,
    cookie: String,
    slices: Arc<Slices>,
    _dir: Dir,
}

async fn setup() -> Setup {
    let dir = Dir::new();
    // Nothing listens there: what is taken stays.
    let store = paired(&dir, "http://127.0.0.1:1");
    let slices = Slices::plain_for_tests(store.clone()).unwrap();
    let taking = Taking::new(store.clone(), slices.clone(), PRINT.into());
    let page = page_with(Some(store), |store, status| {
        Api::new(store, status).taking_slices(taking)
    });
    let cookie = page.set_up().await;
    Setup {
        page,
        cookie,
        slices,
        _dir: dir,
    }
}

impl Setup {
    async fn add(&self, name: &str) -> (StatusCode, Value) {
        let body = Some(json!({ "name": name }));
        let asked = request("POST", "/api/computers", body, Some(&self.cookie));
        let res = send(&self.page.app, asked).await;
        (res.status(), json_of(res).await)
    }

    async fn code(&self, name: &str) -> (String, String) {
        let (status, body) = self.add(name).await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
        assert_eq!(body["fingerprint"], json!(PRINT));
        let text = |key: &str| body[key].as_str().unwrap().to_owned();
        (text("id"), text("code"))
    }

    async fn slice(&self, code: &str, body: &str) -> axum::response::Response {
        self.slice_from(code, body, HOME).await
    }

    /// As the script sends it: no cookie, and none of the page's headers.
    async fn slice_from(&self, code: &str, body: &str, from: &str) -> axum::response::Response {
        let mut req = Request::builder()
            .method("POST")
            .uri("/api/slice")
            .header(header::AUTHORIZATION, format!("Bearer {code}"))
            .body(Body::from(body.to_owned()))
            .unwrap();
        let from: SocketAddr = from.parse().unwrap();
        req.extensions_mut().insert(ConnectInfo(from));
        send(&self.page.app, req).await
    }

    async fn state(&self) -> Value {
        let asked = request("GET", "/api/state", None, Some(&self.cookie));
        json_of(send(&self.page.app, asked).await).await["slices"].clone()
    }
}

fn slice(name: &str) -> Value {
    json!({
        "id": Uuid::new_v4(),
        "name": name,
        "sliced_at": "2027-01-01T10:00:00Z",
        "gcode": "; filament used [g] = 1.5\n",
    })
}

#[tokio::test]
async fn a_computer_with_a_code_hands_over_slices() {
    let s = setup().await;
    let (id, code) = s.code(" Workshop PC ").await;
    assert!(code.starts_with("rcs_") && code.len() == 68);
    let res = s.slice(&code, &slice("Dragon.gcode").to_string()).await;
    assert_eq!(res.status(), StatusCode::ACCEPTED);

    let state = s.state().await;
    assert_eq!(state["waiting"], json!(1));
    assert_eq!(state["computers"][0]["id"], json!(id));
    assert_eq!(state["computers"][0]["name"], json!("Workshop PC"));
    // The code is nowhere: not in the state, the file or the log.
    let file = std::fs::read_to_string(s._dir.0.join(crate::state::STATE_FILE)).unwrap();
    for place in [&state.to_string(), &file, &s.page.logs.text()] {
        assert!(!place.contains(&code[4..]), "{place}");
    }

    // Removed: the code is no good, and what it sent goes.
    let path = format!("/api/computers/{id}");
    let res = send(&s.page.app, request("DELETE", &path, None, Some(&s.cookie))).await;
    assert_eq!(res.status(), StatusCode::NO_CONTENT);
    assert_eq!(s.slices.status().waiting, 0);
    let res = s.slice(&code, &slice("Fox.gcode").to_string()).await;
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn a_code_opens_nothing_else_and_nothing_else_opens_this() {
    let s = setup().await;
    let (_, code) = s.code("PC").await;
    for (method, path) in [
        ("GET", "/api/state"),
        ("POST", "/api/computers"),
        ("POST", "/api/unpair"),
        ("PUT", "/api/name"),
    ] {
        let mut req = request(method, path, Some(json!({ "name": "x" })), None);
        let bearer = format!("Bearer {code}").parse().unwrap();
        req.headers_mut().insert(header::AUTHORIZATION, bearer);
        let res = send(&s.page.app, req).await;
        assert_eq!(res.status(), StatusCode::UNAUTHORIZED, "{method} {path}");
    }
    // Signed in to the page isn't a code, and no site gets leave to ask.
    let body = Some(slice("Dragon.gcode"));
    let res = send(
        &s.page.app,
        request("POST", "/api/slice", body, Some(&s.cookie)),
    )
    .await;
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
    let ask = send(&s.page.app, request("OPTIONS", "/api/slice", None, None)).await;
    assert!(!ask.status().is_success());
    assert!(!ask.headers().contains_key("access-control-allow-origin"));
    // Adding a computer needs the sign-in.
    let body = Some(json!({ "name": "PC" }));
    let res = send(&s.page.app, request("POST", "/api/computers", body, None)).await;
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn wrong_codes_wait_but_right_ones_and_passwords_dont() {
    let s = setup().await;
    let (_, code) = s.code("PC").await;
    let wrong = format!("rcs_{}", "0".repeat(64));
    for _ in 0..10 {
        let res = s.slice(&wrong, "").await;
        assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
    }
    let res = s.slice(&wrong, "").await;
    assert_eq!(res.status(), StatusCode::TOO_MANY_REQUESTS);
    assert!(res.headers().contains_key(header::RETRY_AFTER));
    let other = s.slice_from(&wrong, "", "192.168.1.77:40000").await;
    assert_eq!(other.status(), StatusCode::UNAUTHORIZED);
    let res = s.slice(&code, &slice("Dragon.gcode").to_string()).await;
    assert_eq!(res.status(), StatusCode::ACCEPTED);
    let body = Some(json!({ "password": "not the password" }));
    let login = request_from("POST", "/api/login", body, None, HOME, true);
    assert_eq!(
        send(&s.page.app, login).await.status(),
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn a_computer_may_send_60_a_minute() {
    let s = setup().await;
    let (_, code) = s.code("PC").await;
    for _ in 0..60 {
        assert_eq!(s.slice(&code, "{}").await.status(), StatusCode::BAD_REQUEST);
    }
    let res = s.slice(&code, "{}").await;
    assert_eq!(res.status(), StatusCode::TOO_MANY_REQUESTS);
    let (_, mac) = s.code("Mac").await;
    assert_eq!(s.slice(&mac, "{}").await.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn what_isnt_a_slice_is_refused() {
    let s = setup().await;
    let (_, code) = s.code("PC").await;
    let with = |key: &str, value: &str| {
        let mut slice = slice("Dragon.gcode");
        slice[key] = json!(value);
        slice.to_string()
    };
    for bad in [
        "not json".to_owned(),
        with("id", "../../key"),
        with("name", " \n"),
        with("gcode", "G1 X1\n"),
    ] {
        let status = s.slice(&code, &bad).await.status();
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}");
    }
    let used = "; filament used [g] = 1\n";
    let fits = format!("{used}{}", "\"".repeat(MAX_GCODE - used.len()));
    let status = s.slice(&code, &with("gcode", &fits)).await.status();
    assert_eq!(status, StatusCode::ACCEPTED);
    for over in [format!("{fits};"), fits.repeat(4)] {
        let status = s.slice(&code, &with("gcode", &over)).await.status();
        assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    }

    // Unpaired: what waited is gone, and no more is taken.
    let unpair = request("POST", "/api/unpair", None, Some(&s.cookie));
    send(&s.page.app, unpair).await;
    assert_eq!(s.slices.status().waiting, 0);
    let res = s.slice(&code, &slice("Fox.gcode").to_string()).await;
    assert_eq!(res.status(), StatusCode::CONFLICT);
    assert!(message(res).await.contains("isn't paired"));
}

#[tokio::test]
async fn at_most_32_computers_each_with_a_name() {
    let s = setup().await;
    for bad in [" ", &"x".repeat(65)] {
        assert_eq!(s.add(bad).await.0, StatusCode::BAD_REQUEST);
    }
    for n in 0..MAX_COMPUTERS {
        s.code(&format!("PC {n}")).await;
    }
    assert_eq!(s.add("One more").await.0, StatusCode::CONFLICT);
}

#[tokio::test]
async fn without_slices_there_is_no_such_address() {
    let page = page_with(None, Api::new);
    let cookie = page.set_up().await;
    let asked = request("POST", "/api/slice", Some(json!({})), Some(&cookie));
    assert_eq!(send(&page.app, asked).await.status(), StatusCode::NOT_FOUND);
    let state = json_of(send(&page.app, request("GET", "/api/state", None, Some(&cookie))).await);
    assert_eq!(state.await["slices"], Value::Null);
}

#[tokio::test]
async fn an_app_on_this_computer_answers_in_a_line() {
    let dir = Dir::new();
    let store = paired(&dir, "http://127.0.0.1:1");
    let slices = Slices::plain_for_tests(store.clone()).unwrap();
    let taking = Taking::local(store.clone(), slices.clone());
    let answer = |body: &str| -> Value {
        let line = taking.answer(body.as_bytes());
        assert!(line.ends_with('\n') && line.lines().count() == 1, "{line}");
        serde_json::from_str(&line).unwrap()
    };
    let good = slice("Dragon.gcode").to_string();
    assert_eq!(answer(&good), json!({ "status": 202 }));
    assert_eq!(slices.status().waiting, 1);
    assert_eq!(taking.state()["local"], json!(true));
    assert_eq!(answer("{}")["status"], json!(400));
    assert_eq!(answer(&" ".repeat(MAX_BODY + 1))["status"], json!(413));
    store.set_key(None).unwrap();
    let refused = answer(&good);
    assert_eq!(refused["status"], json!(409));
    assert!(
        refused["message"]
            .as_str()
            .unwrap()
            .contains("isn't paired")
    );
}

/// The slicer script itself, with the settings file the page makes, over the
/// network to this connector.
#[tokio::test]
async fn the_slicer_script_hands_over_a_slice() {
    let Some(python) = python() else { return };
    let dir = Dir::new();
    let store = paired(&dir, "http://127.0.0.1:1");
    let slices = Slices::plain_for_tests(store.clone()).unwrap();
    let (tls, fingerprint) = crate::web::tls(&dir.0).unwrap();
    let taking = Taking::new(store.clone(), slices.clone(), fingerprint);
    let page = page_with(Some(store), |store, status| {
        Api::new(store, status).taking_slices(taking)
    });
    let cookie = page.set_up().await;
    let asked = request(
        "POST",
        "/api/computers",
        Some(json!({ "name": "PC" })),
        Some(&cookie),
    );
    let made = json_of(send(&page.app, asked).await).await;

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("https://{}", listener.local_addr().unwrap());
    let stop = tokio_util::sync::CancellationToken::new();
    let _stop = stop.clone().drop_guard();
    tokio::spawn(crate::web::serve(listener, tls, page.app.clone(), stop));

    let at = Dir::new();
    std::fs::create_dir_all(&at.0).unwrap();
    let script = at.0.join("rollcall-print.py");
    std::fs::copy(SCRIPT, &script).unwrap();
    let gcode = at.0.join("Dragon.gcode");
    std::fs::write(&gcode, "G1 X1\n; filament used [g] = 1.5\n").unwrap();
    let mut settings = json!({
        "connector": origin,
        "fingerprint": made["fingerprint"],
        "code": made["code"],
    });
    let run = async |settings: &Value| {
        std::fs::write(at.0.join("rollcall-print.json"), settings.to_string()).unwrap();
        let mut line = std::process::Command::new(python);
        line.arg(&script).arg(&gcode);
        let done = tokio::task::spawn_blocking(move || line.output().unwrap());
        let done = done.await.unwrap();
        assert!(done.status.success());
        String::from_utf8_lossy(&[done.stdout, done.stderr].concat()).into_owned()
    };
    let said = run(&settings).await;
    assert!(said.contains("passes it on"), "{said}");
    assert_eq!(slices.status().waiting, 1);
    settings["code"] = json!(format!("rcs_{}", "0".repeat(64)));
    let said = run(&settings).await;
    assert!(said.contains("(401)"), "{said}");
    assert_eq!(slices.status().waiting, 1);
}

const SCRIPT: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../frontend/static/rollcall-print.py"
);

/// Python 3, where there is one. CI always has it.
fn python() -> Option<&'static str> {
    let found = ["python3", "python"].into_iter().find(|name| {
        let asked = std::process::Command::new(name).arg("--version").output();
        // Windows has a python3 that only opens the Store.
        asked.is_ok_and(|a| a.status.success() && a.stdout.starts_with(b"Python 3"))
    });
    assert!(
        found.is_some() || std::env::var_os("CI").is_none(),
        "no Python 3 to run the slicer script with"
    );
    found
}
