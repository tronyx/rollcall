//! Everything else: serving the frontend, metrics, settings, live updates, the update check, the AI step and MCP.

use super::*;

/// The built frontend is served from STATIC_DIR, and any other path that
/// isn't a file gets index.html with 200, so links to client routes work.
/// With BASE_PATH set, everything moves under it, and the placeholder the
/// build leaves in its files becomes the base path.
#[tokio::test]
async fn serves_frontend_with_spa_fallback() {
    let pool = test_db().await;
    let dir = crate::run_dir().join(format!("static-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir_all(dir.join("_app")).unwrap();
    std::fs::write(
        dir.join("index.html"),
        "<script src=\"/__rollcall_base__/_app/app.js\"></script>",
    )
    .unwrap();
    std::fs::write(dir.join("_app/app.js"), "base=\"/__rollcall_base__\"").unwrap();

    for base in ["", "/rollcall"] {
        let config = rollcall::config::Config {
            setup_code_path: None,
            status_path: None,
            database_url: String::new(),
            database_max_connections: None,
            bind_addr: String::new(),
            static_dir: Some(dir.clone()),
            cors_origin: None,
            trusted_proxies: Default::default(),
            base_path: base.to_string(),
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
            catalog: rollcall::config::CatalogConfig {
                urls: Vec::new(),
                spoolmandb_urls: Vec::new(),
                rollcalldb_urls: Vec::new(),
                ..Default::default()
            },
            ocr: Default::default(),
        };
        let connectors = rollcall::connectors::Tunnels::new();
        let state = AppState {
            pool: pool.clone(),
            scraper: Arc::new(test_scraper()),
            uploads: Arc::new(config.upload_dir.clone()),
            backups: Arc::new(config.backup_dir.clone()),
            library: Arc::new(config.library_dir.clone()),
            catalog: test_catalog(),
            events: Default::default(),
            printers: rollcall::connect::Connections::new(
                pool.clone(),
                Default::default(),
                connectors.clone(),
            ),
            notify: rollcall::notify::Notifier::new(pool.clone(), None),
            logging: rollcall::logging::Logging::detached(Default::default()),
            setup_code: None,
            rates: rollcall::repo::rates::Fetcher::new("http://127.0.0.1:9/no-rates-in-tests"),
            discovery: Arc::new(rollcall::discover::Discovery::fixed(Default::default())),
            connectors,
        };
        let web = rollcall::web::WebApp::load(&dir, base).unwrap();
        let app = routes::router(state, &config, Some(web));

        let index = format!("<script src=\"{base}/_app/app.js\"></script>");
        let js = format!("base=\"{base}\"");
        for (uri, expected) in [
            (format!("{base}/"), index.as_str()),
            (format!("{base}/spools/some-id"), index.as_str()),
            (format!("{base}/_app/app.js"), js.as_str()),
        ] {
            let req = Request::builder().uri(&uri).body(Body::empty()).unwrap();
            let resp = app.clone().oneshot(req).await.unwrap();
            assert_eq!(resp.status(), StatusCode::OK, "{uri}");
            assert_eq!(resp.headers()[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
            let csp = resp.headers()[header::CONTENT_SECURITY_POLICY]
                .to_str()
                .unwrap()
                .to_string();
            assert!(csp.contains("frame-ancestors 'self'"), "{uri}: {csp}");
            if expected == index {
                assert!(csp.contains("script-src 'self'"), "{uri}: {csp}");
            }
            let bytes = resp.into_body().collect().await.unwrap().to_bytes();
            assert_eq!(String::from_utf8_lossy(&bytes), expected, "{uri}");
        }
        // A missing build file is a 404, not the app.
        let req = Request::builder()
            .uri(format!("{base}/_app/missing.js"))
            .body(Body::empty())
            .unwrap();
        let resp = app.clone().oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::NOT_FOUND);

        // Pages say which browser features they use; other files don't need to.
        for (uri, expected) in [
            (format!("{base}/"), true),
            (format!("{base}/prints"), true),
            (format!("{base}/_app/app.js"), false),
            (format!("{base}/api/health"), false),
        ] {
            let req = Request::builder().uri(&uri).body(Body::empty()).unwrap();
            let resp = app.clone().oneshot(req).await.unwrap();
            let policy = resp.headers().get("permissions-policy");
            assert_eq!(policy.is_some(), expected, "{uri}");
            if let Some(policy) = policy {
                assert_eq!(
                    policy,
                    "camera=(self), microphone=(), geolocation=(), payment=()"
                );
            }
        }

        // An API path that doesn't exist is the API's 404, not the app's
        // page with a 200; the app's own routes still get the page.
        for uri in [
            format!("{base}/api/does-not-exist"),
            format!("{base}/api/spools/x/y/z"),
            format!("{base}/api/"),
            format!("{base}/api"),
        ] {
            let (status, _, body) = send(&app, Method::GET, &uri, None, None).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{uri}");
            assert_eq!(body["error"]["code"], "not_found", "{uri}: {body}");
        }
        let req = Request::builder()
            .uri(format!("{base}/apiary"))
            .body(Body::empty())
            .unwrap();
        let resp = app.clone().oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        assert!(
            resp.headers()[header::CONTENT_TYPE]
                .to_str()
                .unwrap()
                .starts_with("text/html")
        );
        // The API isn't kept by browsers or proxies; the app's files say
        // for themselves.
        let req = Request::builder()
            .uri(format!("{base}/api/health"))
            .body(Body::empty())
            .unwrap();
        let resp = app.clone().oneshot(req).await.unwrap();
        assert_eq!(resp.headers()[header::CACHE_CONTROL], "no-store");
        let req = Request::builder()
            .uri(format!("{base}/"))
            .body(Body::empty())
            .unwrap();
        let resp = app.clone().oneshot(req).await.unwrap();
        assert_eq!(resp.headers()[header::CACHE_CONTROL], "no-cache");

        let (status, body) = call(&app, Method::GET, &format!("{base}/api/health?x=1"), None).await;
        assert_eq!(status, StatusCode::OK, "{base}");
        assert_eq!(body["status"], "ok");

        if !base.is_empty() {
            let req = Request::builder().uri("/").body(Body::empty()).unwrap();
            let resp = app.clone().oneshot(req).await.unwrap();
            assert_eq!(resp.status(), StatusCode::TEMPORARY_REDIRECT);
            assert_eq!(resp.headers()["location"], "/rollcall/");
            let (status, _) = call(&app, Method::GET, "/api/health", None).await;
            assert_eq!(status, StatusCode::NOT_FOUND);
            let (status, _) = call(&app, Method::GET, "/rollcallx/api/health", None).await;
            assert_eq!(status, StatusCode::NOT_FOUND);
        }

        // Every response carries an id for the logs: pages, the API and its
        // errors alike. A short, plain one that came with the request is
        // kept, so a proxy's id follows the request; anything else is replaced.
        for uri in [
            format!("{base}/"),
            format!("{base}/api/health"),
            format!("{base}/api/does-not-exist"),
            format!("{base}/api/spools"),
        ] {
            let req = Request::builder().uri(&uri).body(Body::empty()).unwrap();
            let resp = app.clone().oneshot(req).await.unwrap();
            let id = resp.headers()["x-request-id"].to_str().unwrap();
            assert_eq!(id.len(), 32, "{uri}: {id}");
            assert!(id.bytes().all(|b| b.is_ascii_hexdigit()), "{uri}: {id}");
        }
        for (sent, kept) in [
            ("proxy-7f3a.01_b", true),
            ("two words", false),
            ("<script>", false),
            (&"a".repeat(65), false),
        ] {
            let req = Request::builder()
                .uri(format!("{base}/api/health"))
                .header("x-request-id", sent)
                .body(Body::empty())
                .unwrap();
            let resp = app.clone().oneshot(req).await.unwrap();
            let id = resp.headers()["x-request-id"].to_str().unwrap();
            assert_eq!(id == sent, kept, "{sent}: {id}");
            assert!(!id.is_empty());
        }

        // With the database gone, health says so: a 503 in the same shape,
        // so `rollcall health` and a container's health check fail. Done
        // last, on the last round, since it closes the pool.
        if !base.is_empty() {
            pool.close().await;
            let (status, body) = call(&app, Method::GET, &format!("{base}/api/health"), None).await;
            assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
            assert_eq!(body["status"], "unavailable");
            assert_eq!(body["error"]["code"], "unavailable");
        }
    }

    std::fs::remove_dir_all(dir).ok();
}

/// `/metrics` is off until it has a token, asks for it, and then describes
/// the inventory, the printers, the server and its requests in the
/// Prometheus text format. And `/api/health` asks the database.
#[tokio::test]
async fn metrics_for_prometheus() {
    use rollcall::models::{LinkState, Live};
    let pool = test_db().await;
    let st = state(pool.clone());
    let (app, _) = as_user_in(st.clone(), "alice").await;
    let (_, spool) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Green", "#00ff00", 120.0)),
    )
    .await;
    let sid = spool["id"].as_str().unwrap().to_string();
    let material = spool["material_code"].as_str().unwrap().to_string();
    let (_, printer) = call(
        &app,
        Method::POST,
        "/printers",
        Some(json!({ "name": "Voron \"2.4\"" })),
    )
    .await;
    let pid = printer["id"].as_str().unwrap().to_string();
    let (status, c) = call(
        &app,
        Method::PUT,
        &format!("/printers/{pid}/connection"),
        Some(
            json!({ "connector_id": null, "kind": "moonraker", "host": "192.0.2.1", "enabled": true }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{c}");
    st.printers
        .pretend(
            pid.parse().unwrap(),
            Live {
                state: LinkState::Online,
                progress: Some(42),
                ..Default::default()
            },
        )
        .await;
    let (url, _got) = webhook_receiver().await;
    let (_, channel) = call(
        &app,
        Method::POST,
        "/notifications/channels",
        Some(json!({ "kind": "webhook", "name": "Hook", "url": url })),
    )
    .await;
    let cid = channel["id"].as_str().unwrap();
    call(
        &app,
        Method::POST,
        &format!("/notifications/channels/{cid}/test"),
        None,
    )
    .await;

    // As the server lays it out: the API under /api, metrics next to it.
    let for_metrics = st.clone();
    let site = Router::new().nest("/api", routes::api(st.clone())).route(
        "/metrics",
        axum::routing::get(move |headers: HeaderMap| {
            let state = for_metrics.clone();
            async move { rollcall::metrics::serve(&state, &headers).await }
        }),
    );
    let get = |uri: &str, token: Option<&str>| {
        let site = site.clone();
        let mut req = Request::builder().uri(uri);
        if let Some(t) = token {
            req = req.header(header::AUTHORIZATION, format!("Bearer {t}"));
        }
        let req = req.body(Body::empty()).unwrap();
        async move {
            let resp = site.oneshot(req).await.unwrap();
            let status = resp.status();
            let kind = resp
                .headers()
                .get(header::CONTENT_TYPE)
                .map(|v| v.to_str().unwrap().to_string());
            let bytes = resp.into_body().collect().await.unwrap().to_bytes();
            (status, kind, String::from_utf8_lossy(&bytes).to_string())
        }
    };

    let (status, _, body) = get("/api/health", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, r#"{"status":"ok"}"#);
    // An address with an id in it, to see how it's counted.
    let (status, ..) = get(&format!("/api/spools/{sid}"), None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    // Off unless a token is set: nothing about the inventory leaks.
    let (status, _, body) = get("/metrics", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert!(!body.contains("rollcall_"));
    rollcall::metrics::set_token(Some("scrape-me".into()));
    for wrong in [None, Some("scrape-you"), Some("")] {
        let (status, _, body) = get("/metrics", wrong).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{wrong:?}");
        assert!(!body.contains("rollcall_"));
    }
    let (status, kind, text) = get("/metrics", Some("scrape-me")).await;
    assert_eq!(status, StatusCode::OK, "{text}");
    assert_eq!(
        kind.as_deref(),
        Some("text/plain; version=0.0.4; charset=utf-8")
    );

    let has = |line: &str| {
        assert!(
            text.lines().any(|l| l == line),
            "no line {line:?} in\n{text}"
        )
    };
    let starts = |prefix: &str| {
        assert!(
            text.lines().any(|l| l.starts_with(prefix)),
            "no line starting {prefix:?} in\n{text}"
        )
    };
    starts("rollcall_build_info{version=\"");
    has("# TYPE rollcall_spools gauge");
    has(&format!(
        "rollcall_spools{{status=\"sealed\",material=\"{material}\"}} 1"
    ));
    has(&format!(
        "rollcall_filament_grams{{status=\"sealed\",material=\"{material}\"}} 120"
    ));
    has("rollcall_low_stock_spools 1");
    has("rollcall_accounts 1");
    has("rollcall_prints_waiting 0");
    // Names are escaped; the state it's in is the 1.
    has(r#"rollcall_printer_state{printer="Voron \"2.4\"",kind="moonraker",state="online"} 1"#);
    has(r#"rollcall_printer_state{printer="Voron \"2.4\"",kind="moonraker",state="offline"} 0"#);
    has(r#"rollcall_printer_progress_percent{printer="Voron \"2.4\"",kind="moonraker"} 42"#);
    has("rollcall_mqtt_connected 0");
    starts("rollcall_db_pool_connections{state=\"idle\"} ");
    starts("rollcall_db_pool_max_connections ");
    starts("rollcall_notifications_total{channel=\"webhook\",result=\"delivered\"} ");
    // Requests by the route's pattern, never the address: no ids as labels.
    starts(r#"rollcall_http_requests_total{method="GET",route="/api/health",status="200"} "#);
    starts(r#"rollcall_http_requests_total{method="GET",route="/api/spools/{id}",status="401"} "#);
    starts(
        r#"rollcall_http_request_duration_seconds_bucket{method="GET",route="/api/health",le="+Inf"} "#,
    );
    starts(r#"rollcall_http_request_duration_seconds_count{method="GET",route="/api/health"} "#);
    assert!(!text.contains(&sid), "an id became a label");
    // Every sample line is a name, optional labels, and a number.
    for line in text.lines().filter(|l| !l.starts_with('#')) {
        let value = line.rsplit(' ').next().unwrap();
        assert!(value.parse::<f64>().is_ok(), "{line}");
        assert!(line.starts_with("rollcall_"), "{line}");
    }

    // A logged print shows up by how it went.
    pool.run(
        rollcall::db::q(
            "INSERT INTO prints (id, owner_id, name, fingerprint, outcome, created_at) \
             SELECT $1, owner_id, 'Benchy', 'by-hand:1', 'failed', $2 FROM spools WHERE id = $3",
        )
        .bind(rollcall::db::new_id())
        .bind(rollcall::db::now())
        .bind(sid.parse::<uuid::Uuid>().unwrap()),
    )
    .await
    .unwrap();
    let (_, _, text) = get("/metrics", Some("scrape-me")).await;
    assert!(
        text.lines()
            .any(|l| l == "rollcall_prints{result=\"failed\"} 1"),
        "{text}"
    );
    assert!(
        text.lines()
            .any(|l| l == "rollcall_print_grams{result=\"failed\"} 0"),
        "{text}"
    );

    // The health check notices a database that's gone.
    pool.close().await;
    let (status, _, body) = get("/api/health", None).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    let body: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(body["status"], "unavailable");
    assert_eq!(body["error"]["code"], "unavailable");
}

#[tokio::test]
async fn settings_printers_and_locations() {
    let pool = test_db().await;
    let app = app(pool).await;

    // Settings: defaults, update, and the dashboard follows the threshold.
    let (status, s) = call(&app, Method::GET, "/settings", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(s["low_stock_threshold_g"], 200.0);
    assert_eq!(s["default_currency"], "USD");
    call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Red", "#FF0000", 300.0)),
    )
    .await;
    let (_, stats) = call(&app, Method::GET, "/stats", None).await;
    assert_eq!(stats["low_stock_count"], 0);
    let (status, s) = call(
        &app,
        Method::PUT,
        "/settings",
        Some(json!({ "low_stock_threshold_g": 350, "default_currency": " eur " })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{s}");
    assert_eq!(s["default_currency"], "EUR");
    let (_, stats) = call(&app, Method::GET, "/stats", None).await;
    assert_eq!(stats["low_stock_count"], 1);
    let (status, _) = call(
        &app,
        Method::PUT,
        "/settings",
        Some(json!({ "low_stock_threshold_g": -1, "default_currency": "USD" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    // Printers: only one default at a time.
    let (status, x1) = call(
        &app,
        Method::POST,
        "/printers",
        Some(json!({ "name": " X1C ", "model": "Bambu Lab X1 Carbon", "is_default": true })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{x1}");
    assert_eq!(x1["name"], "X1C");
    assert_eq!(x1["nozzle_diameter_mm"], 0.4);
    let (_, mk4) = call(
        &app,
        Method::POST,
        "/printers",
        Some(json!({ "name": "MK4", "nozzle_diameter_mm": 0.6, "is_default": true })),
    )
    .await;
    let (_, list) = call(&app, Method::GET, "/printers", None).await;
    let defaults: Vec<_> = list
        .as_array()
        .unwrap()
        .iter()
        .filter(|p| p["is_default"] == true)
        .map(|p| p["name"].clone())
        .collect();
    assert_eq!(defaults, vec![json!("MK4")]);
    let x1_uri = format!("/printers/{}", x1["id"].as_str().unwrap());
    let (status, x1b) = call(
        &app,
        Method::PUT,
        &x1_uri,
        Some(json!({ "name": "X1C", "notes": "AMS", "is_default": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(x1b["is_default"], true);
    let (_, list) = call(&app, Method::GET, "/printers", None).await;
    assert_eq!(list[0]["name"], "X1C");
    assert_eq!(list[1]["is_default"], false);
    let (status, _) = call(
        &app,
        Method::POST,
        "/printers",
        Some(json!({ "name": "x1c" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    let mk4_uri = format!("/printers/{}", mk4["id"].as_str().unwrap());
    let (status, _) = call(&app, Method::DELETE, &mk4_uri, None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = call(&app, Method::DELETE, &mk4_uri, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Locations: rename, and deleting one leaves its spools without a location.
    let (_, loc) = call(
        &app,
        Method::POST,
        "/locations",
        Some(json!({ "name": "Dry Box 1", "kind": "dry_box" })),
    )
    .await;
    let loc_uri = format!("/locations/{}", loc["id"].as_str().unwrap());
    let (status, loc2) = call(
        &app,
        Method::PUT,
        &loc_uri,
        Some(
            json!({ "name": "Dry Box A", "kind": "dry_box", "description": "  ", "sort_order": 3 }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(loc2["name"], "Dry Box A");
    assert_eq!(loc2["description"], Value::Null);
    assert_eq!(loc2["sort_order"], 3);
    let mut body = new_spool("Blue", "#0000FF", 900.0);
    body["location_id"] = loc["id"].clone();
    let (_, spool) = call(&app, Method::POST, "/spools", Some(body)).await;
    assert_eq!(spool["location_name"], "Dry Box A");
    let (status, _) = call(&app, Method::DELETE, &loc_uri, None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, spool) = call(
        &app,
        Method::GET,
        &format!("/spools/{}", spool["id"].as_str().unwrap()),
        None,
    )
    .await;
    assert_eq!(spool["location_id"], Value::Null);
    let (status, _) = call(
        &app,
        Method::PUT,
        &loc_uri,
        Some(json!({ "name": "Gone", "kind": "other" })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

/// Printers saved as the default at the same moment leave one default.
/// MySQL has no index that keeps it to one, so the saves take turns.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn one_default_printer_when_several_are_saved_at_once() {
    const AT_ONCE: usize = 6;
    let pool = test_db().await;
    let app = app(pool).await;
    let start = Arc::new(tokio::sync::Barrier::new(AT_ONCE));
    let tasks: Vec<_> = (0..AT_ONCE)
        .map(|i| {
            let (app, start) = (app.clone(), start.clone());
            tokio::spawn(async move {
                start.wait().await;
                let body = json!({ "name": format!("Printer {i}"), "is_default": true });
                call(&app, Method::POST, "/printers", Some(body)).await
            })
        })
        .collect();
    for t in tasks {
        let (status, body) = t.await.unwrap();
        assert_eq!(status, StatusCode::CREATED, "{body}");
    }
    let (_, list) = call(&app, Method::GET, "/printers", None).await;
    let list = list.as_array().unwrap();
    assert_eq!(list.len(), AT_ONCE);
    let defaults = list.iter().filter(|p| p["is_default"] == true).count();
    assert_eq!(defaults, 1, "{list:?}");
}

#[tokio::test]
async fn quick_deduct_amounts_are_each_accounts_own() {
    let pool = test_db().await;
    let (alice, _) = as_user(&pool, "alice").await;
    let (bob, _) = as_user(&pool, "bob").await;
    let (_, s) = call(&alice, Method::GET, "/settings", None).await;
    assert_eq!(s["quick_deduct_1_g"], 10.0);
    assert_eq!(s["quick_deduct_2_g"], 50.0);

    let (status, s) = call(
        &alice,
        Method::PUT,
        "/settings",
        Some(json!({
            "low_stock_threshold_g": 200, "default_currency": "USD",
            "quick_deduct_1_g": 2.54, "quick_deduct_2_g": 25
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{s}");
    assert_eq!(s["quick_deduct_1_g"], 2.5);
    assert_eq!(s["quick_deduct_2_g"], 25.0);
    let (_, s) = call(&bob, Method::GET, "/settings", None).await;
    assert_eq!(s["quick_deduct_1_g"], 10.0);

    // An older app that doesn't know them leaves them as they are.
    let (status, s) = call(
        &alice,
        Method::PUT,
        "/settings",
        Some(json!({ "low_stock_threshold_g": 150, "default_currency": "USD" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{s}");
    assert_eq!(s["low_stock_threshold_g"], 150.0);
    assert_eq!(s["quick_deduct_1_g"], 2.5);
    assert_eq!(s["quick_deduct_2_g"], 25.0);

    for bad in [json!(0), json!(-10), json!(5001)] {
        let (status, refused) = call(
            &alice,
            Method::PUT,
            "/settings",
            Some(json!({
                "low_stock_threshold_g": 150, "default_currency": "USD", "quick_deduct_2_g": bad
            })),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}: {refused}");
    }
    let (_, s) = call(&alice, Method::GET, "/settings", None).await;
    assert_eq!(s["quick_deduct_2_g"], 25.0);
}

#[tokio::test]
async fn sharing_filaments_is_on_until_turned_off() {
    let pool = test_db().await;
    let (alice, _) = as_user(&pool, "alice").await;
    let (bob, _) = as_user(&pool, "bob").await;
    let (_, s) = call(&alice, Method::GET, "/settings", None).await;
    assert_eq!(s["share_filaments"], true);

    let (status, s) = call(
        &alice,
        Method::PUT,
        "/settings",
        Some(json!({
            "low_stock_threshold_g": 200, "default_currency": "USD", "share_filaments": false
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{s}");
    assert_eq!(s["share_filaments"], false);
    let (_, s) = call(&alice, Method::GET, "/settings", None).await;
    assert_eq!(s["share_filaments"], false);
    let (_, s) = call(&bob, Method::GET, "/settings", None).await;
    assert_eq!(s["share_filaments"], true, "each account's own");

    // An older app that doesn't know it leaves it as it is.
    let (status, s) = call(
        &alice,
        Method::PUT,
        "/settings",
        Some(json!({ "low_stock_threshold_g": 150, "default_currency": "USD" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{s}");
    assert_eq!(s["share_filaments"], false);

    let (_, s) = call(
        &alice,
        Method::PUT,
        "/settings",
        Some(json!({
            "low_stock_threshold_g": 150, "default_currency": "USD", "share_filaments": true
        })),
    )
    .await;
    assert_eq!(s["share_filaments"], true);
}

#[tokio::test]
async fn update_status_for_admins() {
    let pool = test_db().await;
    let (admin, _) = as_user(&pool, "alice").await;
    let (other, _) = as_user(&pool, "bob").await;
    let (status, update) = call(&admin, Method::GET, "/update", None).await;
    assert_eq!(status, StatusCode::OK, "{update}");
    // A test build doesn't know its commit, so it doesn't check.
    assert_eq!(update["checking"], false);
    assert!(update["newer"].is_null());
    let (status, _) = call(&other, Method::GET, "/update", None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    // Checking now: admins only, and with checks off it only reports.
    let (status, update) = call(&admin, Method::POST, "/update/check", None).await;
    assert_eq!(status, StatusCode::OK, "{update}");
    assert_eq!(update["checking"], false);
    let (status, _) = call(&other, Method::POST, "/update/check", None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn about_this_rollcall() {
    let pool = test_db().await;
    let (admin, _) = as_user(&pool, "alice").await;
    let (other, _) = as_user(&pool, "bob").await;
    // Every account sees the version and links; only admins see the server.
    let (status, about) = call(&other, Method::GET, "/about", None).await;
    assert_eq!(status, StatusCode::OK, "{about}");
    assert_eq!(about["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(
        about["repository_url"],
        "https://github.com/tronyx/rollcall"
    );
    assert!(about["details"].is_null(), "{about}");
    let (status, about) = call(&admin, Method::GET, "/about", None).await;
    assert_eq!(status, StatusCode::OK, "{about}");
    let details = &about["details"];
    assert!(details["database"].is_string(), "{about}");
    assert!(details["database_version"].is_string(), "{about}");
    let software = details["software"].as_array().unwrap();
    assert_eq!(software[0]["name"], "Rust");
    assert!(software.iter().any(|c| c["name"] == "axum"), "{about}");
}

#[tokio::test]
async fn about_says_not_hosted() {
    let pool = test_db().await;
    let app = app(pool).await;
    let (status, about) = call(&app, Method::GET, "/about", None).await;
    assert_eq!(status, StatusCode::OK, "{about}");
    assert_eq!(about["hosted"], false, "{about}");
}

#[tokio::test]
async fn live_updates() {
    let pool = test_db().await;
    let st = state(pool);
    let (alice, _) = as_user_in(st.clone(), "alice").await;
    let (bob, bob_id) = as_user_in(st.clone(), "bob").await;
    let (carol, _) = as_user_in(st.clone(), "carol").await;

    let anyone = Request::builder()
        .uri("/events")
        .body(Body::empty())
        .unwrap();
    let resp = routes::api(st.clone()).oneshot(anyone).await.unwrap();
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);

    let mut to_alice = open_events(&alice).await;
    let mut to_bob = open_events(&bob).await;
    let mut to_carol = open_events(&carol).await;

    // Alice's change reaches her, with the tab that made it.
    let req = Request::builder()
        .method(Method::POST)
        .uri("/locations")
        .header("content-type", "application/json")
        .header("x-rollcall-client", "tab-1")
        .body(Body::from(
            json!({ "name": "Rack", "kind": "shelf" }).to_string(),
        ))
        .unwrap();
    let resp = alice.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::CREATED);
    let shelf: Value =
        serde_json::from_slice(&resp.into_body().collect().await.unwrap().to_bytes()).unwrap();
    let shelf_id = shelf["id"].as_str().unwrap().to_string();
    assert_eq!(
        next_change(&mut to_alice).await,
        Some(json!({ "topic": "locations", "client": "tab-1" }))
    );
    assert_eq!(next_change(&mut to_bob).await, None);

    // Once she shares a location with Bob, he hears about her changes too.
    let shares = format!("/locations/{shelf_id}/shares");
    let (status, _) = call(
        &alice,
        Method::PUT,
        &shares,
        Some(json!({ "username": "bob", "access": "view" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let change = json!({ "topic": "locations", "client": null });
    assert_eq!(next_change(&mut to_alice).await, Some(change.clone()));
    assert_eq!(next_change(&mut to_bob).await, Some(change));
    let (status, _) = call(
        &alice,
        Method::POST,
        "/spools",
        Some(new_spool("Red", "f00", 900.0)),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let change = json!({ "topic": "spools", "client": null });
    assert_eq!(next_change(&mut to_alice).await, Some(change.clone()));
    assert_eq!(next_change(&mut to_bob).await, Some(change));

    // A failed change, a read, or signing in tells no one.
    let (status, _) = call(
        &alice,
        Method::DELETE,
        &format!("/spools/{}", uuid::Uuid::new_v4()),
        None,
    )
    .await;
    assert!(status.is_client_error());
    let (status, _) = call(&alice, Method::GET, "/spools", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(next_change(&mut to_alice).await, None);

    // Unsharing still reaches Bob, so his page drops her spools; after that he
    // hears nothing more from her.
    let (status, _) = call(
        &alice,
        Method::DELETE,
        &format!("{shares}/{}", bob_id),
        None,
    )
    .await;
    assert!(status.is_success(), "{status}");
    assert!(next_change(&mut to_bob).await.is_some());
    let (status, _) = call(
        &alice,
        Method::POST,
        "/spools",
        Some(new_spool("Blue", "00f", 900.0)),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    assert!(next_change(&mut to_alice).await.is_some());
    assert_eq!(next_change(&mut to_bob).await, None);
    assert_eq!(next_change(&mut to_carol).await, None);

    // The server shutting down ends every stream, so a page left open
    // doesn't keep it up. One opened after that ends at once.
    st.events.close();
    let mut late = open_events(&alice).await;
    for body in [&mut to_alice, &mut to_bob, &mut to_carol, &mut late] {
        let ended = tokio::time::timeout(std::time::Duration::from_secs(2), async {
            while let Some(frame) = body.frame().await {
                frame.unwrap();
            }
        })
        .await;
        assert!(ended.is_ok(), "a stream stayed open");
    }
}

/// A stand-in for a local model server (Ollama and others) speaking the
/// OpenAI chat API. It reads everything as the same eSUN spool.
type Seen = Arc<std::sync::Mutex<Vec<(Option<String>, Value)>>>;

async fn local_model() -> (String, Seen) {
    use axum::{Json, routing::post};
    let seen: Seen = Default::default();
    let log = seen.clone();
    let app = Router::new().route(
        "/v1/chat/completions",
        post(move |headers: HeaderMap, Json(body): Json<Value>| async move {
            let auth = headers
                .get(header::AUTHORIZATION)
                .map(|v| v.to_str().unwrap().to_string());
            log.lock().unwrap().push((auth, body));
            let draft = json!({
                "title": "eSUN PLA+ Cold White", "brand_name": "eSUN", "material_code": "PLA+",
                "color_name": "Cold White", "nozzle_temp_min_c": 205, "nozzle_temp_max_c": 225,
                "bed_temp_min_c": 60, "bed_temp_max_c": 80, "lot_number": " B2405-17 "
            });
            Json(json!({
                "choices": [{
                    "finish_reason": "stop",
                    "message": { "role": "assistant", "content": format!("```json\n{draft}\n```") }
                }]
            }))
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (format!("http://{addr}"), seen)
}

/// A stand-in for the OCR engine: it reads every photo as `text`, or fails
/// with a download error, and counts the reads.
struct FakeReader {
    text: Result<&'static str, &'static str>,
    reads: std::sync::atomic::AtomicUsize,
}

impl rollcall::scraper::TextReader for FakeReader {
    fn read<'a>(
        &'a self,
        _photos: &'a [rollcall::scraper::label::Checked],
    ) -> futures_util::future::BoxFuture<'a, Result<String, rollcall::scraper::ocr::OcrError>> {
        self.reads.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Box::pin(async move {
            self.text
                .map(String::from)
                .map_err(|e| rollcall::scraper::ocr::OcrError::Download(e.into()))
        })
    }
}

/// The API with a fake OCR engine that reads every photo as `text`, and a
/// local model server; `admin` can choose the AI step.
async fn reading_with(
    text: Result<&'static str, &'static str>,
) -> (Router, Router, String, Seen, Arc<FakeReader>) {
    let reader = Arc::new(FakeReader {
        text,
        reads: Default::default(),
    });
    let (admin, bob, base, seen) = reading_with_reader(reader.clone()).await;
    (admin, bob, base, seen, reader)
}

/// The API reading label text with `reader`, and a local model server.
async fn reading_with_reader(
    reader: Arc<dyn rollcall::scraper::TextReader>,
) -> (Router, Router, String, Seen) {
    let pool = test_db().await;
    let (base, seen) = local_model().await;
    let st = AppState {
        scraper: Arc::new(ScraperService::new(&ScraperConfig::default(), None, reader).unwrap()),
        ..state(pool)
    };
    let (admin, _) = as_user_in(st.clone(), "chris").await;
    let (bob, _) = as_user_in(st, "bob").await;
    (admin, bob, base, seen)
}

async fn choose_local_model(admin: &Router, url: &str) {
    let (status, r) = call(
        admin,
        Method::PUT,
        "/admin/ai",
        Some(json!({ "provider": "local", "url": url, "model": "qwen2.5vl:7b" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{r}");
}

// The first bytes of a JPEG are enough to count as one.
const JPEG: &str = "/9j/4AAQSkZJRgABAQ==";

fn label_photos() -> Value {
    json!({ "photos": [{ "media_type": "image/jpeg", "data": JPEG }] })
}

const FULL_LABEL: &str =
    "eSUN\nPLA+\nCOLD WHITE\n1.75mm 1KG\nNOZZLE TEMP 205-225°C\nBED TEMP 45-60°C\nLOT: B2405-17";

/// Without an AI step, the text read off the label fills the form.
#[tokio::test]
async fn reading_a_label() {
    let (_, bob, _, seen, reader) = reading_with(Ok(FULL_LABEL)).await;

    // The form offers it without an AI step.
    let (status, r) = call(&bob, Method::GET, "/ai", None).await;
    assert_eq!(status, StatusCode::OK, "{r}");
    assert_eq!(r["provider"], "none");
    assert_eq!(r["reads_labels"], true);

    // Only pictures, and not too many.
    for body in [
        json!({ "photos": [] }),
        json!({ "photos": [{ "media_type": "image/jpeg", "data": "PGh0bWw+" }] }),
        json!({ "photos": vec![json!({ "media_type": "image/jpeg", "data": JPEG }); 4] }),
    ] {
        let (status, r) = call(&bob, Method::POST, "/filaments/read-label", Some(body)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{r}");
    }
    assert_eq!(
        reader.reads.load(std::sync::atomic::Ordering::SeqCst),
        0,
        "nothing was read"
    );

    let (status, r) = call(
        &bob,
        Method::POST,
        "/filaments/read-label",
        Some(label_photos()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{r}");
    assert_eq!(r["draft"]["brand_name"], "eSUN");
    assert_eq!(r["draft"]["material_code"], "PLA+");
    assert_eq!(r["draft"]["color_name"], "Cold White");
    assert_eq!(r["draft"]["bed_temp_min_c"], 45);
    assert_eq!(r["draft"]["lot_number"], "B2405-17");
    for field in [
        "brand_name",
        "material_code",
        "color_name",
        "bed_temp_min_c",
        "lot_number",
    ] {
        assert_eq!(r["sources"][field], "ocr", "{field}: {r}");
    }
    assert_eq!(r["url"], "");
    assert_eq!(r["complete"], true);
    assert_eq!(r["warnings"], json!([]));
    let missing: Vec<&str> = r["missing"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert!(
        !missing.contains(&"price") && !missing.contains(&"image_url"),
        "{missing:?}"
    );
    assert!(seen.lock().unwrap().is_empty(), "no AI step was asked");
}

/// Without an AI step, model files that can't be had are an error saying
/// what to do.
#[tokio::test]
async fn reading_a_label_without_the_model_files() {
    let (_, bob, _, seen, _) = reading_with(Err(
        "The text-reading model files couldn't be downloaded. Copy them into OCR_MODELS_DIR.",
    ))
    .await;
    let (status, r) = call(
        &bob,
        Method::POST,
        "/filaments/read-label",
        Some(label_photos()),
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{r}");
    assert!(
        r["error"]["message"]
            .as_str()
            .unwrap()
            .contains("OCR_MODELS_DIR"),
        "{r}"
    );
    assert!(seen.lock().unwrap().is_empty());
}

/// Without an AI step, a photo that can't be opened is the sender's to fix:
/// 400, before any model file is downloaded.
#[tokio::test]
async fn reading_a_label_that_isnt_a_picture() {
    let dir = test_upload_dir().join("ocr-models");
    let reader = rollcall::scraper::ocr::OcrModels::new(
        rollcall::config::OcrConfig {
            // Nothing listens there.
            models_url: "http://127.0.0.1:9/".into(),
            models_dir: dir.clone(),
        },
        rollcall::scraper::ocr::client().unwrap(),
    );
    let (_, bob, _, seen) = reading_with_reader(Arc::new(reader)).await;
    // A JPEG's first bytes pass the check, but aren't a whole picture.
    let (status, r) = call(
        &bob,
        Method::POST,
        "/filaments/read-label",
        Some(label_photos()),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{r}");
    assert!(
        r["error"]["message"]
            .as_str()
            .unwrap()
            .starts_with("The photo couldn't be read"),
        "{r}"
    );
    assert!(!dir.exists(), "nothing was downloaded");
    assert!(seen.lock().unwrap().is_empty());
}

/// With an AI step, a label whose text has everything needs no model.
#[tokio::test]
async fn reading_a_full_label_doesnt_ask_the_ai() {
    let (admin, bob, base, seen, _) = reading_with(Ok(FULL_LABEL)).await;
    choose_local_model(&admin, &base).await;
    let (status, r) = call(
        &bob,
        Method::POST,
        "/filaments/read-label",
        Some(label_photos()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{r}");
    assert_eq!(r["complete"], true);
    let sources = r["sources"].as_object().unwrap();
    for field in [
        "brand_name",
        "material_code",
        "color_name",
        "nozzle_temp_min_c",
        "bed_temp_min_c",
        "lot_number",
    ] {
        assert_eq!(sources[field], "ocr", "{field}: {r}");
    }
    assert!(
        sources.values().all(|s| s != "llm"),
        "nothing came from the model: {r}"
    );
    assert!(seen.lock().unwrap().is_empty(), "the model wasn't asked");
}

/// When neither the built-in reading nor the model can read the photos,
/// the message gives both reasons.
#[tokio::test]
async fn reading_a_label_when_both_readings_fail() {
    let (admin, bob, _, _, _) = reading_with(Err(
        "The model files couldn't be downloaded (OCR_MODELS_DIR).",
    ))
    .await;
    let closed = {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        format!("http://{}", l.local_addr().unwrap())
    };
    choose_local_model(&admin, &closed).await;
    let (status, r) = call(
        &bob,
        Method::POST,
        "/filaments/read-label",
        Some(label_photos()),
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{r}");
    let msg = r["error"]["message"].as_str().unwrap();
    assert!(
        msg.starts_with("The AI model couldn't read the photos"),
        "{msg}"
    );
    assert!(
        msg.ends_with(
            "(Built-in reading also failed: The model files couldn't be downloaded (OCR_MODELS_DIR).)"
        ),
        "{msg}"
    );
}

/// Without an AI step, a label with no text on it, or none that means
/// anything, says so.
#[tokio::test]
async fn reading_a_label_with_no_text() {
    // The last gives only a nozzle temperature that can't be right, which
    // is dropped: nothing is left.
    for text in ["", "|||\n1 2", "NOZZLE TEMP 100-120°C"] {
        let (_, bob, _, _, _) = reading_with(Ok(text)).await;
        let (status, r) = call(
            &bob,
            Method::POST,
            "/filaments/read-label",
            Some(label_photos()),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{text:?}: {r}");
        assert_eq!(r["complete"], false);
        assert_eq!(r["sources"], json!({}), "{text:?}: {r}");
        let warnings = r["warnings"].as_array().unwrap();
        assert_eq!(warnings.len(), 1, "{text:?}: {r}");
        assert!(
            warnings[0]
                .as_str()
                .unwrap()
                .starts_with("Nothing could be read"),
            "{text:?}: {r}"
        );
    }
}

/// Without an AI step, a label that gives only some details (no brand,
/// material or color) fills those in and says what's left to fill.
#[tokio::test]
async fn reading_part_of_a_label_without_ai() {
    for (text, field, value) in [
        (
            "NOZZLE TEMP 205-225°C\nBED TEMP 45-60°C",
            "nozzle_temp_min_c",
            json!(205),
        ),
        ("LOT: B2405-17", "lot_number", json!("B2405-17")),
    ] {
        let (_, bob, _, seen, _) = reading_with(Ok(text)).await;
        let (status, r) = call(
            &bob,
            Method::POST,
            "/filaments/read-label",
            Some(label_photos()),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{text:?}: {r}");
        assert_eq!(r["draft"][field], value, "{text:?}: {r}");
        assert_eq!(r["sources"][field], "ocr", "{text:?}: {r}");
        assert!(r["draft"]["brand_name"].is_null(), "{r}");
        assert_eq!(r["complete"], false);
        assert_eq!(
            r["warnings"],
            json!([
                "The brand, material and color couldn't be read from the label. \
                 Fill them in, and check the other highlighted fields."
            ]),
            "{text:?}: {r}"
        );
        assert!(seen.lock().unwrap().is_empty());
    }
}

/// With an AI step, the model fills only what the text left out, from the
/// text: no photos are sent.
#[tokio::test]
async fn reading_a_label_the_ai_fills_gaps_from_the_text() {
    let without_bed = "eSUN\nPLA+\nCOLD WHITE\n1.75mm 1KG\nNOZZLE TEMP 205-225°C\nLOT: A1234-5";
    let (admin, bob, base, seen, _) = reading_with(Ok(without_bed)).await;
    choose_local_model(&admin, &base).await;
    let (status, r) = call(
        &bob,
        Method::POST,
        "/filaments/read-label",
        Some(label_photos()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{r}");
    assert_eq!(r["draft"]["brand_name"], "eSUN");
    assert_eq!(r["sources"]["brand_name"], "ocr");
    assert_eq!(r["draft"]["nozzle_temp_min_c"], 205);
    assert_eq!(r["sources"]["nozzle_temp_min_c"], "ocr");
    assert_eq!(r["draft"]["bed_temp_min_c"], 60);
    assert_eq!(r["sources"]["bed_temp_min_c"], "llm");
    // The label's own lot number, not the model's.
    assert_eq!(r["draft"]["lot_number"], "A1234-5");
    assert_eq!(r["sources"]["lot_number"], "ocr");
    assert_eq!(r["complete"], true);

    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 1, "the model was asked once");
    let content = &seen[0].1["messages"][1]["content"];
    let text = content
        .as_str()
        .unwrap_or_else(|| panic!("text only: {content}"));
    assert!(text.contains("NOZZLE TEMP 205-225"), "{text}");
    assert!(
        text.contains("<label_text>\neSUN\n") && text.ends_with("LOT: A1234-5\n</label_text>"),
        "the text is fenced: {text}"
    );
}

/// A value on the label that can't be right (a nozzle at 100 °C) is
/// dropped before deciding whether the model is needed, so the model fills
/// it rather than the form showing it empty.
#[tokio::test]
async fn reading_a_label_asks_the_ai_for_what_cleaning_up_dropped() {
    let cold_nozzle =
        "eSUN\nPLA+\nCOLD WHITE\nNOZZLE TEMP 100-120°C\nBED TEMP 45-60°C\nLOT: A1234-5";
    let (admin, bob, base, seen, _) = reading_with(Ok(cold_nozzle)).await;
    choose_local_model(&admin, &base).await;
    let (status, r) = call(
        &bob,
        Method::POST,
        "/filaments/read-label",
        Some(label_photos()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{r}");
    assert_eq!(seen.lock().unwrap().len(), 1, "the model was asked: {r}");
    assert_eq!(r["draft"]["nozzle_temp_min_c"], 205, "{r}");
    assert_eq!(r["sources"]["nozzle_temp_min_c"], "llm");
    assert_eq!(r["draft"]["bed_temp_min_c"], 45);
    assert_eq!(r["sources"]["bed_temp_min_c"], "ocr");
    assert_eq!(r["complete"], true);
}

/// With an AI step and no text to go on, the photos go to the model.
#[tokio::test]
async fn reading_a_label_falls_back_to_the_ai_reading_the_photos() {
    for text in [
        Ok(""),
        Ok("|||\n1 2"),
        Err("no model files: OCR_MODELS_DIR"),
    ] {
        let (admin, bob, base, seen, _) = reading_with(text).await;
        choose_local_model(&admin, &base).await;
        let (status, r) = call(
            &bob,
            Method::POST,
            "/filaments/read-label",
            Some(label_photos()),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{text:?}: {r}");
        assert_eq!(r["draft"]["brand_name"], "eSUN");
        assert_eq!(r["draft"]["color_name"], "Cold White");
        assert_eq!(r["draft"]["lot_number"], "B2405-17");
        assert_eq!(r["sources"]["brand_name"], "llm");
        assert_eq!(r["sources"]["lot_number"], "llm");
        assert_eq!(r["complete"], true);

        // The photo went to the model as a picture, with the label's questions.
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 1, "{text:?}");
        let body = &seen[0].1;
        assert_eq!(body["model"], "qwen2.5vl:7b");
        assert!(
            body["messages"][0]["content"]
                .as_str()
                .unwrap()
                .contains("lot_number")
        );
        let parts = body["messages"][1]["content"].as_array().unwrap();
        assert_eq!(parts[0]["type"], "text");
        assert_eq!(
            parts[1]["image_url"]["url"],
            format!("data:image/jpeg;base64,{JPEG}")
        );
        assert!(
            body["response_format"]["json_schema"]["schema"]["properties"]
                .get("lot_number")
                .is_some()
        );
    }
}

/// When the model can't fill the gaps, the text's fields stay, with a warning.
#[tokio::test]
async fn reading_a_label_keeps_the_text_when_the_ai_fails() {
    let (admin, bob, _, _, _) = reading_with(Ok("SUNLU\nPETG\nBLACK\n1.75mm 1kg")).await;
    // Nothing listens there.
    let closed = {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        format!("http://{}", l.local_addr().unwrap())
    };
    choose_local_model(&admin, &closed).await;
    let (status, r) = call(
        &bob,
        Method::POST,
        "/filaments/read-label",
        Some(label_photos()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{r}");
    assert_eq!(r["draft"]["brand_name"], "SUNLU");
    assert_eq!(r["sources"]["brand_name"], "ocr");
    assert_eq!(r["draft"]["color_name"], "Black");
    assert!(r["draft"]["bed_temp_min_c"].is_null(), "{r}");
    assert_eq!(r["complete"], false);
    let warnings = r["warnings"].as_array().unwrap();
    assert!(
        warnings.iter().any(|w| w
            .as_str()
            .unwrap()
            .starts_with("The AI model couldn't fill in the rest: ")),
        "{r}"
    );
}

#[tokio::test]
async fn choosing_the_ai_step() {
    let pool = test_db().await;
    let (base, seen) = local_model().await;
    let st = state(pool.clone());
    let (admin, _) = as_user_in(st.clone(), "chris").await;
    let (bob, _) = as_user_in(st.clone(), "bob").await;

    // Nothing chosen and no ANTHROPIC_API_KEY: no AI step.
    let (status, r) = call(&admin, Method::GET, "/admin/ai", None).await;
    assert_eq!(status, StatusCode::OK, "{r}");
    assert_eq!(r["provider"], "none");
    assert_eq!(r["from_environment"], true);
    assert_eq!(r["environment_key"], false);
    let (status, _) = call(&bob, Method::GET, "/admin/ai", None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Claude needs a key; a local model needs an address and a name.
    for (body, why) in [
        (json!({ "provider": "claude" }), "no key"),
        (
            json!({ "provider": "local", "model": "qwen2.5" }),
            "no address",
        ),
        (
            json!({ "provider": "local", "url": "ftp://x", "model": "m" }),
            "not http",
        ),
        (json!({ "provider": "local", "url": base }), "no model"),
        (json!({ "provider": "openai" }), "unknown"),
    ] {
        let (status, _) = call(&admin, Method::PUT, "/admin/ai", Some(body)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{why}");
    }
    let (status, _) = call(
        &bob,
        Method::PUT,
        "/admin/ai",
        Some(json!({ "provider": "none" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // A local model, with a key for the server.
    let (status, r) = call(
        &admin,
        Method::PUT,
        "/admin/ai",
        Some(json!({ "provider": "local", "url": format!("{base}/"), "model": "qwen2.5:7b", "api_key": "sk-local" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{r}");
    assert_eq!(r["provider"], "local");
    assert_eq!(r["from_environment"], false);
    assert_eq!(r["api_key_set"], true);
    assert_eq!(r["url"], format!("{base}/"));
    assert!(r.get("api_key").is_none(), "the key isn't sent back");

    let (status, r) = call(&admin, Method::POST, "/admin/ai/test", None).await;
    assert_eq!(status, StatusCode::OK, "{r}");
    assert_eq!(r["draft"]["brand_name"], "eSUN");
    // The local server's key isn't Claude's.
    let (status, _) = call(
        &admin,
        Method::PUT,
        "/admin/ai",
        Some(json!({ "provider": "claude" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (auth, body) = seen.lock().unwrap().pop().unwrap();
    assert_eq!(auth.as_deref(), Some("Bearer sk-local"));
    assert_eq!(body["model"], "qwen2.5:7b");
    assert_eq!(body["response_format"]["type"], "json_schema");

    // Saving without a key keeps it; an empty one removes it.
    let (_, r) = call(
        &admin,
        Method::PUT,
        "/admin/ai",
        Some(json!({ "provider": "local", "url": base, "model": "llava" })),
    )
    .await;
    assert_eq!(r["api_key_set"], true);
    let (_, r) = call(
        &admin,
        Method::PUT,
        "/admin/ai",
        Some(json!({ "provider": "local", "url": base, "model": "llava", "api_key": "" })),
    )
    .await;
    assert_eq!(r["api_key_set"], false);
    call(&admin, Method::POST, "/admin/ai/test", None).await;
    let (auth, _) = seen.lock().unwrap().pop().unwrap();
    assert_eq!(auth, None);

    // Claude with a key of its own.
    let (status, r) = call(
        &admin,
        Method::PUT,
        "/admin/ai",
        Some(json!({ "provider": "claude", "api_key": "sk-ant-test" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{r}");
    assert_eq!(r["provider"], "claude");

    // Turned off, and the choice is kept for the next start.
    let (_, r) = call(
        &admin,
        Method::PUT,
        "/admin/ai",
        Some(json!({ "provider": "none" })),
    )
    .await;
    assert_eq!(r["provider"], "none");
    let (status, _) = call(&admin, Method::POST, "/admin/ai/test", None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let restarted = test_scraper();
    rollcall::repo::ai::apply(&pool, &restarted).await.unwrap();
    assert!(restarted.ai().is_none());
    call(
        &admin,
        Method::PUT,
        "/admin/ai",
        Some(json!({ "provider": "local", "url": base, "model": "llava" })),
    )
    .await;
    rollcall::repo::ai::apply(&pool, &restarted).await.unwrap();
    assert!(restarted.ai().is_some());
}

#[tokio::test]
async fn ai_assistants_over_mcp() {
    let pool = test_db().await;
    let app = app(pool).await;
    let rpc = |method: &str, params: Value| json!({ "jsonrpc": "2.0", "id": 7, "method": method, "params": params });
    let (status, init) = call(
        &app,
        Method::POST,
        "/mcp",
        Some(rpc("initialize", json!({ "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "t", "version": "1" } }))),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{init}");
    assert_eq!(init["id"], 7);
    assert_eq!(init["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(init["result"]["serverInfo"]["name"], "rollcall");
    // A notification gets no answer.
    let (status, _) = call(
        &app,
        Method::POST,
        "/mcp",
        Some(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" })),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED);

    // Looking only, until changes are allowed.
    let (_, list) = call(
        &app,
        Method::POST,
        "/mcp",
        Some(rpc("tools/list", json!({}))),
    )
    .await;
    let names: Vec<&str> = list["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert!(names.contains(&"search_spools"));
    assert!(!names.contains(&"log_print"));

    let (_, spool) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Green", "#00ff00", 800.0)),
    )
    .await;
    let id = spool["id"].as_str().unwrap().to_string();
    let (_, found) = call(
        &app,
        Method::POST,
        "/mcp",
        Some(rpc(
            "tools/call",
            json!({ "name": "search_spools", "arguments": { "material": "petg" } }),
        )),
    )
    .await;
    assert_eq!(found["result"]["isError"], false, "{found}");
    assert_eq!(found["result"]["structuredContent"]["count"], 1);
    assert_eq!(
        found["result"]["structuredContent"]["spools"][0]["color"],
        "Green"
    );
    // By finish, which a spool's summary has with all its colors.
    let mut silk = new_spool("Silk Copper", "#b87333", 1000.0);
    silk["filament"]["color_hexes"] = json!(["#b87333", "#ffd700"]);
    let (_, silk) = call(&app, Method::POST, "/spools", Some(silk)).await;
    let search = |finish: &str| {
        rpc(
            "tools/call",
            json!({ "name": "search_spools", "arguments": { "finish": finish } }),
        )
    };
    let (_, found) = call(&app, Method::POST, "/mcp", Some(search("silk"))).await;
    let content = &found["result"]["structuredContent"];
    assert_eq!(content["count"], 1, "{found}");
    assert_eq!(content["spools"][0]["finish"], "silk");
    assert_eq!(
        content["spools"][0]["color_hexes"],
        json!(["#B87333", "#FFD700"])
    );
    let (_, found) = call(&app, Method::POST, "/mcp", Some(search("shiny"))).await;
    assert_eq!(found["result"]["isError"], true, "{found}");
    let silk = format!("/spools/{}", silk["id"].as_str().unwrap());
    call(&app, Method::DELETE, &silk, None).await;

    let log = rpc(
        "tools/call",
        json!({ "name": "log_print", "arguments": { "spool": id, "grams": 25, "name": "Clip" } }),
    );
    let (_, refused) = call(&app, Method::POST, "/mcp", Some(log.clone())).await;
    assert_eq!(refused["result"]["isError"], true);
    let (_, after) = call(&app, Method::GET, &format!("/spools/{id}"), None).await;
    assert_eq!(after["remaining_weight_g"], 800.0);

    // Allowed: it logs the print.
    let (_, s) = call(&app, Method::GET, "/mcp/settings", None).await;
    assert_eq!(s["write"], false);
    let (status, _) = call(
        &app,
        Method::PUT,
        "/mcp/settings",
        Some(json!({ "write": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, done) = call(&app, Method::POST, "/mcp", Some(log)).await;
    assert_eq!(done["result"]["isError"], false, "{done}");
    assert_eq!(
        done["result"]["structuredContent"]["spool"]["remaining_g"],
        775.0
    );
    let (_, prints) = call(&app, Method::GET, "/prints", None).await;
    assert_eq!(prints[0]["name"], "Clip");
    let (_, set) = call(
        &app,
        Method::POST,
        "/mcp",
        Some(rpc(
            "tools/call",
            json!({ "name": "set_remaining", "arguments": { "spool": id, "grams": 500 } }),
        )),
    )
    .await;
    assert_eq!(
        set["result"]["structuredContent"]["spool"]["remaining_g"], 500.0,
        "{set}"
    );

    let (_, summary) = call(
        &app,
        Method::POST,
        "/mcp",
        Some(rpc(
            "tools/call",
            json!({ "name": "inventory_summary", "arguments": {} }),
        )),
    )
    .await;
    assert_eq!(
        summary["result"]["structuredContent"]["stats"]["spools_in_stock"],
        1
    );
    let (_, unknown) = call(
        &app,
        Method::POST,
        "/mcp",
        Some(rpc(
            "tools/call",
            json!({ "name": "nope", "arguments": {} }),
        )),
    )
    .await;
    assert_eq!(unknown["error"]["code"], -32602);
    let (_, missing) = call(&app, Method::POST, "/mcp", Some(rpc("nope", json!({})))).await;
    assert_eq!(missing["error"]["code"], -32601);
}

/// `GET /api/time`: the server's clock, for countdowns on a device whose
/// own clock is off. No sign-in needed, as for health.
#[tokio::test]
async fn the_servers_time() {
    let app = routes::api(state(test_db().await));
    let before = chrono::Utc::now();
    let (status, _, body) = send(&app, Method::GET, "/time", None, None).await;
    let after = chrono::Utc::now();
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body.as_object().unwrap().len(), 1, "{body}");
    let now = body["now"].as_str().unwrap();
    // RFC 3339 in UTC, to the millisecond: 2026-12-24T20:49:37.649Z.
    assert_eq!(now.len(), 24, "{now}");
    assert!(now.ends_with('Z'), "{now}");
    assert_eq!(&now[19..20], ".", "{now}");
    let at = chrono::DateTime::parse_from_rfc3339(now).unwrap();
    let slack = chrono::Duration::milliseconds(1);
    assert!(at >= before - slack && at <= after + slack, "{now}");
}

/// The pages learn whether Rollcall is hosted with who is signed in, so
/// they never show what a hosted one can't do. Nobody signed out is told.
#[tokio::test]
async fn the_auth_status_says_not_hosted_to_a_signed_in_account() {
    let pool = test_db().await;
    let (bob, _) = as_user(&pool, "bob").await;
    let (status, body) = call(&bob, Method::GET, "/auth/status", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["user"]["username"], "bob", "{body}");
    assert_eq!(body["hosted"], false, "{body}");
    let anonymous = routes::api(state(pool));
    let (status, _, body) = send(&anonymous, Method::GET, "/auth/status", None, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(body["user"].is_null(), "{body}");
    assert!(body["hosted"].is_null(), "{body}");
}
