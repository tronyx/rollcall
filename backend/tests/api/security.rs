//! Security: refused requests, trusted proxies, requests from other sites, the local network, and saved secrets.

use super::*;

/// A request the API turns away before a handler sees it (a malformed id,
/// a bad query value, broken JSON, an unknown path) gets the same JSON error
/// shape as everything else, without repeating what was sent.
#[tokio::test]
async fn refused_requests_answer_in_the_json_error_shape() {
    let pool = test_db().await;
    let app = app(pool).await;
    let raw = |method: Method,
               uri: &'static str,
               content_type: Option<&'static str>,
               body: &'static str| {
        let app = app.clone();
        async move {
            let mut req = Request::builder().method(method).uri(uri);
            if let Some(t) = content_type {
                req = req.header("content-type", t);
            }
            let resp = app
                .oneshot(req.body(Body::from(body)).unwrap())
                .await
                .unwrap();
            let status = resp.status();
            let headers = resp.headers().clone();
            let bytes = resp.into_body().collect().await.unwrap().to_bytes();
            let text = String::from_utf8_lossy(&bytes).to_string();
            let json: Value = serde_json::from_slice(&bytes)
                .unwrap_or_else(|_| panic!("{uri} didn't answer in JSON: {text}"));
            (status, headers, json, text)
        }
    };
    let json = Some("application/json");
    for (method, uri, content_type, body, status, code) in [
        (
            Method::GET,
            "/spools/not-a-uuid%3Cscript%3E",
            None,
            "",
            400,
            "bad_request",
        ),
        (Method::DELETE, "/spools/123", None, "", 400, "bad_request"),
        (
            Method::PUT,
            "/spools/zzz/favorite",
            json,
            r#"{"favorite":true}"#,
            400,
            "bad_request",
        ),
        (
            Method::GET,
            "/spools/00000000-0000-0000-0000-000000000000/weight-events?limit=lots",
            None,
            "",
            400,
            "bad_request",
        ),
        (
            Method::POST,
            "/locations",
            json,
            r#"{"name": "#,
            400,
            "bad_request",
        ),
        (
            Method::POST,
            "/locations",
            json,
            r#"{"name": 7}"#,
            422,
            "validation_failed",
        ),
        (
            Method::POST,
            "/locations",
            Some("text/plain"),
            r#"{"name":"x"}"#,
            415,
            "unsupported_media_type",
        ),
        (
            Method::PATCH,
            "/locations",
            json,
            "{}",
            405,
            "method_not_allowed",
        ),
        (Method::GET, "/does-not-exist", None, "", 404, "not_found"),
        (Method::POST, "/spools/x/y/z", json, "{}", 404, "not_found"),
    ] {
        let (got, headers, answer, text) = raw(method.clone(), uri, content_type, body).await;
        assert_eq!(got.as_u16(), status, "{method} {uri}: {text}");
        assert_eq!(answer["error"]["code"], code, "{method} {uri}: {text}");
        assert!(answer["error"]["message"].is_string(), "{text}");
        assert!(
            headers[header::CONTENT_TYPE]
                .to_str()
                .unwrap()
                .starts_with("application/json"),
            "{method} {uri}"
        );
        assert_eq!(headers[header::CACHE_CONTROL], "no-store", "{method} {uri}");
        for internal in [
            "Uuid",
            "UUID",
            "not-a-uuid",
            "script",
            "lots",
            "target type",
            "axum",
        ] {
            assert!(
                !text.contains(internal),
                "{method} {uri} repeats {internal:?}: {text}"
            );
        }
    }
    // A JSON body that doesn't fit still says what is wrong with it.
    let (_, _, answer, _) = raw(Method::POST, "/locations", json, r#"{"name": 7}"#).await;
    let message = answer["error"]["message"].as_str().unwrap();
    assert!(
        message.starts_with("A value in the request is missing or the wrong kind"),
        "{message}"
    );

    // Answers that worked aren't kept by browsers or proxies either.
    let req = Request::builder()
        .uri("/spools")
        .body(Body::empty())
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(resp.headers()[header::CACHE_CONTROL], "no-store");
}

/// A request as it arrives from the address `peer`, with extra headers. A
/// body that is JSON goes as JSON, any other text as it is.
async fn send_from(
    app: &Router,
    peer: &str,
    method: Method,
    uri: &str,
    body: Option<Value>,
    headers: &[(&str, &str)],
) -> (StatusCode, HeaderMap, Value) {
    let peer: std::net::IpAddr = peer.parse().unwrap();
    let mut req = Request::builder().method(method).uri(uri);
    for (name, value) in headers {
        req = req.header(*name, *value);
    }
    let body = match body {
        None => Body::empty(),
        Some(Value::String(text)) => Body::from(text),
        Some(json) => {
            req = req.header("content-type", "application/json");
            Body::from(json.to_string())
        }
    };
    let mut req = req.body(body).unwrap();
    req.extensions_mut()
        .insert(axum::extract::ConnectInfo(std::net::SocketAddr::new(
            peer, 40000,
        )));
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let headers = resp.headers().clone();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let json = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, headers, json)
}

/// The API as served behind a reverse proxy at 172.18.0.2 that is named in
/// TRUSTED_PROXIES.
fn behind_proxy(pool: Db) -> Router {
    let trusted = rollcall::site::TrustedProxies::parse(Some("172.18.0.0/16")).unwrap();
    routes::api_at(
        state(pool),
        rollcall::site::Site::new(trusted, None, None, ""),
    )
}

const PROXY: &str = "172.18.0.2";

/// On HTTPS at the root, the session cookie is the `__Host-` one: a host
/// beside Rollcall under the same domain can set a plain `rollcall_session`
/// for the whole domain, but never a `__Host-` cookie, so the browser's own
/// session wins over one planted to sign it into someone else's account.
#[tokio::test]
async fn the_https_session_cookie_is_host_only() {
    let pool = test_db().await;
    let app = behind_proxy(pool.clone());
    let https = [("x-forwarded-proto", "https")];
    let set_cookies = |h: &HeaderMap| -> Vec<String> {
        h.get_all(header::SET_COOKIE)
            .iter()
            .map(|v| v.to_str().unwrap().to_string())
            .collect()
    };
    let creds = |name: &str| Some(json!({ "username": name, "password": "correct horse" }));
    let (status, h, _) = send_from(
        &app,
        PROXY,
        Method::POST,
        "/auth/register",
        creds("chris"),
        &https,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let set = set_cookies(&h);
    assert_eq!(set.len(), 3, "and the known browser: {set:?}");
    assert!(set[2].starts_with("__Host-rollcall_device_"), "{set:?}");
    assert!(
        set[0].starts_with("__Host-rollcall_session=")
            && set[0].contains("; Path=/;")
            && set[0].contains("; Secure")
            && !set[0].contains("Domain"),
        "{set:?}"
    );
    // A plain cookie from before is cleared, so it can't linger.
    assert!(
        set[1].starts_with("rollcall_session=;") && set[1].contains("Max-Age=0"),
        "{set:?}"
    );
    let chris = set[0].split(';').next().unwrap().to_string();

    // Someone else's session, as a sibling host would plant it.
    let hash = rollcall::auth::hash_password("correct horse")
        .await
        .unwrap();
    rollcall::repo::accounts::create_user(&pool, "mallory", &hash, true)
        .await
        .unwrap();
    let (status, h, _) = send_from(
        &app,
        PROXY,
        Method::POST,
        "/auth/login",
        creds("mallory"),
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let mallory = set_cookies(&h)[0].split(';').next().unwrap().to_string();
    assert!(
        mallory.starts_with("rollcall_session="),
        "plain http: {mallory}"
    );

    let who = |cookies: String| {
        let app = app.clone();
        async move {
            let (_, _, st) = send_from(
                &app,
                PROXY,
                Method::GET,
                "/auth/status",
                None,
                &[("cookie", &cookies)],
            )
            .await;
            st["user"]["username"].clone()
        }
    };
    assert_eq!(who(format!("{mallory}; {chris}")).await, "chris");
    assert_eq!(who(format!("{chris}; {mallory}")).await, "chris");
    // A plain cookie alone still signs in on plain http and under a base
    // path.
    assert_eq!(who(mallory.clone()).await, "mallory");

    // On HTTPS at the root, a plain cookie for a session that was given
    // the `__Host-` one was planted: it signs nobody in.
    let (_, h, _) = send_from(
        &app,
        PROXY,
        Method::POST,
        "/auth/login",
        creds("mallory"),
        &https,
    )
    .await;
    let host = set_cookies(&h)[0].split(';').next().unwrap().to_string();
    let token = host.split_once('=').unwrap().1;
    let planted = format!("rollcall_session={token}");
    let on_https = |path: &'static str, cookies: String| {
        let app = app.clone();
        async move {
            send_from(
                &app,
                PROXY,
                Method::GET,
                path,
                None,
                &[
                    https[0],
                    ("sec-fetch-site", "same-origin"),
                    ("cookie", &cookies),
                ],
            )
            .await
        }
    };
    let (_, _, st) = on_https("/auth/status", planted.clone()).await;
    assert_eq!(st["user"], Value::Null, "{st}");
    let (status, ..) = on_https("/spools", planted.clone()).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    // So is one from a sign-in on plain http since then.
    let token = mallory.split_once('=').unwrap().1.to_string();
    let (_, _, st) = on_https("/auth/status", mallory.clone()).await;
    assert_eq!(st["user"], Value::Null, "{st}");
    // Where the browser doesn't say the page is HTTPS, it counts as before.
    let (_, _, st) = send_from(
        &app,
        PROXY,
        Method::GET,
        "/auth/status",
        None,
        &[https[0], ("cookie", &mallory)],
    )
    .await;
    assert_eq!(st["user"]["username"], "mallory", "{st}");
    // A sign-in from before the `__Host-` name still counts with its plain
    // cookie and gets the `__Host-` one. Once that comes back, the plain
    // cookie is refused.
    pool.run(
        rollcall::db::q("UPDATE sessions SET host_cookie = $2 WHERE token_hash = $1")
            .bind(rollcall::auth::hash_secret(&token))
            .bind(false),
    )
    .await
    .unwrap();
    let (_, _, st) = on_https("/auth/status", mallory.clone()).await;
    assert_eq!(st["user"]["username"], "mallory", "{st}");
    let (status, h, _) = on_https("/spools", mallory.clone()).await;
    assert_eq!(status, StatusCode::OK);
    let set = set_cookies(&h);
    assert!(
        set.iter()
            .any(|c| c.starts_with(&format!("__Host-rollcall_session={token};"))),
        "{set:?}"
    );
    let (_, _, st) = on_https("/auth/status", format!("__Host-rollcall_session={token}")).await;
    assert_eq!(st["user"]["username"], "mallory", "{st}");
    let (_, _, st) = on_https("/auth/status", mallory.clone()).await;
    assert_eq!(st["user"], Value::Null, "{st}");

    // Signing out on https clears both.
    let (status, h, _) = send_from(
        &app,
        PROXY,
        Method::POST,
        "/auth/logout",
        None,
        &[https[0], ("cookie", &chris)],
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let set = set_cookies(&h);
    assert!(
        set[0].starts_with("__Host-rollcall_session=;") && set[0].contains("Max-Age=0"),
        "{set:?}"
    );
    assert!(set[1].starts_with("rollcall_session=;"), "{set:?}");
    assert_eq!(who(chris).await, Value::Null);
}

/// `X-Forwarded-For` and `X-Forwarded-Proto` count only from a proxy in
/// TRUSTED_PROXIES. From anyone else they are something the client made up.
#[tokio::test]
async fn forwarded_headers_need_a_trusted_proxy() {
    let app = behind_proxy(test_db().await);
    let creds = |p: &str| Some(json!({ "username": "chris", "password": p }));
    let (status, h, _) = send_from(
        &app,
        PROXY,
        Method::POST,
        "/auth/register",
        creds("correct horse"),
        &[
            ("x-forwarded-for", "203.0.113.7"),
            ("x-forwarded-proto", "https"),
        ],
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let set = h[header::SET_COOKIE].to_str().unwrap();
    assert!(set.contains("; Secure"), "the proxy says https: {set}");
    assert!(set.contains("Path=/;"), "{set}");

    // Through the proxy, each client is counted by the address the proxy saw.
    let via_proxy = |password: &'static str, client: &'static str| {
        let app = app.clone();
        async move {
            // The client can put anything in front; the proxy adds the truth.
            let forwarded = format!("10.9.9.9, {client}");
            send_from(
                &app,
                PROXY,
                Method::POST,
                "/auth/login",
                creds(password),
                &[("x-forwarded-for", &forwarded)],
            )
            .await
        }
    };
    for _ in 0..rollcall::ratelimit::LOGIN_FAILURES {
        let (status, _, _) = via_proxy("wrong password", "203.0.113.7").await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }
    let (status, _, _) = via_proxy("correct horse", "203.0.113.7").await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    let (status, h, _) = via_proxy("correct horse", "203.0.113.8").await;
    assert_eq!(status, StatusCode::OK, "another client isn't held up");
    let set = h[header::SET_COOKIE].to_str().unwrap();
    assert!(!set.contains("Secure"), "nothing said https: {set}");

    // Straight to Rollcall, past the proxy: a new made-up address for every
    // try buys nothing, and neither does claiming https.
    let direct = "192.168.1.50";
    for n in 0..rollcall::ratelimit::LOGIN_FAILURES {
        let made_up = format!("198.51.100.{n}");
        let (status, _, _) = send_from(
            &app,
            direct,
            Method::POST,
            "/auth/login",
            creds("wrong password"),
            &[("x-forwarded-for", &made_up), ("x-real-ip", &made_up)],
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "try {n}");
    }
    let (status, _, _) = send_from(
        &app,
        direct,
        Method::POST,
        "/auth/login",
        creds("correct horse"),
        &[("x-forwarded-for", "198.51.100.200")],
    )
    .await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    // Nor can it use up someone else's tries.
    let (status, _, _) = send_from(
        &app,
        "192.168.1.51",
        Method::POST,
        "/auth/login",
        creds("wrong password"),
        &[("x-forwarded-for", "203.0.113.8")],
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, h, _) = send_from(
        &app,
        "192.168.1.52",
        Method::POST,
        "/auth/login",
        creds("correct horse"),
        &[("x-forwarded-proto", "https")],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let set = h[header::SET_COOKIE].to_str().unwrap();
    assert!(!set.contains("Secure"), "not from the proxy: {set}");

    // A browser on an https page says so itself, whatever is in between.
    let (status, h, _) = send_from(
        &app,
        "192.168.1.53",
        Method::POST,
        "/auth/login",
        creds("correct horse"),
        &[
            ("origin", "https://rollcall.example.com"),
            ("host", "rollcall.example.com"),
        ],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let set = h[header::SET_COOKIE].to_str().unwrap();
    assert!(set.contains("; Secure"), "{set}");
}

/// Failed sign-ins are counted per account too, so a new address for every
/// guess doesn't give unlimited guesses. The account's owner still gets in
/// from where they have signed in before.
#[tokio::test]
async fn one_account_cannot_be_guessed_from_many_addresses() {
    let app = behind_proxy(test_db().await);
    let creds = |u: &str, p: &str| Some(json!({ "username": u, "password": p }));
    for name in ["chris", "sam"] {
        let app = with_registration(&app, name).await;
        assert_eq!(app, StatusCode::CREATED, "{name}");
    }
    let login = |user: &'static str, password: &'static str, client: String| {
        let app = app.clone();
        async move {
            send_from(
                &app,
                PROXY,
                Method::POST,
                "/auth/login",
                creds(user, password),
                &[("x-forwarded-for", &client)],
            )
            .await
        }
    };
    let home = "198.51.100.20".to_string();
    let (status, _, _) = login("chris", "correct horse", home.clone()).await;
    assert_eq!(status, StatusCode::OK);

    for n in 0..rollcall::ratelimit::USERNAME_FAILURES {
        let (status, _, _) = login("Chris", "wrong password", format!("203.0.113.{n}")).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "guess {n}");
    }
    // The next guess is turned away unchecked, even if it is right.
    let (status, h, body) = login("chris", "correct horse", "192.0.2.77".into()).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS, "{body}");
    assert_eq!(body["error"]["code"], "too_many_requests");
    assert!(h.contains_key(header::RETRY_AFTER));
    // Another account is not held up, and Chris still gets in from home.
    let (status, _, _) = login("sam", "correct horse", "192.0.2.77".into()).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _, _) = login("chris", "correct horse", home).await;
    assert_eq!(status, StatusCode::OK);
}

/// The addresses an account signed in from are forgotten when Rollcall
/// restarts, but a browser it signed in on is remembered in the database:
/// someone who knows the username still can't lock its owner out there.
#[tokio::test]
async fn a_browser_signed_in_before_gets_past_the_username_limit() {
    let pool = test_db().await;
    let app = behind_proxy(pool.clone());
    for name in ["chris", "sam"] {
        assert_eq!(with_registration(&app, name).await, StatusCode::CREATED);
    }
    let login =
        |app: &Router, user: &str, password: &str, client: String, device: Option<String>| {
            let app = app.clone();
            let body = Some(json!({ "username": user, "password": password }));
            async move {
                let mut headers = vec![("x-forwarded-for", client)];
                if let Some(device) = device {
                    headers.push(("cookie", device));
                }
                let headers: Vec<(&str, &str)> =
                    headers.iter().map(|(k, v)| (*k, v.as_str())).collect();
                send_from(&app, PROXY, Method::POST, "/auth/login", body, &headers).await
            }
        };
    let device = |h: &HeaderMap| -> String {
        h.get_all(header::SET_COOKIE)
            .iter()
            .map(|v| v.to_str().unwrap())
            .find(|c| c.starts_with("rollcall_device_"))
            .unwrap_or_else(|| panic!("no device cookie: {h:?}"))
            .split(';')
            .next()
            .unwrap()
            .to_string()
    };
    let home = "198.51.100.20".to_string();
    let (status, h, _) = login(&app, "chris", "correct horse", home.clone(), None).await;
    assert_eq!(status, StatusCode::OK);
    let chris = device(&h);
    let set: Vec<&str> = h
        .get_all(header::SET_COOKIE)
        .iter()
        .map(|v| v.to_str().unwrap())
        .collect();
    assert!(
        set.iter().any(|c| c.starts_with("rollcall_device_")
            && c.contains("HttpOnly")
            && c.contains(&format!("Max-Age={}", 400 * 24 * 60 * 60))),
        "{set:?}"
    );
    let (_, h, _) = login(&app, "sam", "correct horse", home.clone(), None).await;
    let sam = device(&h);

    // Rollcall restarts: the same database, new limits.
    let app = behind_proxy(pool);
    for n in 0..rollcall::ratelimit::USERNAME_FAILURES {
        let (status, _, _) = login(
            &app,
            "chris",
            "wrong password",
            format!("203.0.113.{n}"),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "guess {n}");
    }
    // Home's address is forgotten, so without the browser Chris waits too.
    let (status, _, _) = login(&app, "chris", "correct horse", home.clone(), None).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    // Another account's browser, or a made-up one, doesn't count.
    let (status, _, _) = login(&app, "chris", "correct horse", home.clone(), Some(sam)).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    let made_up = format!("rollcall_device={}", "ab".repeat(32));
    let (status, _, _) = login(&app, "chris", "correct horse", home.clone(), Some(made_up)).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    // Chris's own browser gets in, from any address, and keeps its cookie.
    let (status, h, _) = login(
        &app,
        "chris",
        "correct horse",
        "192.0.2.50".into(),
        Some(chris.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(device(&h), chris);
    // A wrong password from it is still wrong, and counts for its address.
    let (status, _, _) = login(
        &app,
        "chris",
        "wrong password",
        "192.0.2.50".into(),
        Some(chris),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

/// Every account signed in on a browser keeps it known, from registering
/// on, and from before 0.8.1's cookies; a new password forgets the others.
#[tokio::test]
async fn each_account_on_a_browser_keeps_it_known() {
    let pool = test_db().await;
    let app = behind_proxy(pool.clone());
    let devices = |h: &HeaderMap| -> Vec<String> {
        h.get_all(header::SET_COOKIE)
            .iter()
            .map(|v| v.to_str().unwrap())
            .filter(|c| c.starts_with("rollcall_device_"))
            .map(|c| c.split(';').next().unwrap().to_string())
            .collect()
    };
    let send = |method: Method, uri: &'static str, body: Option<Value>, cookies: String| {
        let app = app.clone();
        async move {
            send_from(
                &app,
                PROXY,
                method,
                uri,
                body,
                &[("x-forwarded-for", "198.51.100.20"), ("cookie", &cookies)],
            )
            .await
        }
    };
    let creds =
        |name: &str, password: &str| Some(json!({ "username": name, "password": password }));
    let known = |name: &str| {
        let pool = pool.clone();
        let name = name.to_string();
        async move {
            let user = rollcall::repo::accounts::find_by_username(&pool, &name)
                .await
                .unwrap()
                .unwrap();
            let n: i64 = pool
                .scalar(
                    rollcall::db::q("SELECT count(*) FROM known_devices WHERE user_id = $1")
                        .bind(user.id),
                )
                .await
                .unwrap();
            n
        }
    };

    // Registering marks the browser too.
    let (status, h, _) = send_from(
        &app,
        PROXY,
        Method::POST,
        "/auth/register",
        creds("chris", "correct horse"),
        &[("x-forwarded-for", "198.51.100.1")],
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let chris_device = devices(&h);
    assert_eq!(chris_device.len(), 1, "{h:?}");
    let (_, chris_session) = cookie(&h);
    let (status, ..) = send(
        Method::PUT,
        "/admin/settings",
        Some(json!({ "registration_enabled": true })),
        chris_session.clone(),
    )
    .await;
    assert!(status.is_success(), "{status}");

    // Sam signs in on the same browser: both accounts know it.
    let (status, ..) = send(
        Method::POST,
        "/auth/register",
        creds("sam", "correct horse"),
        chris_device[0].clone(),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let (status, h, _) = send(
        Method::POST,
        "/auth/login",
        creds("sam", "correct horse"),
        chris_device[0].clone(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let sam_device = devices(&h);
    assert_eq!(sam_device.len(), 1);
    assert_ne!(sam_device[0], chris_device[0]);
    assert_eq!(known("chris").await, 1);
    assert_eq!(known("sam").await, 2, "registering, then signing in");

    // A session from before the cookie gets one when the app opens, once.
    let chris = rollcall::repo::accounts::find_by_username(&pool, "chris")
        .await
        .unwrap()
        .unwrap();
    pool.run(rollcall::db::q("DELETE FROM known_devices WHERE user_id = $1").bind(chris.id))
        .await
        .unwrap();
    let (_, h, st) = send(Method::GET, "/auth/status", None, chris_session.clone()).await;
    assert_eq!(st["user"]["username"], "chris");
    let opened = devices(&h);
    assert_eq!(opened.len(), 1, "{h:?}");
    assert_eq!(known("chris").await, 1);
    let both = format!("{chris_session}; {}", opened[0]);
    let (_, h, _) = send(Method::GET, "/auth/status", None, both.clone()).await;
    assert!(devices(&h).is_empty(), "{h:?}");
    assert_eq!(known("chris").await, 1);

    // A new password forgets every other browser, not this one.
    let (_, h, _) = send(
        Method::POST,
        "/auth/login",
        creds("chris", "correct horse"),
        String::new(),
    )
    .await;
    assert_eq!(devices(&h).len(), 1);
    assert_eq!(known("chris").await, 2);
    let (status, _, body) = send(
        Method::PUT,
        "/account/password",
        Some(json!({ "current_password": "correct horse", "new_password": "battery staple" })),
        both,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
    assert_eq!(known("chris").await, 1);
    let kept = rollcall::auth::hash_secret(opened[0].split_once('=').unwrap().1);
    assert!(
        rollcall::repo::accounts::known_device(&pool, chris.id, &kept)
            .await
            .unwrap()
    );
    assert_eq!(known("sam").await, 2, "only Chris's");
}

/// Registers `name` through the proxy; the first account turns registration
/// on for the next.
async fn with_registration(app: &Router, name: &str) -> StatusCode {
    let (status, h, _) = send_from(
        app,
        PROXY,
        Method::POST,
        "/auth/register",
        Some(json!({ "username": name, "password": "correct horse" })),
        &[("x-forwarded-for", "198.51.100.1")],
    )
    .await;
    if status == StatusCode::CREATED && name == "chris" {
        let (name, value) = cookie(&h);
        let (on, _, _) = send_from(
            app,
            PROXY,
            Method::PUT,
            "/admin/settings",
            Some(json!({ "registration_enabled": true })),
            &[(name.as_str(), &value)],
        )
        .await;
        assert_eq!(on, StatusCode::OK);
    }
    status
}

/// A page on another site (or another port or subdomain of this one) can't
/// make a signed-in browser change anything, even through the raw-body
/// routes that need no JSON content type. Rollcall's own pages, API tokens
/// and scripts are untouched.
#[tokio::test]
async fn writes_from_another_sites_page_are_refused() {
    let pool = test_db().await;
    let app = routes::api(state(pool));
    let host = ("host", "192.168.1.5:5757");
    let own = ("origin", "http://192.168.1.5:5757");
    let (status, h, _) = send_from(
        &app,
        "192.168.1.9",
        Method::POST,
        "/auth/register",
        Some(json!({ "username": "chris", "password": "correct horse" })),
        &[host, own],
    )
    .await;
    assert_eq!(
        status,
        StatusCode::CREATED,
        "a browser on a plain-HTTP install"
    );
    let (_, session) = cookie(&h);
    let session = ("cookie", session.as_str());
    let csv = "brand,material,color,initial_weight_g\nPolymaker,PLA,Teal,1000\n";

    // What another app on the same host, a sibling subdomain or a stranger's
    // page could make the browser send.
    let pages: [&[(&str, &str)]; 5] = [
        &[("origin", "http://192.168.1.5:8096")],
        &[
            ("origin", "http://evil.example"),
            ("sec-fetch-site", "same-site"),
        ],
        &[
            ("origin", "http://evil.example"),
            ("sec-fetch-site", "cross-site"),
        ],
        &[("sec-fetch-site", "cross-site")],
        &[("origin", "null")],
    ];
    for page in pages {
        for (method, uri, body) in [
            (Method::POST, "/admin/restore", json!("not a backup")),
            (Method::POST, "/spools/import", json!(csv)),
            (
                Method::POST,
                "/prints?name=benchy.gcode",
                json!("; filament used [g] = 12.5\n"),
            ),
            (Method::POST, "/admin/backups", Value::Null),
            (Method::POST, "/locations", json!({ "name": "Shelf" })),
            (
                Method::DELETE,
                "/account/tokens/00000000-0000-0000-0000-000000000000",
                Value::Null,
            ),
            (Method::POST, "/auth/logout", Value::Null),
        ] {
            let mut headers = vec![host, session, ("content-type", "text/plain")];
            headers.extend_from_slice(page);
            let body = (!body.is_null()).then_some(body);
            let (status, _, answer) =
                send_from(&app, "192.168.1.9", method.clone(), uri, body, &headers).await;
            assert_eq!(
                status,
                StatusCode::FORBIDDEN,
                "{method} {uri} {page:?}: {answer}"
            );
            assert_eq!(answer["error"]["code"], "forbidden", "{answer}");
        }
        // Reading is not refused: the browser keeps the answer from the page.
        let mut headers = vec![host, session];
        headers.extend_from_slice(page);
        let (status, _, _) =
            send_from(&app, "192.168.1.9", Method::GET, "/spools", None, &headers).await;
        assert_eq!(status, StatusCode::OK, "{page:?}");
    }
    let (_, _, me) = send_from(
        &app,
        "192.168.1.9",
        Method::GET,
        "/auth/status",
        None,
        &[session],
    )
    .await;
    assert_eq!(me["user"]["username"], "chris", "still signed in");
    let (_, _, spools) = send_from(
        &app,
        "192.168.1.9",
        Method::GET,
        "/spools",
        None,
        &[session],
    )
    .await;
    assert_eq!(spools.as_array().unwrap().len(), 0, "nothing was imported");
    let (_, _, prints) = send_from(
        &app,
        "192.168.1.9",
        Method::GET,
        "/prints",
        None,
        &[session],
    )
    .await;
    assert_eq!(prints.as_array().unwrap().len(), 0, "{prints}");

    // Rollcall's own pages: with Origin alone (plain HTTP), with the
    // browser's verdict (HTTPS and localhost), behind a proxy that changes
    // Host, and from a browser too old to send either.
    let pages: [&[(&str, &str)]; 4] = [
        &[host, own],
        &[host, own, ("sec-fetch-site", "same-origin")],
        &[
            ("host", "rollcall:8080"),
            ("origin", "https://rollcall.example.com"),
            ("sec-fetch-site", "same-origin"),
        ],
        &[host],
    ];
    // On the HTTPS page, the browser has the `__Host-` cookie.
    let host_session = format!("__Host-{}", session.1);
    for (n, page) in pages.into_iter().enumerate() {
        let https = page.iter().any(|(_, v)| v.starts_with("https://"));
        let mut headers = vec![if https {
            ("cookie", host_session.as_str())
        } else {
            session
        }];
        headers.extend_from_slice(page);
        let (status, _, answer) = send_from(
            &app,
            "192.168.1.9",
            Method::POST,
            "/locations",
            Some(json!({ "name": format!("Shelf {n}") })),
            &headers,
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{page:?}: {answer}");
    }
    let mut headers = vec![host, own, session, ("content-type", "text/csv")];
    let (status, _, answer) = send_from(
        &app,
        "192.168.1.9",
        Method::POST,
        "/spools/import",
        Some(json!(csv)),
        &headers,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{answer}");

    // An API token is not something a browser sends by itself, so the
    // slicer script, an MCP client or the scale work from anywhere.
    headers.truncate(3);
    let (status, _, token) = send_from(
        &app,
        "192.168.1.9",
        Method::POST,
        "/account/tokens",
        Some(json!({ "name": "Slicer" })),
        &headers,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{token}");
    let bearer = format!("Bearer {}", token["secret"].as_str().unwrap());
    for extra in [
        vec![],
        vec![
            ("origin", "http://evil.example"),
            ("sec-fetch-site", "cross-site"),
        ],
    ] {
        let mut headers = vec![("authorization", bearer.as_str())];
        headers.extend(extra);
        let (status, _, answer) = send_from(
            &app,
            "203.0.113.50",
            Method::POST,
            "/prints?name=benchy.gcode",
            Some(json!("; filament used [g] = 12.5\n")),
            &headers,
        )
        .await;
        assert!(status.is_success(), "{headers:?}: {status} {answer}");
    }
    // Anything else in Authorization doesn't stand in for a token.
    let (status, _, _) = send_from(
        &app,
        "192.168.1.9",
        Method::POST,
        "/locations",
        Some(json!({ "name": "Basic" })),
        &[
            host,
            session,
            ("authorization", "Basic Y2hyaXM6eA=="),
            ("origin", "http://evil.example"),
        ],
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

/// With PUBLIC_URL and CORS_ORIGIN set, pages at those addresses are
/// Rollcall's own wherever the request seems to arrive.
#[tokio::test]
async fn the_public_address_is_always_rollcalls_own() {
    let pool = test_db().await;
    let site = rollcall::site::Site::new(
        Default::default(),
        Some("https://example.com/rollcall"),
        Some("http://localhost:5173"),
        "/rollcall",
    );
    let app = routes::api_at(state(pool), site);
    let old_browser = [("host", "rollcall:8080"), ("origin", "https://example.com")];
    let (status, h, _) = send_from(
        &app,
        "172.18.0.2",
        Method::POST,
        "/auth/register",
        Some(json!({ "username": "chris", "password": "correct horse" })),
        &old_browser,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    // The cookie stays under the base path, and one from before that is dropped.
    let set: Vec<&str> = h
        .get_all(header::SET_COOKIE)
        .iter()
        .map(|v| v.to_str().unwrap())
        .collect();
    assert_eq!(set.len(), 3, "{set:?}");
    assert!(
        set[2].starts_with("rollcall_device_") && set[2].contains("Path=/rollcall;"),
        "{set:?}"
    );
    assert!(
        set[0].contains("Path=/rollcall;") && set[0].contains("; Secure"),
        "{set:?}"
    );
    assert!(set[0].contains("Max-Age=2592000"), "{set:?}");
    assert!(
        set[1].starts_with("rollcall_session=;") && set[1].contains("Path=/;"),
        "{set:?}"
    );
    assert!(set[1].contains("Max-Age=0"), "{set:?}");
    let (_, session) = cookie(&h);
    let session = ("cookie", session.as_str());

    for (page, expected) in [
        (vec![("origin", "https://example.com")], StatusCode::CREATED),
        (
            vec![
                ("origin", "http://localhost:5173"),
                ("sec-fetch-site", "same-site"),
            ],
            StatusCode::CREATED,
        ),
        (
            vec![("origin", "https://example.org")],
            StatusCode::FORBIDDEN,
        ),
        (
            vec![("origin", "http://example.com")],
            StatusCode::FORBIDDEN,
        ),
    ] {
        let mut headers = vec![("host", "rollcall:8080"), session];
        headers.extend(page.clone());
        let (status, _, answer) = send_from(
            &app,
            "172.18.0.2",
            Method::POST,
            "/locations",
            Some(json!({ "name": format!("{page:?}") })),
            &headers,
        )
        .await;
        assert_eq!(status, expected, "{page:?}: {answer}");
    }
    // With an https public address, a client that says nothing gets a
    // Secure cookie; signing out clears both paths as well.
    let (status, h, _) = send_from(
        &app,
        "172.18.0.2",
        Method::POST,
        "/auth/login",
        Some(json!({ "username": "chris", "password": "correct horse" })),
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(h[header::SET_COOKIE].to_str().unwrap().contains("; Secure"));
    let (status, h, _) = send_from(
        &app,
        "172.18.0.2",
        Method::POST,
        "/auth/logout",
        None,
        &[session],
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let cleared: Vec<&str> = h
        .get_all(header::SET_COOKIE)
        .iter()
        .map(|v| v.to_str().unwrap())
        .collect();
    assert_eq!(cleared.len(), 2, "{cleared:?}");
    assert!(
        cleared.iter().all(|c| c.contains("Max-Age=0")),
        "{cleared:?}"
    );
}

/// An install already in use keeps local network addresses on for
/// everyone, as they were before new installs started with them off.
#[tokio::test]
async fn an_install_in_use_keeps_local_network_addresses_on() {
    let pool = empty_db().await;
    // Every migration before the one that turns it off for new installs.
    let before = match &pool {
        Db::Pg(p) => sqlx::migrate!("./migrations/postgres").run_to(92, p).await,
        Db::Sqlite(p) => sqlx::migrate!("./migrations/sqlite").run_to(81, p).await,
        Db::MySql(p) => sqlx::migrate!("./migrations/mysql").run_to(83, p).await,
    };
    before.unwrap();
    pool.run(
        rollcall::db::q(
            "INSERT INTO users (id, username, password_hash, is_admin, created_at, updated_at) \
             VALUES ($1, 'alice', 'x', true, $2, $2)",
        )
        .bind(uuid::Uuid::new_v4())
        .bind(rollcall::db::now()),
    )
    .await
    .unwrap();
    rollcall::db::migrate(&pool).await.unwrap();
    assert!(
        rollcall::repo::accounts::local_network_for_all(&pool)
            .await
            .unwrap()
    );
}

#[tokio::test]
async fn local_network_addresses_for_non_admins() {
    let pool = test_db().await;
    let shared = state(pool.clone());
    let (admin, _) = as_user_in(shared.clone(), "admin").await;
    let (sam, _) = as_user_in(shared, "sam").await;
    let ntfy = |url: &str| Some(json!({ "kind": "ntfy", "name": "Phone", "url": url }));

    // Off on a new install: only admins reach the local network until an
    // admin allows it.
    let (_, settings) = call(&admin, Method::GET, "/admin/settings", None).await;
    assert_eq!(settings["local_network_for_all"], false);
    let (status, body) = call(
        &sam,
        Method::POST,
        "/notifications/channels",
        ntfy("http://192.168.1.5/rollcall"),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert!(
        body["error"]["message"]
            .as_str()
            .unwrap()
            .contains("Settings › Accounts"),
        "{body}"
    );
    let (status, settings) = call(
        &admin,
        Method::PUT,
        "/admin/settings",
        Some(json!({ "local_network_for_all": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(settings["local_network_for_all"], true);
    let (status, local) = call(
        &sam,
        Method::POST,
        "/notifications/channels",
        ntfy("http://192.168.1.5/rollcall"),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{local}");

    // The machine Rollcall runs on and link-local addresses (where cloud
    // metadata lives) are an admin's only, whatever that setting says.
    let (_, printer) = call(
        &sam,
        Method::POST,
        "/printers",
        Some(json!({ "name": "Voron" })),
    )
    .await;
    let connection = format!("/printers/{}/connection", printer["id"].as_str().unwrap());
    let moonraker = |host: &str| {
        Some(json!({ "connector_id": null, "kind": "moonraker", "host": host, "enabled": false }))
    };
    for own in [
        "http://127.0.0.1:8080/x",
        "http://localhost/x",
        "http://[::1]:8080/x",
        "http://169.254.169.254/latest/meta-data/",
        "http://[fe80::1]/x",
        "http://0.0.0.0:8080/x",
        "http://[::ffff:127.0.0.1]/x",
        "http://2130706433/x",
    ] {
        let (status, body) = call(&sam, Method::POST, "/notifications/channels", ntfy(own)).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{own}: {body}");
        assert!(
            body["error"]["message"]
                .as_str()
                .unwrap()
                .contains("Only an admin"),
            "{own}: {body}"
        );
        let id = local["id"].as_str().unwrap();
        let (status, _) = call(
            &sam,
            Method::PUT,
            &format!("/notifications/channels/{id}"),
            ntfy(own),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{own}");
    }
    for own in [
        "127.0.0.1",
        "localhost:7125",
        "::1",
        "169.254.169.254",
        "[fe80::1]:7125",
    ] {
        let (status, body) = call(&sam, Method::PUT, &connection, moonraker(own)).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{own}: {body}");
    }
    let (status, body) = call(&sam, Method::PUT, &connection, moonraker("192.168.1.50")).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = call(
        &admin,
        Method::POST,
        "/notifications/channels",
        ntfy("http://127.0.0.1:8080/x"),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "admins can: {body}");
    // One saved before this was refused doesn't send either.
    let own = rollcall::db::new_id();
    pool.run(
        rollcall::db::q(
            "INSERT INTO notification_channels \
                 (id, owner_id, kind, name, url, on_low_stock, on_print_pending, \
                  on_drying_due, enabled, created_at) \
             SELECT $1, owner_id, 'webhook', 'Old', 'http://127.0.0.1:9/hook', \
                    on_low_stock, on_print_pending, on_drying_due, enabled, created_at \
             FROM notification_channels WHERE id = $2",
        )
        .bind(own)
        .bind(local["id"].as_str().unwrap().parse::<uuid::Uuid>().unwrap()),
    )
    .await
    .unwrap();
    let (status, body) = call(
        &sam,
        Method::POST,
        &format!("/notifications/channels/{own}/test"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
    assert!(
        body["error"]["message"]
            .as_str()
            .unwrap()
            .contains("only an admin"),
        "{body}"
    );

    // Turned off, only for that: registration stays as it was.
    let (status, settings) = call(
        &admin,
        Method::PUT,
        "/admin/settings",
        Some(json!({ "local_network_for_all": false })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(settings["local_network_for_all"], false);
    assert_eq!(settings["registration_enabled"], false);
    let (status, _) = call(
        &sam,
        Method::POST,
        "/notifications/channels",
        ntfy("http://printer.lan/x"),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = call(
        &sam,
        Method::POST,
        "/notifications/channels",
        ntfy("http://[::1]:8080/x"),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = call(
        &sam,
        Method::POST,
        "/notifications/channels",
        ntfy("https://8.8.8.8/x"),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let (status, _) = call(
        &admin,
        Method::POST,
        "/notifications/channels",
        ntfy("http://192.168.1.5/x"),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "admins always can");

    // The channel saved before doesn't send any more.
    let id = local["id"].as_str().unwrap();
    let (status, body) = call(
        &sam,
        Method::POST,
        &format!("/notifications/channels/{id}/test"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert!(
        body["error"]["message"]
            .as_str()
            .unwrap()
            .contains("local network"),
        "{body}"
    );
}

/// With `SECRET_KEY`, saved secrets are encrypted in the database and
/// travel encrypted in backups; a restore needs the same key, or goes
/// without them when asked to.
#[tokio::test]
async fn saved_secrets_are_encrypted_with_a_key() {
    use rollcall::db::q;
    use rollcall::secrets::{self, Key};
    let pool = test_db().await;
    let st = state(pool.clone());
    let (app, _) = as_user_in(st.clone(), "alice").await;
    let (url, got) = webhook_receiver().await;
    let key = || Some(Key::raw(&[7; 32]));
    let stored = |sql: &'static str| {
        let pool = pool.clone();
        async move { pool.scalar::<String>(q(sql)).await.unwrap() }
    };
    const SECRETS: [&str; 5] = [
        "SELECT token FROM notification_channels",
        "SELECT url FROM notification_channels",
        "SELECT secret FROM printer_connections",
        "SELECT smtp_password FROM app_settings",
        "SELECT mqtt_password FROM app_settings",
    ];
    let test_message = |cid: String| {
        let app = app.clone();
        async move {
            call(
                &app,
                Method::POST,
                &format!("/notifications/channels/{cid}/test"),
                None,
            )
            .await
        }
    };

    // The keys are set for this test only: the others run without.
    let (cid, pid, backup) = secrets::scoped(key(), None, async {
        let (status, channel) = call(
            &app,
            Method::POST,
            "/notifications/channels",
            Some(json!({ "kind": "webhook", "name": "Hook", "url": url, "token": "tok3n-value" })),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{channel}");
        let cid = channel["id"].as_str().unwrap().to_string();
        let (_, printer) = call(
            &app,
            Method::POST,
            "/printers",
            Some(json!({ "name": "Mini" })),
        )
        .await;
        let pid = printer["id"].as_str().unwrap().to_string();
        let (status, c) = call(
            &app,
            Method::PUT,
            &format!("/printers/{pid}/connection"),
            Some(json!({
                "connector_id": null, "kind": "prusalink", "host": "192.0.2.7", "secret": "printer-pass", "enabled": false
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{c}");
        assert_eq!(c["has_secret"], true);
        let (status, i) = call(
            &app,
            Method::PUT,
            "/admin/integrations",
            Some(json!({
                "smtp_host": "mail.example.com", "smtp_from": "rollcall@example.com",
                "smtp_password": "mail-pass", "mqtt_host": "broker.local", "mqtt_password": "mqtt-pass"
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{i}");
        assert_eq!(i["secrets_encrypted"], true);
        assert_eq!(i["secrets_key"], "secret_key");
        assert_eq!(i["secrets_key_file"], Value::Null);
        assert_eq!(i["secrets_unreadable"], 0);

        // Not one of them is in the database as it was typed.
        for sql in SECRETS {
            let value = stored(sql).await;
            assert!(value.starts_with("enc:v1:"), "{sql}: {value}");
            assert!(!value.contains("pass") && !value.contains("tok3n"), "{sql}");
        }
        // And each still works: the webhook gets its token.
        let (status, tested) = test_message(cid.clone()).await;
        assert_eq!(status, StatusCode::OK, "{tested}");
        assert_eq!(got.lock().unwrap()[0].0["authorization"], "Bearer tok3n-value");
        // Saved again without the secret, the one there stays.
        let (_, c) = call(
            &app,
            Method::PUT,
            &format!("/printers/{pid}/connection"),
            Some(json!({ "connector_id": null, "kind": "prusalink", "host": "192.0.2.7", "enabled": false })),
        )
        .await;
        assert_eq!(c["has_secret"], true);

        // One saved before there was a key is encrypted at the next start.
        pool.run(q("UPDATE app_settings SET ai_api_key = 'sk-plain'"))
            .await
            .unwrap();
        let report = secrets::migrate(&pool).await.unwrap();
        assert_eq!((report.changed, report.unreadable), (1, 0));
        let ai = stored("SELECT ai_api_key FROM app_settings").await;
        assert!(ai.starts_with("enc:v1:"));
        assert_eq!(secrets::open(&ai).as_deref(), Some("sk-plain"));
        assert_eq!(secrets::migrate(&pool).await.unwrap().changed, 0);

        // A backup carries them, encrypted.
        let (status, made) = call(&app, Method::POST, "/admin/backups", None).await;
        assert_eq!(status, StatusCode::CREATED, "{made}");
        let backup = made["name"].as_str().unwrap().to_string();
        let mut zip =
            zip::ZipArchive::new(std::fs::File::open(st.backups.join(&backup)).unwrap()).unwrap();
        let mut text = String::new();
        std::io::Read::read_to_string(&mut zip.by_name("rollcall.json").unwrap(), &mut text).unwrap();
        for plain in ["tok3n-value", "printer-pass", "mail-pass", "mqtt-pass", "sk-plain", &url] {
            assert!(!text.contains(plain), "{plain} is in the backup");
        }
        let data: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(data["secrets"].as_array().unwrap().len(), 6, "{}", data["secrets"]);
        assert!(data["secrets"][0]["value"].as_str().unwrap().starts_with("enc:v1:"));
        (cid, pid, backup)
    })
    .await;

    // Without the key nothing reads them, and the admin is told how many.
    let (_, i) = call(&app, Method::GET, "/admin/integrations", None).await;
    assert_eq!(i["secrets_encrypted"], false);
    assert_eq!(i["secrets_key"], "none");
    assert_eq!(i["secrets_unreadable"], 6);
    assert_eq!(i["smtp_password_set"], false);
    let (_, connections) = call(&app, Method::GET, "/printer-connections", None).await;
    assert_eq!(connections[0]["has_secret"], false);
    // The channel's address can't be read either, so nothing is sent.
    let (status, tested) = test_message(cid.clone()).await;
    assert_ne!(status, StatusCode::OK, "{tested}");
    assert_eq!(
        got.lock().unwrap().len(),
        1,
        "what can't be read isn't sent"
    );
    assert_eq!(secrets::migrate(&pool).await.unwrap().unreadable, 6);

    // A new key next to the old one: everything is encrypted again.
    let new = || Some(Key::raw(&[8; 32]));
    secrets::scoped(new(), key(), async {
        let report = secrets::migrate(&pool).await.unwrap();
        assert_eq!((report.changed, report.unreadable), (6, 0));
    })
    .await;
    secrets::scoped(new(), None, async {
        assert_eq!(secrets::migrate(&pool).await.unwrap(), Default::default());
        let (status, _) = test_message(cid.clone()).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            got.lock().unwrap()[1].0["authorization"],
            "Bearer tok3n-value"
        );

        // The backup was made with the old key: restoring it is refused,
        // and nothing changes.
        let (status, refused) = call(
            &app,
            Method::POST,
            &format!("/admin/backups/{backup}/restore"),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT, "{refused}");
        let message = refused["error"]["message"].as_str().unwrap();
        assert!(
            message.contains("6 saved secrets") && message.contains("SECRET_KEY"),
            "{message}"
        );
        let (_, channels) = call(&app, Method::GET, "/notifications/channels", None).await;
        assert_eq!(channels[0]["token_set"], true);
    })
    .await;

    // With the key it was made with, the secrets come back with the rest.
    secrets::scoped(key(), None, async {
        pool.run(q("UPDATE notification_channels SET token = NULL"))
            .await
            .unwrap();
        let (status, restored) = call(
            &app,
            Method::POST,
            &format!("/admin/backups/{backup}/restore"),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{restored}");
        let (status, _) = test_message(cid.clone()).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            got.lock().unwrap()[2].0["authorization"],
            "Bearer tok3n-value"
        );
        let (_, connections) = call(&app, Method::GET, "/printer-connections", None).await;
        assert_eq!(connections[0]["printer_id"], pid.as_str());
        assert_eq!(connections[0]["has_secret"], true);
    })
    .await;

    // Asked to, a restore goes without the secrets it can't read.
    secrets::scoped(new(), None, async {
        let (status, restored) = call(
            &app,
            Method::POST,
            &format!("/admin/backups/{backup}/restore?without_secrets=true"),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{restored}");
        let (_, channels) = call(&app, Method::GET, "/notifications/channels", None).await;
        assert_eq!(channels[0]["name"], "Hook");
        assert_eq!(channels[0]["token_set"], false);
        assert_eq!(channels[0]["url"], Value::Null);
        let (_, connections) = call(&app, Method::GET, "/printer-connections", None).await;
        assert_eq!(connections[0]["has_secret"], false);
    })
    .await;

    // The old key alone, as the one from before: stored plain again.
    pool.run(
        q("UPDATE app_settings SET smtp_password = $1").bind(Key::raw(&[7; 32]).seal("mail-pass")),
    )
    .await
    .unwrap();
    secrets::scoped(None, key(), async {
        secrets::migrate(&pool).await.unwrap();
    })
    .await;
    assert_eq!(
        stored("SELECT smtp_password FROM app_settings").await,
        "mail-pass"
    );
}

/// A Bambu Lab printer's connections keep to how far its owner may
/// connect, like the other kinds' do: someone who isn't an admin never
/// gets to the machine Rollcall runs on, for the printer's state (MQTT) or
/// its print files (FTPS), while an admin does.
#[tokio::test]
async fn bambu_connections_keep_to_the_owners_reach() {
    use rollcall::connect::bambu::{Session, Target, fetch_print};
    use rollcall::net::{LOCAL_OFF, Reach, THIS_MACHINE_OFF};
    let sim = sim_bambu::start("01S00F", "12345678", Default::default()).await;
    let target = |host: &str, reach: Reach| Target {
        host: host.into(),
        serial: "01S00F".into(),
        access_code: "12345678".into(),
        mqtt_port: sim.mqtt_port,
        ftps_port: sim.ftps_port,
        dial: reach.into(),
    };
    let config = rollcall::connect::tls::printer_config();

    for (reach, why) in [
        (Reach::Network, THIS_MACHINE_OFF),
        (Reach::Public, LOCAL_OFF),
    ] {
        for host in ["127.0.0.1", "localhost"] {
            let t = target(host, reach);
            let e = match Session::open(config.clone(), &t).await {
                Ok(_) => panic!("{reach:?} reached {host} over MQTT"),
                Err(e) => e,
            };
            assert!(e.to_string().contains(why), "{reach:?} {host}: {e}");
            let e = fetch_print(config.clone(), &t, "Benchy", None)
                .await
                .unwrap_err();
            assert!(e.to_string().contains(why), "{reach:?} {host}: {e}");
        }
    }
    // An admin's printer may be anywhere, this machine included.
    let admin = target("127.0.0.1", Reach::Anywhere);
    assert!(Session::open(config.clone(), &admin).await.is_ok());
    assert!(fetch_print(config, &admin, "Benchy", None).await.is_ok());
}
