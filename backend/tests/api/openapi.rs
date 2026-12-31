//! The API's description (`/api/openapi.json`) against the API itself.

use super::*;

const METHODS: [&str; 5] = ["get", "put", "post", "delete", "patch"];

/// Every operation the document has: its method, its address without
/// `/api` and with its `{...}` filled in, and what it says about itself.
fn operations() -> Vec<(Method, String, &'static Value)> {
    let paths = rollcall::openapi::document()["paths"]
        .as_object()
        .expect("paths");
    let mut all = Vec::new();
    for (path, item) in paths {
        let filled: Vec<String> = path
            .strip_prefix("/api")
            .expect("under /api")
            .split('/')
            .map(|part| match part {
                // Ids are UUIDs; a slot is a number; the rest is text.
                "{slot}" => "1".to_string(),
                "{name}" | "{code}" | "{token}" | "{user}" => "nothing-by-this-name".to_string(),
                p if p.starts_with('{') => uuid::Uuid::now_v7().to_string(),
                p => p.to_string(),
            })
            .collect();
        for method in METHODS {
            if let Some(op) = item.get(method) {
                let method = Method::from_bytes(method.to_uppercase().as_bytes()).unwrap();
                all.push((method, filled.join("/"), op));
            }
        }
    }
    all
}

/// The status, and the error's message when there is one. The live
/// stream never ends, so a body that isn't JSON isn't read.
async fn answer(app: &Router, method: &Method, uri: &str) -> (StatusCode, String) {
    let req = Request::builder()
        .method(method.clone())
        .uri(uri)
        .header("content-type", "application/json")
        .body(Body::from("{}"))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let json = resp
        .headers()
        .get(header::CONTENT_TYPE)
        .is_some_and(|t| t == "application/json");
    if !json {
        return (status, String::new());
    }
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let body: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    let message = body["error"]["message"].as_str().unwrap_or_default();
    (status, message.to_string())
}

/// Whether the router had a route for the request: an address it doesn't
/// know gets the API's own 404, and a method it doesn't take a 405.
fn routed(status: StatusCode, message: &str) -> bool {
    status != StatusCode::METHOD_NOT_ALLOWED
        && !(status == StatusCode::NOT_FOUND && message == "There is nothing at this address.")
}

#[tokio::test]
async fn the_description_is_served_to_signed_in_accounts() {
    let pool = test_db().await;
    let st = state(pool);
    let nobody = routes::api(st.clone());
    let (status, _, body) = send(&nobody, Method::GET, "/openapi.json", None, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["error"]["code"], "unauthorized");

    let app = signed_in(st).await;
    let (status, headers, body) = send(&app, Method::GET, "/openapi.json", None, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers[header::CONTENT_TYPE], "application/json");
    assert_eq!(headers[header::CACHE_CONTROL], "no-store");
    assert_eq!(&body, rollcall::openapi::document());
    assert_eq!(body["openapi"], "3.1.0");
    assert_eq!(body["info"]["version"], env!("CARGO_PKG_VERSION"));
    // It describes itself, and what `rollcall openapi` prints is the same.
    assert!(body["paths"]["/api/openapi.json"]["get"].is_object());
    let printed: Value = serde_json::from_str(&rollcall::openapi::pretty()).unwrap();
    assert_eq!(printed, body);
}

/// Each operation in the document is a route of the real router, open
/// or behind sign-in as it says; and "admin only", the one thing about who
/// may call that a handler's description says by hand, is what the
/// handlers do: a member is refused by exactly the operations marked so.
#[tokio::test]
async fn every_described_operation_is_routed_and_guarded_as_it_says() {
    let pool = test_db().await;
    let st = state(pool);
    let nobody = routes::api(st.clone());
    let (admin, _) = as_user_in(st.clone(), "alice").await;
    let (member, member_id) = as_user_in(st.clone(), "bob").await;
    let (status, _) = call(
        &admin,
        Method::PUT,
        &format!("/users/{member_id}"),
        Some(json!({ "role": "member" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    // A member is refused the local network until an admin turns it on for
    // everyone (finding printers, for one). That is a setting, not "admin
    // only", so it is on here.
    let (status, _) = call(
        &admin,
        Method::PUT,
        "/admin/settings",
        Some(json!({ "local_network_for_all": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // What isn't routed is told apart from what is.
    let (status, message) = answer(&member, &Method::GET, "/no-such-thing").await;
    assert!(!routed(status, &message), "{status} {message}");
    let (status, message) = answer(&member, &Method::PATCH, "/spools").await;
    assert!(!routed(status, &message), "{status} {message}");

    let operations = operations();
    assert!(operations.len() > 150, "only {}", operations.len());
    let mut admin_only = 0;
    for (method, uri, op) in operations {
        let at = format!("{method} {uri}");
        let (status, message) = answer(&nobody, &method, &uri).await;
        if op["security"] == json!([]) {
            assert_ne!(
                status,
                StatusCode::UNAUTHORIZED,
                "{at} is described as open"
            );
            assert!(routed(status, &message), "{at}: {status} {message}");
            continue;
        }
        assert_eq!(
            status,
            StatusCode::UNAUTHORIZED,
            "{at} is described as needing an account"
        );

        let marked = op["security"] == json!([{ "session": ["admin"] }, { "token": ["admin"] }]);
        admin_only += usize::from(marked);
        let (status, message) = answer(&member, &method, &uri).await;
        assert!(routed(status, &message), "{at}: {status} {message}");
        assert_eq!(
            status == StatusCode::FORBIDDEN,
            marked,
            "{at} answers a member {status}, and its description {} admin only",
            if marked { "says" } else { "doesn't say" }
        );
    }
    assert!(admin_only > 20, "only {admin_only} admin-only operations");
}
