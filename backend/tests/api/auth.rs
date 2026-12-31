//! Accounts, signing in, sessions, roles (admin, member, viewer) and scoped, expiring API tokens.

use super::*;

/// A wrong setup code counts against the address like a registration, so
/// the code can't be guessed without limit.
#[tokio::test]
async fn wrong_setup_codes_are_limited() {
    let pool = test_db().await;
    let mut st = state(pool);
    st.setup_code = Some("ABCD-EFGH-JKMN".into());
    let app = routes::api(st);
    let guess = |code: &'static str| {
        let app = app.clone();
        async move {
            send(
                &app,
                Method::POST,
                "/auth/register",
                Some(json!({ "username": "mallory", "password": "correct horse", "setup_code": code })),
                None,
            )
            .await
        }
    };
    for _ in 0..rollcall::ratelimit::REGISTRATIONS {
        let (st, _, body) = guess("ABCD-EFGH-JKMP").await;
        assert_eq!(st, StatusCode::FORBIDDEN, "{body}");
    }
    let (st, _, body) = guess("ABCD-EFGH-JKMN").await;
    assert_eq!(st, StatusCode::TOO_MANY_REQUESTS, "{body}");
}

/// While there is no account, Rollcall writes a setup code to its log, and
/// only someone who can read the log can create the admin account. A
/// password must be 12 characters or more.
#[tokio::test]
async fn the_first_account_needs_the_setup_code() {
    let pool = test_db().await;
    let mut st = state(pool);
    st.setup_code = Some("ABCD-EFGH-JKMN".into());
    let app = routes::api(st);
    let register = |body: Value| {
        let app = app.clone();
        async move { send(&app, Method::POST, "/auth/register", Some(body), None).await }
    };
    let (_, _, status) = send(&app, Method::GET, "/auth/status", None, None).await;
    assert_eq!(status["setup_needed"], true);
    assert_eq!(status["setup_code_needed"], true);

    for code in [None, Some("ABCD-EFGH-JKMP"), Some("")] {
        let (st, _, body) = register(
            json!({ "username": "mallory", "password": "correct horse", "setup_code": code }),
        )
        .await;
        assert_eq!(st, StatusCode::FORBIDDEN, "{code:?}: {body}");
        assert!(
            body["error"]["message"]
                .as_str()
                .unwrap()
                .contains("setup code"),
            "{body}"
        );
    }
    // Eleven characters is too short, before the code is even looked at.
    let (st, _, body) = register(
        json!({ "username": "chris", "password": "eleven char", "setup_code": "ABCD-EFGH-JKMN" }),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST, "{body}");
    assert!(
        body["error"]["message"].as_str().unwrap().contains("12"),
        "{body}"
    );
    // Case, spaces and dashes don't matter.
    let (st, h, admin) = register(
        json!({ "username": "chris", "password": "twelve chars", "setup_code": " abcd efgh-jkmn " }),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "{admin}");
    assert_eq!(admin["is_admin"], true);
    let (_, _, status) = send(&app, Method::GET, "/auth/status", None, Some(cookie(&h))).await;
    assert_eq!(status["setup_needed"], false);
    assert_eq!(status["setup_code_needed"], false);
    // Later accounts never need it: registration being on is what counts.
    let (st, _, _) = send(
        &app,
        Method::PUT,
        "/admin/settings",
        Some(json!({ "registration_enabled": true })),
        Some(cookie(&h)),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let (st, _, body) = register(json!({ "username": "sam", "password": "sam password" })).await;
    assert_eq!(st, StatusCode::CREATED, "{body}");
}

#[tokio::test]
async fn accounts_and_sign_in() {
    let pool = test_db().await;
    let app = routes::api(state(pool));
    let creds = |u: &str, p: &str| Some(json!({ "username": u, "password": p }));

    // Nothing but health and the sign-in routes without an account.
    let (status, _, _) = send(&app, Method::GET, "/spools", None, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _, _) = send(&app, Method::GET, "/health", None, None).await;
    assert_eq!(status, StatusCode::OK);
    let (_, _, st) = send(&app, Method::GET, "/auth/status", None, None).await;
    assert_eq!(st["setup_needed"], true);
    assert_eq!(st["registration_enabled"], false);
    assert!(st["user"].is_null());

    // The first account is the admin, even with registration off.
    let (status, _, body) = send(
        &app,
        Method::POST,
        "/auth/register",
        creds("ad", "short"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    let (status, h, admin) = send(
        &app,
        Method::POST,
        "/auth/register",
        creds("Chris", "correct horse"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{admin}");
    assert_eq!(admin["is_admin"], true);
    let set = h[header::SET_COOKIE].to_str().unwrap();
    assert!(
        set.contains("HttpOnly") && set.contains("SameSite=Lax"),
        "{set}"
    );
    let chris = cookie(&h);
    let (status, _, _) = send(&app, Method::GET, "/spools", None, Some(chris.clone())).await;
    assert_eq!(status, StatusCode::OK);
    let (_, _, st) = send(&app, Method::GET, "/auth/status", None, Some(chris.clone())).await;
    assert_eq!(st["setup_needed"], false);
    assert_eq!(st["user"]["username"], "Chris");

    // Registration is off until the admin turns it on.
    let (status, _, _) = send(
        &app,
        Method::POST,
        "/auth/register",
        creds("sam", "sam password"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _, _) = send(
        &app,
        Method::PUT,
        "/admin/settings",
        Some(json!({ "registration_enabled": true })),
        Some(chris.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, h, sam) = send(
        &app,
        Method::POST,
        "/auth/register",
        creds("sam", "sam password"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{sam}");
    assert_eq!(sam["is_admin"], false);
    let sam_cookie = cookie(&h);
    let (status, _, _) = send(
        &app,
        Method::POST,
        "/auth/register",
        creds("SAM", "another password"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);

    // Only an admin manages accounts.
    let (status, _, _) = send(&app, Method::GET, "/users", None, Some(sam_cookie.clone())).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _, users) = send(&app, Method::GET, "/users", None, Some(chris.clone())).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(users.as_array().unwrap().len(), 2);

    // Signing in: wrong password, any-case username, then sign out.
    let (status, _, _) = send(
        &app,
        Method::POST,
        "/auth/login",
        creds("chris", "wrong password"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _, _) = send(
        &app,
        Method::POST,
        "/auth/login",
        creds("nobody", "correct horse"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, h, _) = send(
        &app,
        Method::POST,
        "/auth/login",
        creds("chris", "correct horse"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let second = cookie(&h);
    let (status, _, _) = send(
        &app,
        Method::POST,
        "/auth/logout",
        None,
        Some(second.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _, _) = send(&app, Method::GET, "/spools", None, Some(second)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    // API tokens work as a Bearer header and can be revoked.
    let (status, _, tok) = send(
        &app,
        Method::POST,
        "/account/tokens",
        Some(json!({ "name": "OrcaSlicer" })),
        Some(chris.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{tok}");
    let secret = tok["secret"].as_str().unwrap().to_string();
    assert!(secret.starts_with("rc_"));
    let bearer = (header::AUTHORIZATION, format!("Bearer {secret}"));
    let (status, _, _) = send(&app, Method::GET, "/stats", None, Some(bearer.clone())).await;
    assert_eq!(status, StatusCode::OK);
    let (_, _, list) = send(
        &app,
        Method::GET,
        "/account/tokens",
        None,
        Some(chris.clone()),
    )
    .await;
    assert_eq!(list[0]["name"], "OrcaSlicer");
    assert!(list[0]["secret"].is_null());
    assert!(!list[0]["last_used_at"].is_null());
    let id = tok["id"].as_str().unwrap();
    let (status, _, _) = send(
        &app,
        Method::DELETE,
        &format!("/account/tokens/{id}"),
        None,
        Some(sam_cookie.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "someone else's token");
    let (status, _, _) = send(
        &app,
        Method::DELETE,
        &format!("/account/tokens/{id}"),
        None,
        Some(chris.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _, _) = send(&app, Method::GET, "/stats", None, Some(bearer)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    // Changing a password signs out other sessions, not this one, and
    // revokes the account's API tokens.
    let sam_token = |cookie: (header::HeaderName, String)| {
        let app = app.clone();
        async move {
            let (status, _, tok) = send(
                &app,
                Method::POST,
                "/account/tokens",
                Some(json!({ "name": "script" })),
                Some(cookie),
            )
            .await;
            assert_eq!(status, StatusCode::CREATED, "{tok}");
            (
                header::AUTHORIZATION,
                format!("Bearer {}", tok["secret"].as_str().unwrap()),
            )
        }
    };
    let sam_bearer = sam_token(sam_cookie.clone()).await;
    let (status, _, _) = send(&app, Method::GET, "/stats", None, Some(sam_bearer.clone())).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _, _) = send(
        &app,
        Method::PUT,
        "/account/password",
        Some(json!({ "current_password": "nope", "new_password": "new password" })),
        Some(sam_cookie.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (_, h, _) = send(
        &app,
        Method::POST,
        "/auth/login",
        creds("sam", "sam password"),
        None,
    )
    .await;
    let sam_other = cookie(&h);
    let (status, _, _) = send(
        &app,
        Method::PUT,
        "/account/password",
        Some(json!({ "current_password": "sam password", "new_password": "new password" })),
        Some(sam_cookie.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _, _) = send(&app, Method::GET, "/spools", None, Some(sam_cookie.clone())).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _, _) = send(&app, Method::GET, "/spools", None, Some(sam_other)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _, _) = send(&app, Method::GET, "/stats", None, Some(sam_bearer)).await;
    assert_eq!(
        status,
        StatusCode::UNAUTHORIZED,
        "a password change revokes tokens"
    );
    let sam_bearer = sam_token(sam_cookie.clone()).await;

    // There's always an admin, and admins can't remove themselves.
    let chris_id = admin["id"].as_str().unwrap();
    let sam_id = sam["id"].as_str().unwrap();
    let (status, _, _) = send(
        &app,
        Method::PUT,
        &format!("/users/{chris_id}"),
        Some(json!({ "is_admin": false })),
        Some(chris.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    let (status, _, _) = send(
        &app,
        Method::DELETE,
        &format!("/users/{chris_id}"),
        None,
        Some(chris.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _, _) = send(
        &app,
        Method::PUT,
        &format!("/users/{sam_id}/password"),
        Some(json!({ "password": "reset by admin" })),
        Some(chris.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _, _) = send(&app, Method::GET, "/spools", None, Some(sam_cookie.clone())).await;
    assert_eq!(
        status,
        StatusCode::UNAUTHORIZED,
        "a reset signs the account out"
    );
    let (status, _, _) = send(&app, Method::GET, "/stats", None, Some(sam_bearer)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "a reset revokes tokens");
    let (status, _, _) = send(
        &app,
        Method::POST,
        "/users",
        creds("kid", "kid password"),
        Some(chris.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let (status, _, _) = send(
        &app,
        Method::DELETE,
        &format!("/users/{sam_id}"),
        None,
        Some(chris.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, _, users) = send(&app, Method::GET, "/users", None, Some(chris)).await;
    assert_eq!(users.as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn sign_in_attempts_are_limited() {
    let pool = test_db().await;
    let app = routes::api(state(pool));
    let creds = |p: &str| Some(json!({ "username": "chris", "password": p }));
    let (status, _, _) = send(
        &app,
        Method::POST,
        "/auth/register",
        creds("correct horse"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    for _ in 0..rollcall::ratelimit::LOGIN_FAILURES {
        let (status, _, _) = send(
            &app,
            Method::POST,
            "/auth/login",
            creds("wrong password"),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }
    // Even the right password waits now.
    let (status, h, body) = send(
        &app,
        Method::POST,
        "/auth/login",
        creds("correct horse"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS, "{body}");
    assert!(
        h[header::RETRY_AFTER]
            .to_str()
            .unwrap()
            .parse::<u64>()
            .unwrap()
            > 0
    );
    assert_eq!(body["error"]["code"], "too_many_requests");
    // Sent all at once, they can't all slip past before the first is counted.
    let fresh = routes::api(state(test_db().await));
    let burst = (0..25).map(|_| {
        let app = fresh.clone();
        async move {
            send(
                &app,
                Method::POST,
                "/auth/login",
                creds("wrong password"),
                None,
            )
            .await
            .0
        }
    });
    let statuses = futures_util::future::join_all(burst).await;
    let checked = statuses
        .iter()
        .filter(|s| **s == StatusCode::UNAUTHORIZED)
        .count();
    assert_eq!(
        checked,
        rollcall::ratelimit::LOGIN_FAILURES as usize,
        "{statuses:?}"
    );
    // The address is the connection's: a header naming another one changes
    // nothing unless it comes from a trusted proxy.
    let req = Request::builder()
        .method(Method::POST)
        .uri("/auth/login")
        .header("content-type", "application/json")
        .header("x-forwarded-for", "203.0.113.7")
        .body(Body::from(creds("correct horse").unwrap().to_string()))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::TOO_MANY_REQUESTS);
}

#[tokio::test]
async fn wrong_current_passwords_are_limited() {
    let app = routes::api(state(test_db().await));
    let (status, h, _) = send(
        &app,
        Method::POST,
        "/auth/register",
        Some(json!({ "username": "chris", "password": "correct horse" })),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let me = cookie(&h);
    let change = |current: &str| {
        Some(json!({ "current_password": current, "new_password": "battery staple" }))
    };
    for _ in 0..rollcall::ratelimit::LOGIN_FAILURES {
        let (status, _, _) = send(
            &app,
            Method::PUT,
            "/account/password",
            change("wrong password"),
            Some(me.clone()),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }
    // Even the right one waits now.
    let (status, h, body) = send(
        &app,
        Method::PUT,
        "/account/password",
        change("correct horse"),
        Some(me),
    )
    .await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS, "{body}");
    assert!(h.contains_key(header::RETRY_AFTER));
}

/// A session slides forward while it is used, but ends 90 days after
/// signing in whatever happens.
#[tokio::test]
async fn sessions_end_ninety_days_after_signing_in() {
    use chrono::{DateTime, Duration, Utc};
    let pool = test_db().await;
    let app = routes::api(state(pool.clone()));
    let (status, h, _) = send(
        &app,
        Method::POST,
        "/auth/register",
        Some(json!({ "username": "chris", "password": "correct horse" })),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let session = cookie(&h);
    let age = |days: i64, expires_in: Duration| {
        let pool = pool.clone();
        async move {
            let now = rollcall::db::now();
            pool.run(
                rollcall::db::q("UPDATE sessions SET created_at = $1, expires_at = $2")
                    .bind(now - Duration::days(days))
                    .bind(now + expires_in),
            )
            .await
            .unwrap();
        }
    };
    let expires_at = || {
        let pool = pool.clone();
        async move {
            let at: DateTime<Utc> = pool
                .scalar(rollcall::db::q("SELECT expires_at FROM sessions"))
                .await
                .unwrap();
            at
        }
    };

    // In use after 60 days: slid forward the usual 30.
    age(60, Duration::hours(2)).await;
    let (status, _, _) = send(&app, Method::GET, "/spools", None, Some(session.clone())).await;
    assert_eq!(status, StatusCode::OK);
    let left = expires_at().await - Utc::now();
    assert!(
        left > Duration::days(29) && left <= Duration::days(30),
        "{left}"
    );

    // After 89 days there is only a day left to slide into.
    age(89, Duration::hours(2)).await;
    let (status, _, _) = send(&app, Method::GET, "/spools", None, Some(session.clone())).await;
    assert_eq!(status, StatusCode::OK);
    let left = expires_at().await - Utc::now();
    assert!(
        left > Duration::hours(23) && left <= Duration::days(1),
        "{left}"
    );

    // After 90 it is over, even if its expiry said otherwise, and it's gone.
    age(90, Duration::days(20)).await;
    let (status, _, _) = send(&app, Method::GET, "/spools", None, Some(session.clone())).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let left: i64 = pool
        .scalar(rollcall::db::q("SELECT count(*) FROM sessions"))
        .await
        .unwrap();
    assert_eq!(left, 0);
}

/// Signs in and returns the session cookie.
async fn a3_sign_in(app: &Router, username: &str, password: &str) -> (header::HeaderName, String) {
    let (status, h, body) = send(
        app,
        Method::POST,
        "/auth/login",
        Some(json!({ "username": username, "password": password })),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    cookie(&h)
}

/// Makes an API token as `auth` and returns it as a Bearer header.
pub(crate) async fn a3_token(
    app: &Router,
    auth: &(header::HeaderName, String),
    body: Value,
) -> (header::HeaderName, String) {
    let (status, _, tok) = send(
        app,
        Method::POST,
        "/account/tokens",
        Some(body),
        Some(auth.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{tok}");
    (
        header::AUTHORIZATION,
        format!("Bearer {}", tok["secret"].as_str().unwrap()),
    )
}

/// An admin (the first account), a member and a viewer, each signed in.
pub(crate) async fn a3_three_roles(
    app: &Router,
) -> (
    (header::HeaderName, String),
    (header::HeaderName, String),
    (header::HeaderName, String),
) {
    let (status, h, admin) = send(
        app,
        Method::POST,
        "/auth/register",
        Some(json!({ "username": "ada", "password": "admin password" })),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{admin}");
    assert_eq!(admin["role"], "admin");
    assert_eq!(admin["is_admin"], true);
    let ada = cookie(&h);
    // An admin adds accounts, as a member unless it says otherwise.
    let (status, _, mem) = send(
        app,
        Method::POST,
        "/users",
        Some(json!({ "username": "mel", "password": "member password" })),
        Some(ada.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{mem}");
    assert_eq!(mem["role"], "member");
    assert_eq!(mem["is_admin"], false);
    let (status, _, viewer) = send(
        app,
        Method::POST,
        "/users",
        Some(json!({ "username": "vic", "password": "viewer password", "role": "viewer" })),
        Some(ada.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{viewer}");
    assert_eq!(viewer["role"], "viewer");
    assert_eq!(viewer["is_admin"], false);
    let mel = a3_sign_in(app, "mel", "member password").await;
    let vic = a3_sign_in(app, "vic", "viewer password").await;
    (ada, mel, vic)
}

#[tokio::test]
async fn roles_decide_who_can_change_things() {
    let pool = test_db().await;
    let st = state(pool.clone());
    let app = routes::api(st.clone());
    let (ada, mel, vic) = a3_three_roles(&app).await;

    // Everyone reads; admins and members write; a viewer doesn't.
    for who in [&ada, &mel, &vic] {
        let (status, _, _) = send(&app, Method::GET, "/spools", None, Some(who.clone())).await;
        assert_eq!(status, StatusCode::OK);
    }
    let mut ids = Vec::new();
    for who in [&ada, &mel] {
        let (status, _, spool) = send(
            &app,
            Method::POST,
            "/spools",
            Some(new_spool("Black", "#000000", 800.0)),
            Some(who.clone()),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{spool}");
        ids.push(spool["id"].as_str().unwrap().to_string());
    }
    let (status, _, refused) = send(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Black", "#000000", 800.0)),
        Some(vic.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");
    assert_eq!(refused["error"]["code"], "view_only");
    assert!(
        refused["error"]["message"]
            .as_str()
            .unwrap()
            .contains("view only"),
        "{refused}"
    );

    // Registering makes a member, never an admin or a viewer.
    let (status, _, _) = send(
        &app,
        Method::PUT,
        "/admin/settings",
        Some(json!({ "registration_enabled": true })),
        Some(ada.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _, reg) = send(
        &app,
        Method::POST,
        "/auth/register",
        Some(json!({ "username": "rae", "password": "registered pw", "role": "admin" })),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{reg}");
    assert_eq!(reg["role"], "member");

    // The signed-in account says its role.
    let (_, _, me) = send(&app, Method::GET, "/auth/status", None, Some(vic.clone())).await;
    assert_eq!(me["user"]["role"], "viewer");
    assert_eq!(me["user"]["is_admin"], false);

    // What a viewer sees is what is shared with it: here, all of the
    // admin's locations at once.
    let (status, _, shelf) = send(
        &app,
        Method::POST,
        "/locations/shelf",
        None,
        Some(ada.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{shelf}");
    let shelf_id = shelf["id"].as_str().unwrap();
    let ada_spool = &ids[0];
    let (status, _, moved) = send(
        &app,
        Method::POST,
        &format!("/spools/{ada_spool}/move"),
        Some(json!({ "location_id": shelf_id })),
        Some(ada.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{moved}");
    let (_, _, seen) = send(&app, Method::GET, "/spools", None, Some(vic.clone())).await;
    assert_eq!(seen.as_array().unwrap().len(), 0);
    let (status, _, shared) = send(
        &app,
        Method::PUT,
        "/locations/shares",
        Some(json!({ "username": "vic", "access": "edit" })),
        Some(ada.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{shared}");
    assert_eq!(shared["locations"], 1);
    let (_, _, seen) = send(&app, Method::GET, "/spools", None, Some(vic.clone())).await;
    assert_eq!(seen.as_array().unwrap().len(), 1, "{seen}");
    assert_eq!(seen[0]["id"], ada_spool.as_str());
    let (status, _, one) = send(
        &app,
        Method::GET,
        &format!("/spools/{ada_spool}"),
        None,
        Some(vic.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{one}");
    // Shared to edit, and still not a viewer's to change.
    let (status, _, refused) = send(
        &app,
        Method::POST,
        &format!("/spools/{ada_spool}/weight"),
        Some(json!({ "kind": "quick_adjust", "delta_g": -10 })),
        Some(vic.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");
    assert_eq!(refused["error"]["code"], "view_only");
    let (_, _, after) = send(
        &app,
        Method::GET,
        &format!("/spools/{ada_spool}"),
        None,
        Some(ada.clone()),
    )
    .await;
    assert_eq!(after["remaining_weight_g"], 800.0);

    // Every kind of change is refused in the same place: the scale, a
    // printer connection, a notification test, an upload, settings, MCP's
    // own setting, leaving a share, and what only admins do.
    let nil = "00000000-0000-0000-0000-000000000000";
    for (method, uri, body) in [
        (
            Method::POST,
            "/spools/scale".to_string(),
            json!({ "spool": ada_spool, "weight_g": 500 }),
        ),
        (
            Method::PUT,
            format!("/printers/{nil}/connection"),
            json!({ "connector_id": null, "kind": "moonraker", "host": "printer.local" }),
        ),
        (
            Method::POST,
            format!("/notifications/channels/{nil}/test"),
            json!({}),
        ),
        (Method::POST, "/photos".to_string(), json!({})),
        (Method::PATCH, format!("/photos/{nil}"), json!({})),
        (Method::POST, "/models".to_string(), json!({})),
        (Method::PUT, "/settings".to_string(), json!({})),
        (
            Method::PUT,
            "/mcp/settings".to_string(),
            json!({ "write": true }),
        ),
        (
            Method::POST,
            "/locations".to_string(),
            json!({ "name": "Mine", "kind": "shelf" }),
        ),
        (
            Method::DELETE,
            format!("/locations/{shelf_id}/shares/{nil}"),
            json!({}),
        ),
        (Method::DELETE, format!("/spools/{ada_spool}"), json!({})),
        (Method::POST, "/prints".to_string(), json!({})),
        (Method::POST, "/equipment".to_string(), json!({})),
        (Method::POST, "/admin/backups".to_string(), json!({})),
        (
            Method::PUT,
            format!("/users/{nil}"),
            json!({ "role": "admin" }),
        ),
    ] {
        let (status, _, body) =
            send(&app, method.clone(), &uri, Some(body), Some(vic.clone())).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{method} {uri}: {body}");
        assert_eq!(body["error"]["code"], "view_only", "{method} {uri}: {body}");
    }
    // What only admins read stays theirs.
    let (status, _, body) = send(&app, Method::GET, "/users", None, Some(vic.clone())).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["error"]["code"], "forbidden");

    // MCP: a viewer's assistant looks, and is never offered a tool that
    // changes things, even with changes turned on for the account.
    let vic_id: uuid::Uuid = {
        let (_, _, users) = send(&app, Method::GET, "/users", None, Some(ada.clone())).await;
        users
            .as_array()
            .unwrap()
            .iter()
            .find(|u| u["username"] == "vic")
            .unwrap()["id"]
            .as_str()
            .unwrap()
            .parse()
            .unwrap()
    };
    rollcall::repo::settings::set_mcp_write(&pool, vic_id, true)
        .await
        .unwrap();
    let rpc = |method: &str, params: Value| json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params });
    let (status, _, listed) = send(
        &app,
        Method::POST,
        "/mcp",
        Some(rpc("tools/list", json!({}))),
        Some(vic.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{listed}");
    let names: Vec<&str> = listed["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert!(names.contains(&"search_spools"), "{names:?}");
    assert!(!names.contains(&"log_print"), "{names:?}");
    let (_, _, found) = send(
        &app,
        Method::POST,
        "/mcp",
        Some(rpc(
            "tools/call",
            json!({ "name": "search_spools", "arguments": {} }),
        )),
        Some(vic.clone()),
    )
    .await;
    assert_eq!(found["result"]["isError"], false, "{found}");
    assert_eq!(found["result"]["structuredContent"]["count"], 1);
    let (_, _, logged) = send(
        &app,
        Method::POST,
        "/mcp",
        Some(rpc(
            "tools/call",
            json!({ "name": "log_print", "arguments": { "spool": ada_spool, "grams": 5 } }),
        )),
        Some(vic.clone()),
    )
    .await;
    assert_eq!(logged["result"]["isError"], true, "{logged}");
    assert!(
        logged["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("view only"),
        "{logged}"
    );
    assert!(!names.contains(&"start_drying"), "{names:?}");
    assert!(!names.contains(&"finish_drying"), "{names:?}");
    assert!(names.contains(&"list_dryers"), "{names:?}");
    let (_, _, ended) = send(
        &app,
        Method::POST,
        "/mcp",
        Some(rpc(
            "tools/call",
            json!({ "name": "finish_drying", "arguments": { "spool": ada_spool } }),
        )),
        Some(vic.clone()),
    )
    .await;
    assert_eq!(ended["result"]["isError"], true, "{ended}");
    assert!(
        ended["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("view only"),
        "{ended}"
    );
    let (_, _, dried) = send(
        &app,
        Method::POST,
        "/mcp",
        Some(rpc(
            "tools/call",
            json!({ "name": "start_drying", "arguments": { "spools": [ada_spool] } }),
        )),
        Some(vic.clone()),
    )
    .await;
    assert_eq!(dried["result"]["isError"], true, "{dried}");
    assert!(
        dried["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("view only"),
        "{dried}"
    );
    let (_, _, after) = send(
        &app,
        Method::GET,
        &format!("/spools/{ada_spool}"),
        None,
        Some(ada.clone()),
    )
    .await;
    assert_eq!(after["remaining_weight_g"], 800.0);

    // An admin changes the role, and it takes effect on the next request.
    let (status, _, now) = send(
        &app,
        Method::PUT,
        &format!("/users/{vic_id}"),
        Some(json!({ "role": "member" })),
        Some(ada.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{now}");
    assert_eq!(now["role"], "member");
    let (status, _, made) = send(
        &app,
        Method::POST,
        "/locations",
        Some(json!({ "name": "Mine", "kind": "shelf" })),
        Some(vic.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{made}");
    // Older clients send is_admin: false takes admin away and nothing
    // else, so a viewer stays one; true makes an admin.
    for (body, role) in [
        (json!({ "role": "viewer" }), "viewer"),
        (json!({ "is_admin": false }), "viewer"),
        (json!({ "is_admin": true }), "admin"),
        (json!({ "is_admin": false }), "member"),
    ] {
        let (status, _, now) = send(
            &app,
            Method::PUT,
            &format!("/users/{vic_id}"),
            Some(body.clone()),
            Some(ada.clone()),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}: {now}");
        assert_eq!(now["role"], role, "{body}");
        assert_eq!(now["is_admin"], role == "admin", "{body}");
    }
    let (status, _, _) = send(
        &app,
        Method::PUT,
        &format!("/users/{vic_id}"),
        Some(json!({})),
        Some(ada.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _, _) = send(
        &app,
        Method::PUT,
        &format!("/users/{vic_id}"),
        Some(json!({ "role": "owner" })),
        Some(ada.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    // Sharing everything stops in one go too.
    let (status, _, _) = send(
        &app,
        Method::DELETE,
        &format!("/locations/shares/{vic_id}"),
        None,
        Some(ada.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, _, seen) = send(&app, Method::GET, "/spools", None, Some(vic.clone())).await;
    assert_eq!(seen.as_array().unwrap().len(), 0);
    let (status, _, _) = send(
        &app,
        Method::DELETE,
        &format!("/locations/shares/{vic_id}"),
        None,
        Some(ada.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    // By username as well, which is what the page has.
    let (status, _, shared) = send(
        &app,
        Method::PUT,
        "/locations/shares",
        Some(json!({ "username": "Vic" })),
        Some(ada.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{shared}");
    let (_, _, seen) = send(&app, Method::GET, "/spools", None, Some(vic.clone())).await;
    assert_eq!(seen[0]["access"], "view", "view unless it says edit");
    let (status, _, _) = send(
        &app,
        Method::DELETE,
        "/locations/shares/VIC",
        None,
        Some(ada.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _, _) = send(
        &app,
        Method::DELETE,
        "/locations/shares/nobody",
        None,
        Some(ada.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _, body) = send(
        &app,
        Method::PUT,
        "/locations/shares",
        Some(json!({ "username": "nobody" })),
        Some(ada.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    let (status, _, body) = send(
        &app,
        Method::PUT,
        "/locations/shares",
        Some(json!({ "username": "ada" })),
        Some(mel.clone()),
    )
    .await;
    // Every account has its shelf to share.
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["locations"], 1);
    st.events.close();
}

#[tokio::test]
async fn a_viewer_looks_after_its_own_sign_in() {
    let pool = test_db().await;
    let st = state(pool.clone());
    // Under /api, as it is served, so the paths are the ones in use.
    let app = Router::new().nest("/api", routes::api(st.clone()));
    let at = |path: &str| format!("/api{path}");
    let (status, _, _) = send(
        &app,
        Method::POST,
        &at("/auth/register"),
        Some(json!({ "username": "ada", "password": "admin password" })),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let ada = a3_sign_in_at(&app, "/api", "ada", "admin password").await;
    let (status, _, _) = send(
        &app,
        Method::POST,
        &at("/users"),
        Some(json!({ "username": "vic", "password": "viewer password", "role": "viewer" })),
        Some(ada.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let vic = a3_sign_in_at(&app, "/api", "vic", "viewer password").await;
    let second = a3_sign_in_at(&app, "/api", "vic", "viewer password").await;

    // Its own tokens, which only ever read.
    let (status, _, tok) = send(
        &app,
        Method::POST,
        &at("/account/tokens"),
        Some(json!({ "name": "dashboard" })),
        Some(vic.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{tok}");
    assert_eq!(tok["scope"], "read");
    let bearer = (
        header::AUTHORIZATION,
        format!("Bearer {}", tok["secret"].as_str().unwrap()),
    );
    let (status, _, body) = send(
        &app,
        Method::POST,
        &at("/account/tokens"),
        Some(json!({ "name": "more", "scope": "write" })),
        Some(vic.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    let (status, _, _) = send(
        &app,
        Method::GET,
        &at("/spools"),
        None,
        Some(bearer.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _, body) = send(
        &app,
        Method::POST,
        &at("/spools"),
        Some(new_spool("Black", "#000000", 800.0)),
        Some(bearer.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["error"]["code"], "view_only");
    // A token doesn't manage the account: only the signed-in viewer does.
    let (status, _, body) = send(
        &app,
        Method::POST,
        &at("/account/tokens"),
        Some(json!({ "name": "another" })),
        Some(bearer.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    let (status, _, body) = send(
        &app,
        Method::PUT,
        &at("/account/password"),
        Some(json!({ "current_password": "viewer password", "new_password": "token changed it" })),
        Some(bearer.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    let (_, _, list) = send(
        &app,
        Method::GET,
        &at("/account/tokens"),
        None,
        Some(vic.clone()),
    )
    .await;
    assert_eq!(list.as_array().unwrap().len(), 1);
    let (status, _, _) = send(
        &app,
        Method::DELETE,
        &at(&format!("/account/tokens/{}", tok["id"].as_str().unwrap())),
        None,
        Some(vic.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _, _) = send(&app, Method::GET, &at("/spools"), None, Some(bearer)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    // Its own password, which signs its other sessions out.
    let (status, _, body) = send(
        &app,
        Method::PUT,
        &at("/account/password"),
        Some(json!({ "current_password": "viewer password", "new_password": "a new password" })),
        Some(vic.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
    let (status, _, _) = send(&app, Method::GET, &at("/spools"), None, Some(second)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _, _) = send(&app, Method::GET, &at("/spools"), None, Some(vic.clone())).await;
    assert_eq!(status, StatusCode::OK);

    // And signing out.
    let (status, _, _) = send(
        &app,
        Method::POST,
        &at("/auth/logout"),
        None,
        Some(vic.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _, _) = send(&app, Method::GET, &at("/spools"), None, Some(vic)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    a3_sign_in_at(&app, "/api", "vic", "a new password").await;
    st.events.close();
}

/// `a3_sign_in` for an API served under a prefix.
async fn a3_sign_in_at(
    app: &Router,
    prefix: &str,
    username: &str,
    password: &str,
) -> (header::HeaderName, String) {
    let (status, h, body) = send(
        app,
        Method::POST,
        &format!("{prefix}/auth/login"),
        Some(json!({ "username": username, "password": password })),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    cookie(&h)
}

#[tokio::test]
async fn the_last_admin_stays_an_admin() {
    let pool = test_db().await;
    let st = state(pool.clone());
    let app = routes::api(st.clone());
    let (ada, mel, _) = a3_three_roles(&app).await;
    let (_, _, users) = send(&app, Method::GET, "/users", None, Some(ada.clone())).await;
    let id_of = |name: &str| {
        users
            .as_array()
            .unwrap()
            .iter()
            .find(|u| u["username"] == name)
            .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string()
    };
    let (ada_id, mel_id) = (id_of("ada"), id_of("mel"));

    // Not demoted, not made a viewer, not deleted.
    for body in [
        json!({ "role": "member" }),
        json!({ "role": "viewer" }),
        json!({ "is_admin": false }),
    ] {
        let (status, _, refused) = send(
            &app,
            Method::PUT,
            &format!("/users/{ada_id}"),
            Some(body.clone()),
            Some(ada.clone()),
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT, "{body}: {refused}");
    }
    let (status, _, _) = send(
        &app,
        Method::DELETE,
        &format!("/users/{ada_id}"),
        None,
        Some(ada.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (_, _, me) = send(&app, Method::GET, "/auth/status", None, Some(ada.clone())).await;
    assert_eq!(me["user"]["role"], "admin");

    // With a second admin, the first can step down, and then the second
    // is the last one.
    let (status, _, now) = send(
        &app,
        Method::PUT,
        &format!("/users/{mel_id}"),
        Some(json!({ "role": "admin" })),
        Some(ada.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{now}");
    let (status, _, now) = send(
        &app,
        Method::PUT,
        &format!("/users/{ada_id}"),
        Some(json!({ "role": "viewer" })),
        Some(ada.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{now}");
    assert_eq!(now["role"], "viewer");
    let (status, _, _) = send(&app, Method::GET, "/users", None, Some(ada.clone())).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _, refused) = send(
        &app,
        Method::PUT,
        &format!("/users/{mel_id}"),
        Some(json!({ "role": "viewer" })),
        Some(mel.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    // An admin can't be deleted while it is the only one, by anyone.
    assert!(
        rollcall::repo::accounts::delete_user(&pool, mel_id.parse().unwrap())
            .await
            .is_err()
    );
    st.events.close();
}

#[tokio::test]
async fn api_token_scopes() {
    let pool = test_db().await;
    let st = state(pool.clone());
    let app = routes::api(st.clone());
    let (ada, mel, _) = a3_three_roles(&app).await;
    let spool = || Some(new_spool("Black", "#000000", 800.0));

    // A new token is `write` unless it says otherwise, and doesn't expire.
    let (status, _, tok) = send(
        &app,
        Method::POST,
        "/account/tokens",
        Some(json!({ "name": "slicer" })),
        Some(ada.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{tok}");
    assert_eq!(tok["scope"], "write");
    assert!(tok["expires_at"].is_null());
    assert_eq!(tok["expired"], false);
    let (status, _, body) = send(
        &app,
        Method::POST,
        "/account/tokens",
        Some(json!({ "name": "x", "scope": "everything" })),
        Some(ada.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");

    let read = a3_token(&app, &ada, json!({ "name": "dashboard", "scope": "read" })).await;
    let write = a3_token(&app, &ada, json!({ "name": "slicer", "scope": "write" })).await;
    let full = a3_token(&app, &ada, json!({ "name": "backups", "scope": "full" })).await;
    let member_full = a3_token(&app, &mel, json!({ "name": "mine", "scope": "full" })).await;

    // read: looks, and that is all.
    let (status, _, _) = send(&app, Method::GET, "/spools", None, Some(read.clone())).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _, body) = send(&app, Method::POST, "/spools", spool(), Some(read.clone())).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["error"]["code"], "token_scope");
    assert!(
        body["error"]["message"]
            .as_str()
            .unwrap()
            .contains("read-only"),
        "{body}"
    );
    let (status, _, body) = send(
        &app,
        Method::POST,
        "/spools/scale",
        Some(json!({ "spool": "x", "weight_g": 1 })),
        Some(read.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    // Not what only admins read, either, though its account is one.
    for uri in [
        "/users",
        "/admin/backups",
        "/admin/settings",
        "/admin/backups/x.zip",
    ] {
        let (status, _, body) = send(&app, Method::GET, uri, None, Some(read.clone())).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{uri}: {body}");
        assert_eq!(body["error"]["code"], "token_scope", "{uri}");
    }

    // write: what a member does, and nothing that needs an admin.
    let (status, _, made) = send(&app, Method::POST, "/spools", spool(), Some(write.clone())).await;
    assert_eq!(status, StatusCode::CREATED, "{made}");
    let spool_id = made["id"].as_str().unwrap().to_string();
    for (method, uri, body) in [
        (Method::GET, "/users", None),
        (Method::GET, "/admin/backups", None),
        (Method::GET, "/admin/backups/x.zip", None),
        (Method::POST, "/admin/backups", None),
        (Method::POST, "/admin/backups/x.zip/restore", None),
        (
            Method::PUT,
            "/admin/settings",
            Some(json!({ "registration_enabled": true })),
        ),
        (
            Method::POST,
            "/users",
            Some(json!({ "username": "eve", "password": "long enough now" })),
        ),
    ] {
        let (status, _, answer) = send(&app, method.clone(), uri, body, Some(write.clone())).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{method} {uri}: {answer}");
        assert_eq!(answer["error"]["code"], "token_scope", "{method} {uri}");
    }
    // A token can't make one that does more than it may.
    let (status, _, body) = send(
        &app,
        Method::POST,
        "/account/tokens",
        Some(json!({ "name": "more", "scope": "full" })),
        Some(write.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    let (status, _, body) = send(
        &app,
        Method::POST,
        "/account/tokens",
        Some(json!({ "name": "same", "scope": "write" })),
        Some(write.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");

    // full: whatever its account can do, so an admin's reaches the admin
    // pages and a member's doesn't.
    let (status, _, _) = send(&app, Method::GET, "/users", None, Some(full.clone())).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _, _) = send(
        &app,
        Method::GET,
        "/admin/backups",
        None,
        Some(full.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _, _) = send(
        &app,
        Method::POST,
        "/spools",
        spool(),
        Some(member_full.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let (status, _, body) =
        send(&app, Method::GET, "/users", None, Some(member_full.clone())).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["error"]["code"], "forbidden");

    // A token from before tokens had a scope has none in its row, and
    // goes on doing what its account can.
    let (_, _, users) = send(&app, Method::GET, "/users", None, Some(ada.clone())).await;
    let ada_id: uuid::Uuid = users
        .as_array()
        .unwrap()
        .iter()
        .find(|u| u["username"] == "ada")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    let old = rollcall::auth::new_secret();
    pool.run(
        rollcall::db::q(
            "INSERT INTO api_tokens (id, user_id, name, token_hash, created_at) \
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(uuid::Uuid::now_v7())
        .bind(ada_id)
        .bind("from 0.1")
        .bind(rollcall::auth::hash_secret(&old))
        .bind(rollcall::db::now()),
    )
    .await
    .unwrap();
    let old = (header::AUTHORIZATION, format!("Bearer {old}"));
    let (status, _, _) = send(&app, Method::GET, "/users", None, Some(old.clone())).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _, _) = send(&app, Method::POST, "/spools", spool(), Some(old)).await;
    assert_eq!(status, StatusCode::CREATED);
    let (_, _, list) = send(
        &app,
        Method::GET,
        "/account/tokens",
        None,
        Some(ada.clone()),
    )
    .await;
    let scopes: Vec<(&str, &str)> = list
        .as_array()
        .unwrap()
        .iter()
        .map(|t| (t["name"].as_str().unwrap(), t["scope"].as_str().unwrap()))
        .collect();
    assert!(scopes.contains(&("from 0.1", "full")), "{scopes:?}");
    assert!(scopes.contains(&("dashboard", "read")), "{scopes:?}");

    // MCP honours the scope: with changes on for the account, a read
    // token's assistant still only looks, and a write token's can log.
    rollcall::repo::settings::set_mcp_write(&pool, ada_id, true)
        .await
        .unwrap();
    let rpc = |method: &str, params: Value| json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params });
    let log = rpc(
        "tools/call",
        json!({ "name": "log_print", "arguments": { "spool": spool_id, "grams": 20 } }),
    );
    let (status, _, listed) = send(
        &app,
        Method::POST,
        "/mcp",
        Some(rpc("tools/list", json!({}))),
        Some(read.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{listed}");
    let listed = listed["result"]["tools"].to_string();
    assert!(listed.contains("search_spools") && !listed.contains("log_print"));
    let (_, _, refused) = send(
        &app,
        Method::POST,
        "/mcp",
        Some(log.clone()),
        Some(read.clone()),
    )
    .await;
    assert_eq!(refused["result"]["isError"], true, "{refused}");
    assert!(
        refused["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("read-only"),
        "{refused}"
    );
    for (name, arguments) in [
        ("start_drying", json!({ "spools": [spool_id] })),
        ("finish_drying", json!({ "spool": spool_id })),
    ] {
        assert!(!listed.contains(name), "{listed}");
        let call = rpc(
            "tools/call",
            json!({ "name": name, "arguments": arguments }),
        );
        let (_, _, refused) =
            send(&app, Method::POST, "/mcp", Some(call), Some(read.clone())).await;
        assert_eq!(refused["result"]["isError"], true, "{name}: {refused}");
        assert!(
            refused["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("read-only"),
            "{name}: {refused}"
        );
    }
    let (_, _, listed) = send(
        &app,
        Method::POST,
        "/mcp",
        Some(rpc("tools/list", json!({}))),
        Some(write.clone()),
    )
    .await;
    assert!(listed["result"]["tools"].to_string().contains("log_print"));
    let (_, _, done) = send(&app, Method::POST, "/mcp", Some(log), Some(write.clone())).await;
    assert_eq!(done["result"]["isError"], false, "{done}");
    assert_eq!(
        done["result"]["structuredContent"]["spool"]["remaining_g"],
        780.0
    );

    // A token never does more than its account: when the admin becomes a
    // viewer, even its full token only reads.
    let (_, _, users) = send(&app, Method::GET, "/users", None, Some(ada.clone())).await;
    let mel_id = users
        .as_array()
        .unwrap()
        .iter()
        .find(|u| u["username"] == "mel")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    send(
        &app,
        Method::PUT,
        &format!("/users/{mel_id}"),
        Some(json!({ "role": "admin" })),
        Some(ada.clone()),
    )
    .await;
    let (status, _, _) = send(
        &app,
        Method::PUT,
        &format!("/users/{ada_id}"),
        Some(json!({ "role": "viewer" })),
        Some(mel.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _, _) = send(&app, Method::GET, "/spools", None, Some(full.clone())).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _, body) = send(&app, Method::POST, "/spools", spool(), Some(full.clone())).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["error"]["code"], "view_only");
    let (status, _, _) = send(&app, Method::GET, "/users", None, Some(full)).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    st.events.close();
}

#[tokio::test]
async fn api_tokens_expire() {
    let pool = test_db().await;
    let st = state(pool.clone());
    let app = routes::api(st.clone());
    let (ada, _, _) = a3_three_roles(&app).await;

    for days in [0, -3, 3651] {
        let (status, _, body) = send(
            &app,
            Method::POST,
            "/account/tokens",
            Some(json!({ "name": "bad", "expires_in_days": days })),
            Some(ada.clone()),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{days}: {body}");
    }
    let (status, _, tok) = send(
        &app,
        Method::POST,
        "/account/tokens",
        Some(json!({ "name": "for a month", "expires_in_days": 30 })),
        Some(ada.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{tok}");
    assert_eq!(tok["expired"], false);
    let ends: chrono::DateTime<chrono::Utc> = tok["expires_at"].as_str().unwrap().parse().unwrap();
    let days = (ends - chrono::Utc::now()).num_hours();
    assert!((30 * 24 - 1..=30 * 24).contains(&days), "{ends}");
    let bearer = (
        header::AUTHORIZATION,
        format!("Bearer {}", tok["secret"].as_str().unwrap()),
    );
    let (status, _, _) = send(&app, Method::GET, "/spools", None, Some(bearer.clone())).await;
    assert_eq!(status, StatusCode::OK);

    // Its last day passes.
    let id: uuid::Uuid = tok["id"].as_str().unwrap().parse().unwrap();
    pool.run(
        rollcall::db::q("UPDATE api_tokens SET expires_at = $1 WHERE id = $2")
            .bind(rollcall::db::now() - chrono::Duration::minutes(1))
            .bind(id),
    )
    .await
    .unwrap();
    let (status, _, body) = send(&app, Method::GET, "/spools", None, Some(bearer.clone())).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
    assert_eq!(body["error"]["code"], "unauthorized");
    assert!(
        body["error"]["message"]
            .as_str()
            .unwrap()
            .contains("expired"),
        "{body}"
    );
    let (status, _, who) = send(&app, Method::GET, "/auth/status", None, Some(bearer)).await;
    assert_eq!(status, StatusCode::OK);
    assert!(who["user"].is_null(), "{who}");
    // It stays in the list, marked, until it is removed.
    let (_, _, list) = send(
        &app,
        Method::GET,
        "/account/tokens",
        None,
        Some(ada.clone()),
    )
    .await;
    assert_eq!(list[0]["name"], "for a month");
    assert_eq!(list[0]["expired"], true);
    let (status, _, _) = send(
        &app,
        Method::DELETE,
        &format!("/account/tokens/{id}"),
        None,
        Some(ada),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    st.events.close();
}

/// A backup made before accounts had roles has only `is_admin`, and no
/// scope on its tokens: its admins come back as admins, everyone else as a
/// member, and its tokens do what they did.
#[tokio::test]
async fn an_older_backup_keeps_its_admins() {
    use std::io::{Read, Write};
    let pool = test_db().await;
    let st = state(pool.clone());
    let app = routes::api(st.clone());
    let (ada, _, _) = a3_three_roles(&app).await;
    let token = a3_token(&app, &ada, json!({ "name": "narrow", "scope": "read" })).await;

    let uploads = test_upload_dir();
    let dir = test_upload_dir();
    let file = rollcall::backup::create(&pool, &uploads, &dir)
        .await
        .unwrap();

    // The same backup as 0.1 would have written it.
    let mut zip = zip::ZipArchive::new(std::fs::File::open(dir.join(&file.name)).unwrap()).unwrap();
    let mut text = String::new();
    zip.by_name("rollcall.json")
        .unwrap()
        .read_to_string(&mut text)
        .unwrap();
    let mut data: Value = serde_json::from_str(&text).unwrap();
    let roles: Vec<String> = data["tables"]["users"]
        .as_array()
        .unwrap()
        .iter()
        .map(|u| u["role"].as_str().unwrap().to_string())
        .collect();
    assert!(roles.contains(&"viewer".to_string()), "{roles:?}");
    for user in data["tables"]["users"].as_array_mut().unwrap() {
        user.as_object_mut().unwrap().remove("role");
    }
    for t in data["tables"]["api_tokens"].as_array_mut().unwrap() {
        let t = t.as_object_mut().unwrap();
        assert!(t.remove("scope").is_some());
        t.remove("expires_at");
    }
    let old = dir.join("from-0.1.zip");
    let mut out = zip::ZipWriter::new(std::fs::File::create(&old).unwrap());
    out.start_file("rollcall.json", zip::write::SimpleFileOptions::default())
        .unwrap();
    out.write_all(data.to_string().as_bytes()).unwrap();
    out.finish().unwrap();

    rollcall::backup::restore(&pool, &uploads, &old)
        .await
        .unwrap();
    // The token is from the backup, and has full access again as it had.
    let (status, _, users) = send(&app, Method::GET, "/users", None, Some(token.clone())).await;
    assert_eq!(status, StatusCode::OK, "{users}");
    let role = |name: &str| {
        let u = users
            .as_array()
            .unwrap()
            .iter()
            .find(|u| u["username"] == name)
            .unwrap();
        (
            u["role"].as_str().unwrap().to_string(),
            u["is_admin"] == true,
        )
    };
    assert_eq!(role("ada"), ("admin".to_string(), true));
    assert_eq!(role("mel"), ("member".to_string(), false));
    assert_eq!(role("vic"), ("member".to_string(), false));

    // A backup with roles restores them as they were.
    rollcall::backup::restore(&pool, &uploads, &dir.join(&file.name))
        .await
        .unwrap();
    let (status, _, _) = send(&app, Method::GET, "/users", None, Some(token.clone())).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "a read token again");
    let ada = a3_sign_in(&app, "ada", "admin password").await;
    let (_, _, users) = send(&app, Method::GET, "/users", None, Some(ada)).await;
    let vic = users
        .as_array()
        .unwrap()
        .iter()
        .find(|u| u["username"] == "vic")
        .unwrap();
    assert_eq!(vic["role"], "viewer");
    st.events.close();
    std::fs::remove_dir_all(uploads).ok();
    std::fs::remove_dir_all(dir).ok();
}

/// The list filters `spool_visible` and `spool_editable` pick the same
/// spools as `spool_access` does: own spools, spools in locations shared to
/// view or to edit, and not the rest.
#[tokio::test]
async fn the_list_filters_match_spool_access() {
    use rollcall::db::{now, q};
    use rollcall::repo::{spool_access, spool_editable, spool_visible};
    use uuid::Uuid;
    let pool = test_db().await;
    let user = |name: &'static str| {
        let pool = pool.clone();
        async move {
            let id = Uuid::new_v4();
            pool.run(
                q("INSERT INTO users (id, username, password_hash, is_admin, created_at, updated_at) \
                   VALUES ($1, $2, 'x', false, $3, $3)")
                .bind(id)
                .bind(name)
                .bind(now()),
            )
            .await
            .unwrap();
            id
        }
    };
    let (alice, bob, carol) = (user("alice").await, user("bob").await, user("carol").await);
    let brand = Uuid::new_v4();
    pool.run(
        q("INSERT INTO brands (id, name, created_at, updated_at) VALUES ($1, 'Acme', $2, $2)")
            .bind(brand)
            .bind(now()),
    )
    .await
    .unwrap();
    let mut filaments = std::collections::HashMap::new();
    for owner in [alice, bob, carol] {
        let id = Uuid::new_v4();
        pool.run(
            q(
                "INSERT INTO filaments (id, owner_id, brand_id, material_id, color_name) \
               SELECT $1, $2, $3, id, 'Black' FROM materials WHERE code = 'PLA'",
            )
            .bind(id)
            .bind(owner)
            .bind(brand),
        )
        .await
        .unwrap();
        filaments.insert(owner, id);
    }
    let location = |owner: Uuid, name: &'static str| {
        let pool = pool.clone();
        async move {
            let id = Uuid::new_v4();
            pool.run(
                q("INSERT INTO locations (id, owner_id, name) VALUES ($1, $2, $3)")
                    .bind(id)
                    .bind(owner)
                    .bind(name),
            )
            .await
            .unwrap();
            id
        }
    };
    let viewed = location(alice, "Shelf").await;
    let edited = location(alice, "Dry box").await;
    let private = location(alice, "Drawer").await;
    let carols = location(carol, "Carol's shelf").await;
    for (loc, who, access) in [
        (viewed, bob, "view"),
        (edited, bob, "edit"),
        (carols, alice, "view"),
    ] {
        pool.run(
            q("INSERT INTO location_shares (location_id, user_id, access) VALUES ($1, $2, $3)")
                .bind(loc)
                .bind(who)
                .bind(access),
        )
        .await
        .unwrap();
    }
    let mut spools = Vec::new();
    for (owner, loc) in [
        (alice, Some(viewed)),
        (alice, Some(edited)),
        (alice, Some(private)),
        (alice, None),
        (bob, None),
        (carol, Some(carols)),
        (carol, None),
    ] {
        let id = Uuid::new_v4();
        pool.run(
            q("INSERT INTO spools \
               (id, owner_id, filament_id, location_id, status, initial_weight_g, remaining_weight_g) \
               VALUES ($1, $2, $3, $4, 'active', 1000, 1000)")
            .bind(id)
            .bind(owner)
            .bind(filaments[&owner])
            .bind(loc),
        )
        .await
        .unwrap();
        spools.push(id);
    }
    let ids = |filter: String, me: Uuid| {
        let pool = pool.clone();
        async move {
            let mut ids: Vec<Uuid> = pool
                .column(q(format!("SELECT s.id FROM spools s WHERE {filter}")).bind(me))
                .await
                .unwrap();
            ids.sort();
            ids
        }
    };
    let access = spool_access("s.owner_id", "s.location_id", "$1");
    for (me, sees, edits) in [(alice, 5, 4), (bob, 3, 2), (carol, 2, 2)] {
        let visible = ids(spool_visible("s.owner_id", "s.location_id", "$1"), me).await;
        assert_eq!(visible, ids(format!("{access} IS NOT NULL"), me).await);
        assert_eq!(visible.len(), sees);
        let editable = ids(spool_editable("s.owner_id", "s.location_id", "$1"), me).await;
        assert_eq!(
            editable,
            ids(format!("{access} IN ('owner', 'edit')"), me).await
        );
        assert_eq!(editable.len(), edits);
    }
}
