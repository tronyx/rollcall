//! The Spoolman-compatible API at `/spoolman/<token>/api/v1`, which Moonraker
//! and the Snapmaker U1 Extended Firmware call as if Rollcall were Spoolman.

use super::*;
use rollcall::db::q;

/// The API as an account (signed in with an API token) and the Spoolman
/// router, sharing one state.
async fn setup() -> (AppState, Router, Router) {
    let st = state(test_db().await);
    let app = signed_in(st.clone()).await;
    let sm = routes::spoolman(st.clone());
    (st, app, sm)
}

/// A new Spoolman token of the account `app` is signed in as.
async fn token(app: &Router) -> String {
    let (status, t) = call(
        app,
        Method::POST,
        "/account/spoolman-tokens",
        Some(json!({ "name": "Voron" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{t}");
    t["secret"].as_str().unwrap().to_string()
}

/// A request to the Spoolman API with this token, as `path` under `/api/v1`.
async fn sm(
    router: &Router,
    token: &str,
    method: Method,
    path: &str,
    body: Option<Value>,
) -> (StatusCode, HeaderMap, Value) {
    send(
        router,
        method,
        &format!("/{token}/api/v1{path}"),
        body,
        None,
    )
    .await
}

async fn spool(app: &Router, color: &str, weight: f64) -> String {
    let (status, s) = call(
        app,
        Method::POST,
        "/spools",
        Some(new_spool(color, "#ff0000", weight)),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{s}");
    s["id"].as_str().unwrap().to_string()
}

/// The Spoolman id of the Rollcall spool `id`, found by its color in the list.
async fn number_of(router: &Router, token: &str, color: &str) -> i64 {
    let (_, _, list) = sm(
        router,
        token,
        Method::GET,
        "/spool?allow_archived=true",
        None,
    )
    .await;
    list.as_array()
        .unwrap()
        .iter()
        .find(|s| s["filament"]["name"].as_str().unwrap().ends_with(color))
        .unwrap_or_else(|| panic!("no {color} spool in {list}"))["id"]
        .as_i64()
        .unwrap()
}

#[tokio::test]
async fn a_spoolman_token_is_made_listed_and_deleted() {
    let (_, app, smr) = setup().await;
    let (status, t) = call(
        &app,
        Method::POST,
        "/account/spoolman-tokens",
        Some(json!({ "name": "  " })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{t}");
    let (_, made) = call(
        &app,
        Method::POST,
        "/account/spoolman-tokens",
        Some(json!({ "name": "U1" })),
    )
    .await;
    let secret = made["secret"].as_str().unwrap();
    assert!(
        secret.starts_with("rcsm_") && secret.len() == 5 + 64,
        "{secret}"
    );
    let (_, list) = call(&app, Method::GET, "/account/spoolman-tokens", None).await;
    assert_eq!(list.as_array().unwrap().len(), 1);
    assert_eq!(list[0]["name"], "U1");
    assert!(list[0].get("secret").is_none(), "{list}");
    assert!(list[0]["last_used_at"].is_null());

    let (status, _, health) = sm(&smr, secret, Method::GET, "/health", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(health, json!({ "status": "healthy" }));
    let (_, list) = call(&app, Method::GET, "/account/spoolman-tokens", None).await;
    assert!(list[0]["last_used_at"].is_string(), "{list}");

    let id = made["id"].as_str().unwrap();
    let (status, _) = call(
        &app,
        Method::DELETE,
        &format!("/account/spoolman-tokens/{id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _, body) = sm(&smr, secret, Method::GET, "/health", None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
    let (status, _) = call(
        &app,
        Method::DELETE,
        &format!("/account/spoolman-tokens/{id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

/// An address can be made to stop working after a number of days: past its
/// last day it is refused like one that was deleted, and the list says so.
#[tokio::test]
async fn a_spoolman_token_can_expire() {
    let (st, app, smr) = setup().await;
    for days in [0, 3651] {
        let (status, t) = call(
            &app,
            Method::POST,
            "/account/spoolman-tokens",
            Some(json!({ "name": "U1", "expires_in_days": days })),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{days}: {t}");
    }
    let (status, made) = call(
        &app,
        Method::POST,
        "/account/spoolman-tokens",
        Some(json!({ "name": "U1", "expires_in_days": 30 })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{made}");
    assert!(made["expires_at"].is_string(), "{made}");
    assert_eq!(made["expired"], false);
    let secret = made["secret"].as_str().unwrap();
    let (status, _, _) = sm(&smr, secret, Method::GET, "/health", None).await;
    assert_eq!(status, StatusCode::OK);
    // One made without a lifetime never expires.
    let (_, forever) = call(
        &app,
        Method::POST,
        "/account/spoolman-tokens",
        Some(json!({ "name": "Voron" })),
    )
    .await;
    assert!(forever["expires_at"].is_null(), "{forever}");

    // Its last day comes.
    st.pool
        .run(
            q("UPDATE spoolman_tokens SET expires_at = $1 WHERE name = 'U1'")
                .bind(rollcall::db::now() - chrono::Duration::minutes(1)),
        )
        .await
        .unwrap();
    let (status, _, body) = sm(&smr, secret, Method::GET, "/health", None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
    let (_, list) = call(&app, Method::GET, "/account/spoolman-tokens", None).await;
    assert_eq!(
        (&list[0]["name"], &list[0]["expired"], &list[1]["expired"]),
        (&json!("U1"), &json!(true), &json!(false)),
        "{list}"
    );
}

#[tokio::test]
async fn a_wrong_token_says_nothing_about_why() {
    let st = state(test_db().await);
    let hash = rollcall::auth::hash_password("test password")
        .await
        .unwrap();
    let user = rollcall::repo::accounts::create_user(&st.pool, "tester", &hash, false)
        .await
        .unwrap();
    // An API token of the same account isn't a Spoolman token.
    let api_secret = format!("rc_{}", rollcall::auth::new_secret());
    rollcall::repo::accounts::create_token(
        &st.pool,
        user.id,
        "tests",
        &rollcall::auth::hash_secret(&api_secret),
    )
    .await
    .unwrap();
    let app = with_token(st.clone(), &api_secret);
    let smr = routes::spoolman(st.clone());
    let deleted = token(&app).await;
    let (_, list) = call(&app, Method::GET, "/account/spoolman-tokens", None).await;
    let id = list[0]["id"].as_str().unwrap();
    call(
        &app,
        Method::DELETE,
        &format!("/account/spoolman-tokens/{id}"),
        None,
    )
    .await;
    let unknown = format!("rcsm_{}", "0".repeat(64));
    let mut answers = Vec::new();
    for t in [deleted.as_str(), unknown.as_str(), api_secret.as_str(), "x"] {
        let (status, _, body) = sm(&smr, t, Method::GET, "/spool", None).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{t}: {body}");
        answers.push(body);
    }
    assert!(answers.windows(2).all(|w| w[0] == w[1]), "{answers:?}");
    assert!(answers[0]["message"].is_string(), "{}", answers[0]);

    // A Spoolman token works nowhere in Rollcall's own API.
    let good = token(&app).await;
    let (status, _, _) = send(
        &routes::api(st.clone()),
        Method::GET,
        "/spools",
        None,
        Some((header::AUTHORIZATION, format!("Bearer {good}"))),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn wrong_tokens_from_one_address_are_held_back() {
    let (_, app, smr) = setup().await;
    let good = token(&app).await;
    let bad = format!("rcsm_{}", "1".repeat(64));
    for _ in 0..10 {
        let (status, _, _) = sm(&smr, &bad, Method::GET, "/health", None).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }
    let (status, headers, body) = sm(&smr, &bad, Method::GET, "/health", None).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS, "{body}");
    assert!(headers.contains_key(header::RETRY_AFTER));
    assert!(body["message"].is_string(), "{body}");
    // A printer with a deleted token, which Moonraker retries every few
    // seconds, doesn't lock out the printers beside it: a right token from
    // the same address still works, and isn't counted.
    for _ in 0..5 {
        let (status, _, _) = sm(&smr, &good, Method::GET, "/health", None).await;
        assert_eq!(status, StatusCode::OK);
    }
    let (status, _, _) = sm(&smr, &bad, Method::GET, "/health", None).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
}

#[tokio::test]
async fn the_right_token_is_never_counted() {
    let (_, app, smr) = setup().await;
    let good = token(&app).await;
    for _ in 0..30 {
        let (status, _, _) = sm(&smr, &good, Method::GET, "/health", None).await;
        assert_eq!(status, StatusCode::OK);
    }
}

#[tokio::test]
async fn info_fields_and_settings() {
    let (_, app, smr) = setup().await;
    let t = token(&app).await;
    let (status, _, info) = sm(&smr, &t, Method::GET, "/info", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(info["version"], "0.27.1");
    assert_eq!(info["debug_mode"], false);

    let (_, _, f) = sm(&smr, &t, Method::GET, "/field/spool", None).await;
    assert_eq!(f[0]["key"], "card_uids");
    assert_eq!(f[0]["entity_type"], "spool");
    assert_eq!(f[0]["field_type"], "text");
    let (_, _, f) = sm(&smr, &t, Method::GET, "/field/filament", None).await;
    assert_eq!(f[0]["key"], "variant");
    let (_, _, f) = sm(&smr, &t, Method::GET, "/field/vendor", None).await;
    assert_eq!(f, json!([]));
    let (status, _, _) = sm(&smr, &t, Method::GET, "/field/printer", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    // The U1 firmware adds a field it doesn't find; Rollcall has those.
    let body =
        json!({"name": "Card UIDs", "field_type": "text", "order": 1, "default_value": "\"\""});
    let (status, _, f) = sm(
        &smr,
        &t,
        Method::POST,
        "/field/spool/card_uids",
        Some(body.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{f}");
    assert_eq!(f[0]["key"], "card_uids");
    let (status, _, f) = sm(&smr, &t, Method::POST, "/field/spool/nozzle", Some(body)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{f}");
    assert!(f["message"].as_str().unwrap().contains("nozzle"), "{f}");

    let (_, settings) = call(&app, Method::GET, "/settings", None).await;
    let mut settings = settings;
    settings["default_currency"] = json!("EUR");
    let (status, body) = call(&app, Method::PUT, "/settings", Some(settings)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, _, c) = sm(&smr, &t, Method::GET, "/setting/currency", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        c,
        json!({ "value": "\"EUR\"", "is_set": true, "type": "string" })
    );
    let (status, _, c) = sm(&smr, &t, Method::GET, "/setting/locations", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{c}");
    assert!(c["message"].is_string());
    let (status, _, c) = sm(&smr, &t, Method::GET, "/location", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{c}");
}

#[tokio::test]
async fn vendors_and_filaments_come_in_spoolmans_shape() {
    let (_, app, smr) = setup().await;
    let t = token(&app).await;
    let red = spool(&app, "Red", 600.0).await;
    let n = number_of(&smr, &t, "Red").await;
    let (_, _, s) = sm(&smr, &t, Method::GET, &format!("/spool/{n}"), None).await;
    let on_spool = s["filament"].clone();

    let (status, _, list) = sm(&smr, &t, Method::GET, "/filament", None).await;
    assert_eq!(status, StatusCode::OK, "{list}");
    let list = list.as_array().unwrap();
    assert_eq!(list.len(), 1, "{list:?}");
    let f = &list[0];
    // The same filament, with the same number, as on the spool.
    for key in [
        "id",
        "name",
        "material",
        "color_hex",
        "diameter",
        "density",
        "settings_extruder_temp",
        "registered",
        "vendor",
        "extra",
    ] {
        assert_eq!(f[key], on_spool[key], "{key}: {f} and {on_spool}");
    }
    let fid = f["id"].as_i64().unwrap();
    let (status, _, one) = sm(&smr, &t, Method::GET, &format!("/filament/{fid}"), None).await;
    assert_eq!(status, StatusCode::OK, "{one}");
    assert_eq!(&one, f);

    let (status, _, vendors) = sm(&smr, &t, Method::GET, "/vendor", None).await;
    assert_eq!(status, StatusCode::OK, "{vendors}");
    assert_eq!(vendors, json!([on_spool["vendor"]]));
    let vid = on_spool["vendor"]["id"].as_i64().unwrap();
    let (status, _, v) = sm(&smr, &t, Method::GET, &format!("/vendor/{vid}"), None).await;
    assert_eq!(status, StatusCode::OK, "{v}");
    assert_eq!(v["name"], "Bambu Lab");

    for path in [
        "/filament/999999",
        "/filament/abc",
        "/vendor/999999",
        "/vendor/abc",
    ] {
        let (status, _, e) = sm(&smr, &t, Method::GET, path, None).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{path}: {e}");
        assert!(e["message"].is_string(), "{e}");
    }

    // A filament stays listed, as in Spoolman, after its last spool goes.
    let (status, _) = call(&app, Method::DELETE, &format!("/spools/{red}"), None).await;
    assert!(status.is_success(), "{status}");
    let (_, _, list) = sm(&smr, &t, Method::GET, "/filament", None).await;
    assert_eq!(list[0]["id"], fid, "{list}");

    // Adding or changing them is done in Rollcall, and says so.
    for (method, path) in [
        (Method::POST, "/vendor"),
        (Method::POST, "/filament"),
        (Method::POST, "/spool"),
        (Method::PATCH, &*format!("/filament/{fid}")),
        (Method::DELETE, &*format!("/filament/{fid}")),
        (Method::DELETE, &*format!("/vendor/{vid}")),
        (Method::DELETE, &*format!("/spool/{n}")),
    ] {
        let (status, _, e) = sm(&smr, &t, method.clone(), path, Some(json!({ "name": "X" }))).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{method} {path}: {e}");
        assert!(
            e["message"].as_str().unwrap().contains("in Rollcall"),
            "{e}"
        );
    }
}

#[tokio::test]
async fn shared_filaments_and_vendors_are_listed_and_private_ones_arent() {
    let st = state(test_db().await);
    let (alice, _) = as_user_in(st.clone(), "alice").await;
    let (bob, _) = as_user_in(st.clone(), "bob").await;
    let smr = routes::spoolman(st.clone());
    let (_, shared) = call(
        &alice,
        Method::POST,
        "/locations",
        Some(json!({ "name": "Shared", "kind": "shelf" })),
    )
    .await;
    let shared = shared["id"].as_str().unwrap().to_string();
    let mut red = new_spool("Red", "#ff0000", 500.0);
    red["location_id"] = json!(shared);
    call(&alice, Method::POST, "/spools", Some(red)).await;
    let mut green = new_spool("Green", "#00ff00", 500.0);
    green["filament"]["brand_name"] = json!("Elegoo");
    call(&alice, Method::POST, "/spools", Some(green)).await;
    let (status, _) = call(
        &alice,
        Method::PUT,
        &format!("/locations/{shared}/shares"),
        Some(json!({ "username": "bob", "access": "view" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let t = token(&bob).await;
    let (_, _, list) = sm(&smr, &t, Method::GET, "/filament", None).await;
    let names: Vec<&str> = list
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["PETG HF Red"], "{list}");
    let (_, _, vendors) = sm(&smr, &t, Method::GET, "/vendor", None).await;
    assert_eq!(vendors.as_array().unwrap().len(), 1, "{vendors}");
    assert_eq!(vendors[0]["name"], "Bambu Lab");
    // Alice's green filament has a number, but Bob can't read it by it.
    let ta = token(&alice).await;
    let (_, _, hers) = sm(&smr, &ta, Method::GET, "/filament", None).await;
    let green_id = hers
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["name"] == "PETG HF Green")
        .unwrap()["id"]
        .as_i64()
        .unwrap();
    let (status, _, _) = sm(
        &smr,
        &t,
        Method::GET,
        &format!("/filament/{green_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let elegoo = hers
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["name"] == "PETG HF Green")
        .unwrap()["vendor"]["id"]
        .as_i64()
        .unwrap();
    let (status, _, _) = sm(&smr, &t, Method::GET, &format!("/vendor/{elegoo}"), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn spoolpainter_syncs_as_it_calls() {
    let (_, app, smr) = setup().await;
    let t = token(&app).await;
    spool(&app, "Red", 800.0).await;
    // SpoolPainter's connection test and sync, in its order.
    for path in [
        "/info",
        "/field/spool",
        "/field/filament",
        "/vendor",
        "/filament",
        "/spool?limit=1000&offset=0&allow_archived=true",
    ] {
        let (status, _, body) = sm(&smr, &t, Method::GET, path, None).await;
        assert_eq!(status, StatusCode::OK, "{path}: {body}");
    }
    // It links a tag it wrote to the spool picked in it.
    let n = number_of(&smr, &t, "Red").await;
    let (status, _, s) = sm(
        &smr,
        &t,
        Method::PATCH,
        &format!("/spool/{n}"),
        Some(json!({ "extra": { "card_uids": "\"04A1B2C3\"" } })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{s}");
    assert_eq!(s["extra"]["card_uids"], "\"04A1B2C3\"");
}

#[tokio::test]
async fn a_spool_comes_in_spoolmans_shape() {
    let (_, app, smr) = setup().await;
    let t = token(&app).await;
    let id = spool(&app, "Red", 600.0).await;
    let (status, _) = call(
        &app,
        Method::POST,
        &format!("/spools/{id}/tags"),
        Some(json!({ "uid": "04:a1:b2:c3" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    call(
        &app,
        Method::POST,
        &format!("/spools/{id}/tags"),
        Some(json!({ "uid": "AABBCCDD" })),
    )
    .await;
    let n = number_of(&smr, &t, "Red").await;
    let (status, _, s) = sm(&smr, &t, Method::GET, &format!("/spool/{n}"), None).await;
    assert_eq!(status, StatusCode::OK, "{s}");
    assert_eq!(s["id"], n);
    assert_eq!(s["remaining_weight"], 600.0);
    assert_eq!(s["initial_weight"], 1000.0);
    assert_eq!(s["used_weight"], 400.0);
    assert_eq!(s["spool_weight"], 250.0);
    assert_eq!(s["price"], 19.99);
    assert_eq!(s["archived"], false);
    assert!(s["registered"].as_str().unwrap().ends_with('Z'), "{s}");
    assert!(s["remaining_length"].as_f64().unwrap() > 0.0, "{s}");
    assert!(s["used_length"].as_f64().unwrap() > 0.0, "{s}");
    // Each extra value is JSON in a string, as Spoolman keeps it.
    assert_eq!(s["extra"]["card_uids"], "\"04A1B2C3,AABBCCDD\"");
    let f = &s["filament"];
    assert_eq!(f["name"], "PETG HF Red");
    assert_eq!(f["material"], "PETG");
    assert_eq!(f["color_hex"], "FF0000");
    assert_eq!(f["diameter"], 1.75);
    assert!(f["density"].as_f64().unwrap() > 1.0, "{f}");
    assert_eq!(f["settings_extruder_temp"], 245);
    assert!(f["id"].is_i64(), "{f}");
    assert!(f["vendor"]["id"].is_i64(), "{f}");
    assert_eq!(f["vendor"]["name"], "Bambu Lab");
    assert!(f["extra"].is_object());
    // Missing values are left out, as Spoolman leaves them.
    assert!(
        s.get("location").is_none() && s.get("lot_nr").is_none(),
        "{s}"
    );
    let (status, _, e) = sm(&smr, &t, Method::GET, "/spool/999999", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(e["message"].is_string(), "{e}");
    let (status, _, _) = sm(&smr, &t, Method::GET, "/spool/abc", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn ids_stay_the_same_and_are_never_given_again() {
    let (_, app, smr) = setup().await;
    let t = token(&app).await;
    let red = spool(&app, "Red", 500.0).await;
    spool(&app, "Blue", 500.0).await;
    let r1 = number_of(&smr, &t, "Red").await;
    let b1 = number_of(&smr, &t, "Blue").await;
    assert_ne!(r1, b1);
    spool(&app, "Green", 500.0).await;
    assert_eq!(number_of(&smr, &t, "Red").await, r1);
    assert_eq!(number_of(&smr, &t, "Blue").await, b1);
    let g1 = number_of(&smr, &t, "Green").await;
    assert!(g1 > r1.max(b1));

    // A deleted spool's number is gone for good: the next spool gets a new one.
    call(&app, Method::DELETE, &format!("/spools/{red}"), None).await;
    let (status, _, _) = sm(&smr, &t, Method::GET, &format!("/spool/{r1}"), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    spool(&app, "Black", 500.0).await;
    assert!(number_of(&smr, &t, "Black").await > g1);
    let (status, _, _) = sm(&smr, &t, Method::GET, &format!("/spool/{r1}"), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn the_list_pages_sorts_and_hides_used_up_spools() {
    let (_, app, smr) = setup().await;
    let t = token(&app).await;
    for (color, w) in [("Red", 300.0), ("Blue", 900.0), ("Green", 600.0)] {
        spool(&app, color, w).await;
    }
    let empty = spool(&app, "Black", 10.0).await;
    let (status, _) = call(
        &app,
        Method::POST,
        &format!("/spools/{empty}/weight"),
        Some(json!({ "kind": "correction", "delta_g": -10 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, h, all) = sm(&smr, &t, Method::GET, "/spool", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(h["x-total-count"], "3");
    assert_eq!(all.as_array().unwrap().len(), 3);
    let (_, h, all) = sm(&smr, &t, Method::GET, "/spool?allow_archived=true", None).await;
    assert_eq!(h["x-total-count"], "4");
    assert!(
        all.as_array()
            .unwrap()
            .iter()
            .any(|s| s["archived"] == true)
    );

    let (_, h, page) = sm(
        &smr,
        &t,
        Method::GET,
        "/spool?sort=remaining_weight:desc&limit=2",
        None,
    )
    .await;
    assert_eq!(h["x-total-count"], "3");
    let weights: Vec<f64> = page
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["remaining_weight"].as_f64().unwrap())
        .collect();
    assert_eq!(weights, [900.0, 600.0]);
    let (_, _, page) = sm(
        &smr,
        &t,
        Method::GET,
        "/spool?sort=remaining_weight:desc&limit=2&offset=2",
        None,
    )
    .await;
    assert_eq!(page[0]["remaining_weight"], 300.0);
    assert_eq!(page.as_array().unwrap().len(), 1);

    // By number, either way, a page at a time: the same spools as the
    // whole list in that order.
    let ids = |list: &Value| -> Vec<i64> {
        list.as_array()
            .unwrap()
            .iter()
            .map(|s| s["id"].as_i64().unwrap())
            .collect()
    };
    let (_, _, every) = sm(&smr, &t, Method::GET, "/spool?allow_archived=true", None).await;
    let every = ids(&every);
    assert!(every.is_sorted(), "{every:?}");
    for (sort, order) in [
        ("", every.clone()),
        ("sort=id:desc&", {
            let mut d = every.clone();
            d.reverse();
            d
        }),
    ] {
        let (_, h, first) = sm(
            &smr,
            &t,
            Method::GET,
            &format!("/spool?{sort}allow_archived=true&limit=3"),
            None,
        )
        .await;
        assert_eq!(h["x-total-count"], "4");
        let (_, _, rest) = sm(
            &smr,
            &t,
            Method::GET,
            &format!("/spool?{sort}allow_archived=true&limit=3&offset=3"),
            None,
        )
        .await;
        assert_eq!([ids(&first), ids(&rest)].concat(), order, "{sort}");
    }

    let (status, _, e) = sm(&smr, &t, Method::GET, "/spool?location=Shelf", None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(e["message"].as_str().unwrap().contains("location"), "{e}");
}

#[tokio::test]
async fn card_uids_round_trip_in_spoolmans_double_encoding() {
    let (_, app, smr) = setup().await;
    let t = token(&app).await;
    let red = spool(&app, "Red", 500.0).await;
    let blue = spool(&app, "Blue", 500.0).await;
    let r = number_of(&smr, &t, "Red").await;
    let b = number_of(&smr, &t, "Blue").await;

    // As the U1 firmware writes it: json.dumps(",".join(uids)).
    let (status, _, s) = sm(
        &smr,
        &t,
        Method::PATCH,
        &format!("/spool/{r}"),
        Some(json!({ "extra": { "card_uids": "\"04A1B2C3D4E5F6,aabbccdd\"" } })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{s}");
    assert_eq!(s["extra"]["card_uids"], "\"04A1B2C3D4E5F6,AABBCCDD\"");
    let (_, rs) = call(&app, Method::GET, &format!("/spools/{red}"), None).await;
    assert_eq!(rs["tag_uids"], json!(["04A1B2C3D4E5F6", "AABBCCDD"]));

    // Found by either, with the native filter as well.
    let (_, h, found) = sm(&smr, &t, Method::GET, "/spool?tag=aa:bb:cc:dd", None).await;
    assert_eq!(h["x-total-count"], "1");
    assert_eq!(found[0]["id"], r);

    // Linking a card to another spool moves it there.
    let (status, _, s) = sm(
        &smr,
        &t,
        Method::PATCH,
        &format!("/spool/{b}"),
        Some(json!({ "extra": { "card_uids": "\"AABBCCDD\"" } })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{s}");
    let (_, rs) = call(&app, Method::GET, &format!("/spools/{red}"), None).await;
    assert_eq!(rs["tag_uids"], json!(["04A1B2C3D4E5F6"]));
    let (_, bs) = call(&app, Method::GET, &format!("/spools/{blue}"), None).await;
    assert_eq!(bs["tag_uids"], json!(["AABBCCDD"]));

    // The plain form is taken too; an empty list takes them all off.
    let (status, _, s) = sm(
        &smr,
        &t,
        Method::PATCH,
        &format!("/spool/{b}"),
        Some(json!({ "extra": { "card_uids": "AABBCCDD,0102" } })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{s}");
    assert_eq!(s["extra"]["card_uids"], "\"AABBCCDD,0102\"");
    let (_, _, s) = sm(
        &smr,
        &t,
        Method::PATCH,
        &format!("/spool/{b}"),
        Some(json!({ "extra": { "card_uids": "\"\"" } })),
    )
    .await;
    assert!(s["extra"].get("card_uids").is_none(), "{s}");

    for bad in [
        json!({ "extra": { "card_uids": "\"zz\"" } }),
        json!({ "extra": { "card_uids": "\"AA\"", "variant": "\"x\"" } }),
        json!({ "location": "Shelf" }),
        json!({ "remaining_weight": 10 }),
    ] {
        let (status, _, e) = sm(
            &smr,
            &t,
            Method::PATCH,
            &format!("/spool/{b}"),
            Some(bad.clone()),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}: {e}");
        assert!(e["message"].is_string());
    }
    let (_, bs) = call(&app, Method::GET, &format!("/spools/{blue}"), None).await;
    assert_eq!(bs["tag_uids"], json!([]));
}

#[tokio::test]
async fn each_spool_has_its_nfc_id_and_native_tags() {
    let (_, app, smr) = setup().await;
    let t = token(&app).await;
    let red = spool(&app, "Red", 500.0).await;
    spool(&app, "Blue", 500.0).await;
    // Linked in the order opposite to their sorting, at distinct times.
    for uid in ["AABBCCDD", "04A1B2C3"] {
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        let (status, body) = call(
            &app,
            Method::POST,
            &format!("/spools/{red}/tags"),
            Some(json!({ "uid": uid })),
        )
        .await;
        assert!(status.is_success(), "{body}");
    }
    let r = number_of(&smr, &t, "Red").await;
    let b = number_of(&smr, &t, "Blue").await;
    let (_, _, s) = sm(&smr, &t, Method::GET, &format!("/spool/{r}"), None).await;
    // SpoolSense's nfc_id holds one tag, as JSON in a string: the newest.
    assert_eq!(s["extra"]["nfc_id"], "\"04A1B2C3\"", "{s}");
    // A spool with a tag counts as linked by its owner for the scanner.
    assert_eq!(s["extra"]["nfc_link"], "\"user\"", "{s}");
    // Native tags, oldest first.
    let tags = s["tags"].as_array().unwrap();
    assert_eq!(tags.len(), 2, "{s}");
    assert_eq!(tags[0]["uid"], "AABBCCDD");
    assert_eq!(tags[1]["uid"], "04A1B2C3");
    assert!(tags[0]["added"].as_str().unwrap().ends_with('Z'), "{s}");
    assert!(tags[0].get("format").is_none(), "{s}");
    let (_, _, s) = sm(&smr, &t, Method::GET, &format!("/spool/{b}"), None).await;
    assert_eq!(s["tags"], json!([]), "{s}");
    assert!(s["extra"].get("nfc_id").is_none(), "{s}");
    assert!(s["extra"].get("nfc_link").is_none(), "{s}");
    assert_eq!(s["filament"]["tags"], json!([]), "{s}");
    let (_, _, f) = sm(&smr, &t, Method::GET, "/filament", None).await;
    assert_eq!(f[0]["tags"], json!([]), "{f}");
}

#[tokio::test]
async fn spoolsense_links_tags_through_nfc_id() {
    let (_, app, smr) = setup().await;
    let t = token(&app).await;
    let red = spool(&app, "Red", 500.0).await;
    let blue = spool(&app, "Blue", 500.0).await;
    let r = number_of(&smr, &t, "Red").await;
    let b = number_of(&smr, &t, "Blue").await;

    // Its fields are there, so its setup finds what it needs.
    let (_, _, f) = sm(&smr, &t, Method::GET, "/field/spool", None).await;
    let keys: Vec<&str> = f
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x["key"].as_str().unwrap())
        .collect();
    let scanner = ["nfc_id", "tag_format", "active_toolhead", "nfc_link"];
    for key in scanner {
        assert!(keys.contains(&key), "{key}: {f}");
    }
    for key in scanner {
        let (status, _, f) = sm(
            &smr,
            &t,
            Method::POST,
            &format!("/field/spool/{key}"),
            Some(json!({"name": key, "field_type": "text"})),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{f}");
    }

    // As SpoolSense writes it: json.dumps of the UID, with its format.
    let (status, _, s) = sm(
        &smr,
        &t,
        Method::PATCH,
        &format!("/spool/{r}"),
        Some(json!({ "extra": { "nfc_id": "\"04:a2:b3:c4\"", "tag_format": "\"NTAG\"" } })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{s}");
    assert_eq!(s["extra"]["nfc_id"], "\"04A2B3C4\"");
    let (_, rs) = call(&app, Method::GET, &format!("/spools/{red}"), None).await;
    assert_eq!(rs["tag_uids"], json!(["04A2B3C4"]));

    // On another of your spools, it moves.
    let (status, _, s) = sm(
        &smr,
        &t,
        Method::PATCH,
        &format!("/spool/{b}"),
        Some(json!({ "extra": { "nfc_id": "\"04A2B3C4\"" } })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{s}");
    let (_, rs) = call(&app, Method::GET, &format!("/spools/{red}"), None).await;
    assert_eq!(rs["tag_uids"], json!([]));

    // card_uids is the whole list and comes first; then nfc_id is added.
    let (status, _, s) = sm(
        &smr,
        &t,
        Method::PATCH,
        &format!("/spool/{b}"),
        Some(json!({ "extra": { "card_uids": "\"FF01\"", "nfc_id": "\"0A0B\"" } })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{s}");
    let (_, bs) = call(&app, Method::GET, &format!("/spools/{blue}"), None).await;
    assert_eq!(bs["tag_uids"], json!(["FF01", "0A0B"]));
    // nfc_id shows the one just linked, so the scanner finds the spool by it.
    assert_eq!(s["extra"]["nfc_id"], "\"0A0B\"", "{s}");
    // Linking a tag the spool already has makes it the one nfc_id shows.
    let (status, _, s) = sm(
        &smr,
        &t,
        Method::PATCH,
        &format!("/spool/{b}"),
        Some(json!({ "extra": { "nfc_id": "\"FF01\"" } })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{s}");
    assert_eq!(s["extra"]["nfc_id"], "\"FF01\"", "{s}");

    // null, or no nfc_id, changes nothing.
    for extra in [
        json!({ "nfc_id": null }),
        json!({ "tag_format": "\"NTAG\"" }),
    ] {
        let (status, _, s) = sm(
            &smr,
            &t,
            Method::PATCH,
            &format!("/spool/{b}"),
            Some(json!({ "extra": extra })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{s}");
        assert_eq!(s["tags"].as_array().unwrap().len(), 2, "{s}");
    }

    // Empty takes off the tag nfc_id showed, the newest.
    let (status, _, s) = sm(
        &smr,
        &t,
        Method::PATCH,
        &format!("/spool/{b}"),
        Some(json!({ "extra": { "nfc_id": "\"\"" } })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{s}");
    assert_eq!(s["extra"]["nfc_id"], "\"0A0B\"", "{s}");
    // Not JSON text, it's refused rather than read as empty.
    for bad in ["", "\"0A,0B\"", "\"zz\""] {
        let (status, _, e) = sm(
            &smr,
            &t,
            Method::PATCH,
            &format!("/spool/{b}"),
            Some(json!({ "extra": { "nfc_id": bad } })),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}: {e}");
    }
    let (_, bs) = call(&app, Method::GET, &format!("/spools/{blue}"), None).await;
    assert_eq!(bs["tag_uids"], json!(["0A0B"]));
}

/// The SpoolSense scanner's own requests (its firmware's SpoolmanManager):
/// it lists unarchived spools, then links a tag by reading the spool and
/// sending all its extras back with nfc_id and nfc_link, and clears one by
/// sending them back with both empty.
#[tokio::test]
async fn the_spoolsense_scanner_links_and_clears_a_tag() {
    let (_, app, smr) = setup().await;
    let t = token(&app).await;
    let red = spool(&app, "Red", 500.0).await;
    let r = number_of(&smr, &t, "Red").await;
    call(
        &app,
        Method::POST,
        &format!("/spools/{red}/tags"),
        Some(json!({ "uid": "FFEE" })),
    )
    .await;
    let (status, _, list) = sm(&smr, &t, Method::GET, "/spool?archived=false", None).await;
    assert_eq!(status, StatusCode::OK, "{list}");
    assert_eq!(list.as_array().unwrap().len(), 1, "{list}");

    let (_, _, s) = sm(&smr, &t, Method::GET, &format!("/spool/{r}"), None).await;
    let mut extra = s["extra"].clone();
    extra["nfc_id"] = json!("\"04a1b2c3d4e5f6\"");
    extra["nfc_link"] = json!("\"user\"");
    extra["active_toolhead"] = json!("\"\"");
    let (status, _, s) = sm(
        &smr,
        &t,
        Method::PATCH,
        &format!("/spool/{r}"),
        Some(json!({ "extra": extra })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{s}");
    assert_eq!(s["extra"]["nfc_id"], "\"04A1B2C3D4E5F6\"", "{s}");
    assert_eq!(s["extra"]["nfc_link"], "\"user\"", "{s}");
    let (_, rs) = call(&app, Method::GET, &format!("/spools/{red}"), None).await;
    assert_eq!(rs["tag_uids"], json!(["FFEE", "04A1B2C3D4E5F6"]));
    // It finds the spool by that nfc_id when it scans the tag.
    let (_, _, list) = sm(&smr, &t, Method::GET, "/spool?archived=false", None).await;
    assert_eq!(list[0]["extra"]["nfc_id"], "\"04A1B2C3D4E5F6\"", "{list}");

    let mut extra = s["extra"].clone();
    extra["nfc_id"] = json!("\"\"");
    extra["nfc_link"] = json!("\"\"");
    let (status, _, s) = sm(
        &smr,
        &t,
        Method::PATCH,
        &format!("/spool/{r}"),
        Some(json!({ "extra": extra })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{s}");
    let (_, rs) = call(&app, Method::GET, &format!("/spools/{red}"), None).await;
    assert_eq!(rs["tag_uids"], json!(["FFEE"]));

    // archived= takes true or false, as allow_archived does.
    let (status, _, e) = sm(&smr, &t, Method::GET, "/spool?archived=maybe", None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{e}");
    let (status, _, _) = sm(&smr, &t, Method::GET, "/spool?archived=true", None).await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn a_spool_takes_at_most_twenty_tags_every_way() {
    let (_, app, smr) = setup().await;
    let t = token(&app).await;
    let red = spool(&app, "Red", 500.0).await;
    let r = number_of(&smr, &t, "Red").await;
    let twenty: Vec<String> = (1..=20).map(|i| format!("{i:04X}")).collect();
    let (status, _, s) = sm(
        &smr,
        &t,
        Method::PATCH,
        &format!("/spool/{r}"),
        Some(json!({ "extra": { "card_uids": json!(twenty.join(",")).to_string() } })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{s}");
    let (status, _, e) = sm(
        &smr,
        &t,
        Method::POST,
        &format!("/spool/{r}/tag"),
        Some(json!({ "uid": "BEEF" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{e}");
    let (status, _, e) = sm(
        &smr,
        &t,
        Method::PATCH,
        &format!("/spool/{r}"),
        Some(json!({ "extra": { "nfc_id": "\"BEEF\"" } })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{e}");
    // One it already has is fine.
    let (status, _, e) = sm(
        &smr,
        &t,
        Method::POST,
        &format!("/spool/{r}/tag"),
        Some(json!({ "uid": "0001" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{e}");
    let (_, rs) = call(&app, Method::GET, &format!("/spools/{red}"), None).await;
    assert_eq!(rs["tag_uids"].as_array().unwrap().len(), 20);
    assert!(!rs["tag_uids"].to_string().contains("BEEF"));
}

#[tokio::test]
async fn native_tags_link_and_unlink_as_in_spoolman() {
    let (_, app, smr) = setup().await;
    let t = token(&app).await;
    let red = spool(&app, "Red", 500.0).await;
    spool(&app, "Blue", 500.0).await;
    let r = number_of(&smr, &t, "Red").await;
    let b = number_of(&smr, &t, "Blue").await;
    let (_, _, info) = sm(&smr, &t, Method::GET, "/info", None).await;
    assert_eq!(info["version"], "0.27.1");

    let link = json!({ "uid": "04:a2:b3:c4", "format": "ntag" });
    let (status, _, tag) = sm(
        &smr,
        &t,
        Method::POST,
        &format!("/spool/{r}/tag"),
        Some(link.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{tag}");
    assert_eq!(tag["uid"], "04A2B3C4");
    assert!(tag["added"].is_string(), "{tag}");
    // Again, on the same spool: nothing changes.
    let (status, _, again) = sm(
        &smr,
        &t,
        Method::POST,
        &format!("/spool/{r}/tag"),
        Some(link.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{again}");
    assert_eq!(again["added"], tag["added"]);
    let (_, rs) = call(&app, Method::GET, &format!("/spools/{red}"), None).await;
    assert_eq!(rs["tag_uids"], json!(["04A2B3C4"]));
    // On another spool: 409, naming the one that has it, as Spoolman does.
    let (status, _, e) = sm(
        &smr,
        &t,
        Method::POST,
        &format!("/spool/{b}/tag"),
        Some(link.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{e}");
    assert_eq!(e["spool_id"], r, "{e}");
    assert!(e["message"].is_string(), "{e}");
    let (_, _, found) = sm(&smr, &t, Method::GET, "/spool?tag=04a2b3c4", None).await;
    assert_eq!(found[0]["id"], r);

    for bad in [json!({ "uid": "zz" }), json!({ "uid": "" }), json!({})] {
        let (status, _, e) = sm(
            &smr,
            &t,
            Method::POST,
            &format!("/spool/{r}/tag"),
            Some(bad.clone()),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}: {e}");
        assert!(e["message"].is_string(), "{e}");
    }
    let (status, _, _) = sm(&smr, &t, Method::POST, "/spool/999/tag", Some(link)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let (status, _, _) = sm(
        &smr,
        &t,
        Method::DELETE,
        &format!("/spool/{r}/tag/04-a2-b3-c4"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _, e) = sm(
        &smr,
        &t,
        Method::DELETE,
        &format!("/spool/{r}/tag/04A2B3C4"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{e}");
    // Not a UID at all: 400, as Spoolman answers.
    let (status, _, e) = sm(
        &smr,
        &t,
        Method::DELETE,
        &format!("/spool/{r}/tag/zz"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{e}");
    let (_, rs) = call(&app, Method::GET, &format!("/spools/{red}"), None).await;
    assert_eq!(rs["tag_uids"], json!([]));
}

#[tokio::test]
async fn a_spoolman_token_says_which_client_it_is_for() {
    let (_, app, _) = setup().await;
    let (status, made) = call(
        &app,
        Method::POST,
        "/account/spoolman-tokens",
        Some(json!({ "name": "iPhone", "client": "spoolsense" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{made}");
    assert_eq!(made["client"], "spoolsense");
    let (status, _) = call(
        &app,
        Method::POST,
        "/account/spoolman-tokens",
        Some(json!({ "name": "Old" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let (status, _) = call(
        &app,
        Method::POST,
        "/account/spoolman-tokens",
        Some(json!({ "name": "Bad", "client": "octoprint" })),
    )
    .await;
    assert!(status.is_client_error(), "{status}");
    let (_, list) = call(&app, Method::GET, "/account/spoolman-tokens", None).await;
    assert_eq!(list[0]["client"], "spoolsense", "{list}");
    assert!(list[1]["client"].is_null(), "{list}");
    for client in ["klipper", "snapmaker_u1", "spoolpainter", "other"] {
        let (status, t) = call(
            &app,
            Method::POST,
            "/account/spoolman-tokens",
            Some(json!({ "name": client, "client": client })),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{t}");
        assert_eq!(t["client"], client);
    }
}

#[tokio::test]
async fn a_card_on_a_spool_you_cant_change_stays_there() {
    let st = state(test_db().await);
    let (alice, _) = as_user_in(st.clone(), "alice").await;
    let (bob, _) = as_user_in(st.clone(), "bob").await;
    let smr = routes::spoolman(st.clone());
    let mut locs = Vec::new();
    for name in ["Edit", "View", "Private"] {
        let (_, l) = call(
            &alice,
            Method::POST,
            "/locations",
            Some(json!({ "name": name, "kind": "shelf" })),
        )
        .await;
        locs.push(l["id"].as_str().unwrap().to_string());
    }
    let mut ids = Vec::new();
    for (color, loc) in [("Red", &locs[0]), ("Blue", &locs[1]), ("Green", &locs[2])] {
        let mut body = new_spool(color, "#123456", 500.0);
        body["location_id"] = json!(loc);
        let (_, s) = call(&alice, Method::POST, "/spools", Some(body)).await;
        ids.push(s["id"].as_str().unwrap().to_string());
    }
    for (loc, access) in [(&locs[0], "edit"), (&locs[1], "view")] {
        let (status, _) = call(
            &alice,
            Method::PUT,
            &format!("/locations/{loc}/shares"),
            Some(json!({ "username": "bob", "access": access })),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
    }
    call(
        &alice,
        Method::POST,
        &format!("/spools/{}/tags", ids[2]),
        Some(json!({ "uid": "BEEF" })),
    )
    .await;
    let t = token(&bob).await;
    // Bob sees the shared spools, not the private one.
    let (_, h, _) = sm(&smr, &t, Method::GET, "/spool", None).await;
    assert_eq!(h["x-total-count"], "2");
    let red = number_of(&smr, &t, "Red").await;
    let blue = number_of(&smr, &t, "Blue").await;
    // The card is on a spool Bob can't change: it stays, and he isn't told which.
    let (status, _, e) = sm(
        &smr,
        &t,
        Method::PATCH,
        &format!("/spool/{red}"),
        Some(json!({ "extra": { "card_uids": "\"BEEF\"" } })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{e}");
    assert!(!e.to_string().contains("Green"), "{e}");
    let (status, _, e) = sm(
        &smr,
        &t,
        Method::POST,
        &format!("/spool/{red}/tag"),
        Some(json!({ "uid": "BEEF" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{e}");
    assert!(e.get("spool_id").is_none(), "{e}");
    // With card_uids beside it, nothing is saved: neither goes through.
    let (status, _, e) = sm(
        &smr,
        &t,
        Method::PATCH,
        &format!("/spool/{red}"),
        Some(json!({ "extra": { "card_uids": "\"C0DE\"", "nfc_id": "\"BEEF\"" } })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{e}");
    let (_, rs) = call(&bob, Method::GET, &format!("/spools/{}", ids[0]), None).await;
    assert_eq!(rs["tag_uids"], json!([]), "{rs}");
    // A spool shared to view takes no card and no filament.
    let (status, _, _) = sm(
        &smr,
        &t,
        Method::PATCH,
        &format!("/spool/{blue}"),
        Some(json!({ "extra": { "card_uids": "\"CAFE\"" } })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _, _) = sm(
        &smr,
        &t,
        Method::PUT,
        &format!("/spool/{blue}/use"),
        Some(json!({ "use_weight": 5 })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    // The shared-to-edit spool takes both.
    let (status, _, s) = sm(
        &smr,
        &t,
        Method::PUT,
        &format!("/spool/{red}/use"),
        Some(json!({ "use_weight": 5 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{s}");
    assert_eq!(s["remaining_weight"], 495.0);
    let (_, g) = call(&alice, Method::GET, &format!("/spools/{}", ids[2]), None).await;
    assert_eq!(g["tag_uids"], json!(["BEEF"]));
}

/// The weight log of a spool, newest first.
async fn history(app: &Router, id: &str) -> Vec<Value> {
    let (_, h) = call(
        app,
        Method::GET,
        &format!("/spools/{id}/weight-events"),
        None,
    )
    .await;
    h.as_array().unwrap().clone()
}

#[tokio::test]
async fn use_by_weight_and_by_length() {
    let (_, app, smr) = setup().await;
    let t = token(&app).await;
    let id = spool(&app, "Red", 500.0).await;
    let n = number_of(&smr, &t, "Red").await;
    let (status, _, s) = sm(
        &smr,
        &t,
        Method::PUT,
        &format!("/spool/{n}/use"),
        Some(json!({ "use_weight": 12.5 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{s}");
    assert_eq!(s["remaining_weight"], 487.5);
    assert_eq!(s["used_weight"], 512.5);

    // A metre of 1.75 mm filament, by the filament's density, as Spoolman
    // works it out: density × length × π × r².
    let density = s["filament"]["density"].as_f64().unwrap();
    let grams = density * 1000.0 * std::f64::consts::PI * 0.875 * 0.875 / 1000.0;
    let (status, _, s) = sm(
        &smr,
        &t,
        Method::PUT,
        &format!("/spool/{n}/use"),
        Some(json!({ "use_length": 1000.0 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{s}");
    let left = s["remaining_weight"].as_f64().unwrap();
    assert!((487.5 - grams - left).abs() < 0.011, "{left} vs {grams}");

    // Reports of one print make one line in the spool's history.
    let h = history(&app, &id).await;
    let used: Vec<&Value> = h.iter().filter(|e| e["kind"] == "quick_adjust").collect();
    assert_eq!(used.len(), 1, "{h:?}");
    assert!(used[0]["note"].as_str().unwrap().contains("Spoolman"));
    let delta = used[0]["delta_g"].as_f64().unwrap();
    assert!((delta + 500.0 - left).abs() < 0.001, "{delta}");

    // Never below 0: the rest is taken and the spool is used up.
    let (_, _, s) = sm(
        &smr,
        &t,
        Method::PUT,
        &format!("/spool/{n}/use"),
        Some(json!({ "use_weight": 10000 })),
    )
    .await;
    assert_eq!(s["remaining_weight"], 0.0);
    assert_eq!(s["archived"], true);
    let (_, rs) = call(&app, Method::GET, &format!("/spools/{id}"), None).await;
    assert_eq!(rs["status"], "empty");
    // More after that changes nothing.
    let (status, _, s) = sm(
        &smr,
        &t,
        Method::PUT,
        &format!("/spool/{n}/use"),
        Some(json!({ "use_weight": 1 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(s["remaining_weight"], 0.0);

    for (body, why) in [
        (json!({ "use_weight": 1, "use_length": 1 }), "Only specify"),
        (json!({}), "Either"),
        (json!({ "use_weight": -1 }), "0 or more"),
        (json!({ "use_weight": "a" }), "number"),
    ] {
        let (status, _, e) = sm(
            &smr,
            &t,
            Method::PUT,
            &format!("/spool/{n}/use"),
            Some(body),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(e["message"].as_str().unwrap().contains(why), "{e}");
    }
    let (status, _, _) = sm(
        &smr,
        &t,
        Method::PUT,
        "/spool/999999/use",
        Some(json!({ "use_length": 5 })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn small_reports_add_up() {
    let (_, app, smr) = setup().await;
    let t = token(&app).await;
    spool(&app, "Red", 500.0).await;
    let n = number_of(&smr, &t, "Red").await;
    // Moonraker reports every few seconds; 0.004 g each would round to nothing.
    let mut last = Value::Null;
    for _ in 0..10 {
        let (_, _, s) = sm(
            &smr,
            &t,
            Method::PUT,
            &format!("/spool/{n}/use"),
            Some(json!({ "use_weight": 0.004 })),
        )
        .await;
        last = s;
    }
    assert_eq!(last["remaining_weight"], 499.96);
}

#[tokio::test]
async fn a_spool_in_a_printer_rollcall_follows_isnt_counted_twice() {
    let (st, app, smr) = setup().await;
    let t = token(&app).await;
    let id = spool(&app, "Red", 500.0).await;
    let n = number_of(&smr, &t, "Red").await;
    let (_, printer) = call(
        &app,
        Method::POST,
        "/printers",
        Some(json!({ "name": "U1" })),
    )
    .await;
    let printer_id = printer["id"].as_str().unwrap().to_string();
    let (status, body) = call(
        &app,
        Method::PUT,
        &format!("/printers/{printer_id}/connection"),
        Some(json!({ "connector_id": null, "kind": "moonraker", "host": "127.0.0.1", "enabled": false })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    put_in_printer(&app, &printer_id, 0, &id).await;
    let used = |w: f64| {
        let (smr, t) = (smr.clone(), t.clone());
        async move {
            let (status, _, s) = sm(
                &smr,
                &t,
                Method::PUT,
                &format!("/spool/{n}/use"),
                Some(json!({ "use_weight": w })),
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{s}");
            s["remaining_weight"].as_f64().unwrap()
        }
    };
    // Its connection is off: Rollcall doesn't follow it, so the report counts.
    assert_eq!(used(10.0).await, 490.0);
    // On (turned on here, so no test connects to a printer): Rollcall logs
    // that printer's prints itself, and the report is left out.
    st.pool
        .run(q("UPDATE printer_connections SET enabled = $1").bind(true))
        .await
        .unwrap();
    assert_eq!(used(10.0).await, 490.0);
    // Out of the printer, it counts again.
    let (status, body) = call(
        &app,
        Method::POST,
        &format!("/spools/{id}/shelf"),
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(used(10.0).await, 480.0);
}

#[tokio::test]
async fn a_view_only_account_changes_nothing() {
    let st = state(test_db().await);
    let (admin, _) = as_user_in(st.clone(), "admin").await;
    let (member, member_id) = as_user_in(st.clone(), "member").await;
    let smr = routes::spoolman(st.clone());
    spool(&member, "Red", 500.0).await;
    let t = token(&member).await;
    let n = number_of(&smr, &t, "Red").await;
    let (status, body) = call(
        &admin,
        Method::PUT,
        &format!("/users/{member_id}"),
        Some(json!({ "role": "viewer" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, _, _) = sm(&smr, &t, Method::GET, &format!("/spool/{n}"), None).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _, _) = sm(
        &smr,
        &t,
        Method::PUT,
        &format!("/spool/{n}/use"),
        Some(json!({ "use_weight": 1 })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    // Nor link or take off a tag, either way.
    for (method, path, body) in [
        (
            Method::POST,
            format!("/spool/{n}/tag"),
            Some(json!({ "uid": "0102" })),
        ),
        (Method::DELETE, format!("/spool/{n}/tag/0102"), None),
        (
            Method::PATCH,
            format!("/spool/{n}"),
            Some(json!({ "extra": { "nfc_id": "\"0102\"" } })),
        ),
    ] {
        let (status, _, e) = sm(&smr, &t, method, &path, body).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{path}: {e}");
    }
    // And it can't make a Spoolman token.
    let (status, _) = call(
        &member,
        Method::POST,
        "/account/spoolman-tokens",
        Some(json!({ "name": "x" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    // Signed in with its password, it can still delete the ones it has.
    let web = routes::api(st.clone());
    let (status, h, _) = send(
        &web,
        Method::POST,
        "/auth/login",
        Some(json!({ "username": "member", "password": "test password" })),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let session = cookie(&h);
    let (_, _, list) = send(
        &web,
        Method::GET,
        "/account/spoolman-tokens",
        None,
        Some(session.clone()),
    )
    .await;
    let id = list[0]["id"].as_str().unwrap().to_string();
    let (status, _, body) = send(
        &web,
        Method::DELETE,
        &format!("/account/spoolman-tokens/{id}"),
        None,
        Some(session),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
    let (status, _, _) = sm(&smr, &t, Method::GET, "/health", None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn linking_cards_at_once_from_two_places_works() {
    let (_, app, smr) = setup().await;
    let t = token(&app).await;
    let id = spool(&app, "Red", 500.0).await;
    let n = number_of(&smr, &t, "Red").await;
    let uri = format!("/spool/{n}");
    let tries = (0..6).map(|_| {
        sm(
            &smr,
            &t,
            Method::PATCH,
            &uri,
            Some(json!({ "extra": { "card_uids": "\"AABBCCDD,01020304\"" } })),
        )
    });
    let all = tokio::time::timeout(
        std::time::Duration::from_secs(60),
        futures_util::future::join_all(tries),
    )
    .await
    .expect("linking at once took more than a minute");
    for (status, _, r) in all {
        assert_eq!(status, StatusCode::OK, "{r}");
    }
    let (_, s) = call(&app, Method::GET, &format!("/spools/{id}"), None).await;
    let mut tags: Vec<&str> = s["tag_uids"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t.as_str().unwrap())
        .collect();
    tags.sort_unstable();
    assert_eq!(tags, ["01020304", "AABBCCDD"]);
}

#[tokio::test]
async fn out_of_range_reports_are_refused() {
    let (_, app, smr) = setup().await;
    let t = token(&app).await;
    spool(&app, "Red", 500.0).await;
    let n = number_of(&smr, &t, "Red").await;
    for body in [
        json!({ "use_length": 1e30 }),
        json!({ "use_length": 1e20 }),
        json!({ "use_weight": 1e30 }),
    ] {
        let (status, _, e) = sm(
            &smr,
            &t,
            Method::PUT,
            &format!("/spool/{n}/use"),
            Some(body.clone()),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}: {e}");
        assert!(e["message"].is_string(), "{e}");
    }
    // At most 20 cards on one spool.
    let many: Vec<String> = (0..21).map(|i| format!("{:08X}", i + 1)).collect();
    let (status, _, e) = sm(
        &smr,
        &t,
        Method::PATCH,
        &format!("/spool/{n}"),
        Some(json!({ "extra": { "card_uids": many.join(",") } })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{e}");
    let (status, _, _) = sm(
        &smr,
        &t,
        Method::PATCH,
        &format!("/spool/{n}"),
        Some(json!({ "extra": { "card_uids": many[..20].join(",") } })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn changing_the_password_deletes_the_spoolman_tokens() {
    let (_, app, smr) = setup().await;
    let t = token(&app).await;
    let (status, body) = call(
        &app,
        Method::PUT,
        "/account/password",
        Some(json!({ "current_password": "test password", "new_password": "another password" })),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
    let (status, _, _) = sm(&smr, &t, Method::GET, "/health", None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn served_under_spoolman_with_the_base_path() {
    let st = state(test_db().await);
    let app = signed_in(st.clone()).await;
    let t = token(&app).await;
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
    let router = routes::router(st, &config, None);
    let (status, h, body) = send(
        &router,
        Method::GET,
        &format!("/rollcall/spoolman/{t}/api/v1/info"),
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["version"], "0.27.1");
    assert_eq!(h[header::CACHE_CONTROL], "no-store");
    let (status, _, _) = send(
        &router,
        Method::GET,
        "/rollcall/spoolman/nope/api/v1/info",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

/// `f`, or a failed test after 10 seconds: a socket that never answers
/// fails the test rather than hanging it.
async fn within<T>(what: &str, f: impl std::future::Future<Output = T>) -> T {
    tokio::time::timeout(std::time::Duration::from_secs(10), f)
        .await
        .unwrap_or_else(|_| panic!("{what} took more than 10 seconds"))
}

/// A Spoolman API served on a real port, for the WebSocket.
async fn serve(st: AppState) -> u16 {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let router = routes::spoolman(st);
    tokio::spawn(async move {
        axum::serve(
            listener,
            router.into_make_service_with_connect_info::<std::net::SocketAddr>(),
        )
        .await
        .unwrap();
    });
    port
}

#[tokio::test]
async fn the_websocket_stays_open_and_answers() {
    use rollcall::connect::ws::{Incoming, OpenError, Socket};
    use rollcall::net::Reach;
    let (st, app, _) = setup().await;
    let t = token(&app).await;
    let port = serve(st).await;
    // Moonraker's socket, and Fluidd's.
    for path in [format!("/{t}/api/v1/spool"), format!("/{t}/api/v1/")] {
        let mut ws = within(
            "opening",
            Socket::open(&Reach::Anywhere.into(), "127.0.0.1", port, &path),
        )
        .await
        .unwrap_or_else(|e| panic!("{path}: {e}"));
        within("sending", ws.send_text("hello")).await.unwrap();
        match within("the answer", ws.next()).await.unwrap() {
            Incoming::Text(text) => assert_eq!(text, r#"{"status":"healthy"}"#),
            other => panic!("{other:?}"),
        }
        within("a ping", ws.ping()).await.unwrap();
    }
    match within(
        "opening with a wrong token",
        Socket::open(
            &Reach::Anywhere.into(),
            "127.0.0.1",
            port,
            "/rcsm_nope/api/v1/spool",
        ),
    )
    .await
    {
        Err(OpenError::Refused(401)) => {}
        Err(e) => panic!("{e}"),
        Ok(_) => panic!("a wrong token opened a socket"),
    }
}

/// What Moonraker (`moonraker/components/spoolman.py`) and the U1 firmware's
/// SpoolLink (`spoollink.py`, `spoollink_migrate.py`) send, in their order.
#[tokio::test]
async fn moonraker_and_the_u1_firmware_as_they_call() {
    let (st, app, smr) = setup().await;
    let t = token(&app).await;
    let red = spool(&app, "Red", 800.0).await;
    let blue = spool(&app, "Blue", 800.0).await;
    let port = serve(st).await;

    // The firmware's settings check: curl "${URL}/api/v1/info" | grep '"version"'.
    let (status, _, info) = sm(&smr, &t, Method::GET, "/info", None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(info.to_string().contains("\"version\""));
    // SpoolLink at start: its fields, added when missing.
    for entity in ["spool", "filament"] {
        let (status, _, fields) =
            sm(&smr, &t, Method::GET, &format!("/field/{entity}"), None).await;
        assert_eq!(status, StatusCode::OK);
        assert!(fields.as_array().is_some());
    }
    // Moonraker opens its socket: without it, it reports nothing.
    let mut ws = within(
        "opening",
        rollcall::connect::ws::Socket::open(
            &rollcall::net::Reach::Anywhere.into(),
            "127.0.0.1",
            port,
            &format!("/{t}/api/v1/spool"),
        ),
    )
    .await
    .unwrap();
    // A card is read: SpoolLink lists up to 1000 spools and looks for its UID.
    let (status, _, list) = sm(&smr, &t, Method::GET, "/spool?limit=1000", None).await;
    assert_eq!(status, StatusCode::OK);
    let uid = "04A1B2C3D4E5F6";
    let parse = |s: &Value| -> Vec<String> {
        let raw = s["extra"]["card_uids"].as_str().unwrap_or("");
        let raw = raw.trim().trim_matches('"');
        raw.split(',')
            .filter(|u| !u.trim().is_empty())
            .map(|u| u.trim().to_uppercase())
            .collect()
    };
    assert!(
        list.as_array()
            .unwrap()
            .iter()
            .all(|s| !parse(s).contains(&uid.to_string()))
    );
    // SET_SPOOL_ID picks the red spool: GET it, then link the card,
    // body {"extra": {"card_uids": json.dumps(",".join(uids))}}.
    let r = number_of(&smr, &t, "Red").await;
    let (status, _, s) = sm(&smr, &t, Method::GET, &format!("/spool/{r}"), None).await;
    assert_eq!(status, StatusCode::OK);
    let mut uids = parse(&s);
    uids.push(uid.into());
    let encoded = serde_json::to_string(&uids.join(",")).unwrap();
    let (status, _, s) = sm(
        &smr,
        &t,
        Method::PATCH,
        &format!("/spool/{r}"),
        Some(json!({ "extra": { "card_uids": encoded } })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{s}");
    assert_eq!(parse(&s), [uid]);
    // The next read of the card finds exactly that spool.
    let (_, _, list) = sm(&smr, &t, Method::GET, "/spool?limit=1000", None).await;
    let owners: Vec<i64> = list
        .as_array()
        .unwrap()
        .iter()
        .filter(|s| parse(s).contains(&uid.to_string()))
        .map(|s| s["id"].as_i64().unwrap())
        .collect();
    assert_eq!(owners, [r]);
    // The migrate script's list.
    let (status, _, _) = sm(
        &smr,
        &t,
        Method::GET,
        "/spool?limit=1000&allow_archived=true",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    // Moonraker on (re)connecting checks the active spool, then reports
    // the extrusion every sync_rate seconds: {"use_length": mm}.
    let (status, _, _) = sm(&smr, &t, Method::GET, &format!("/spool/{r}"), None).await;
    assert_eq!(status, StatusCode::OK);
    for mm in [120.5, 340.25, 88.0] {
        let (status, _, s) = sm(
            &smr,
            &t,
            Method::PUT,
            &format!("/spool/{r}/use"),
            Some(json!({ "use_length": mm })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{s}");
    }
    let (_, rs) = call(&app, Method::GET, &format!("/spools/{red}"), None).await;
    let left = rs["remaining_weight_g"].as_f64().unwrap();
    assert!(left < 800.0 && left > 797.0, "{left}");
    // Unlinking the card (the channel is cleared): the list without it.
    let (status, _, s) = sm(
        &smr,
        &t,
        Method::PATCH,
        &format!("/spool/{r}"),
        Some(json!({ "extra": { "card_uids": serde_json::to_string("").unwrap() } })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{s}");
    assert!(parse(&s).is_empty());
    // A spool deleted in Rollcall: Moonraker's next report gets the 404
    // that makes it drop the spool.
    call(&app, Method::DELETE, &format!("/spools/{red}"), None).await;
    let (status, _, e) = sm(
        &smr,
        &t,
        Method::PUT,
        &format!("/spool/{r}/use"),
        Some(json!({ "use_length": 10.0 })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(e["message"].is_string(), "{e}");
    // The socket is still open.
    within("sending", ws.send_text("ping")).await.unwrap();
    assert!(matches!(
        within("the answer", ws.next()).await.unwrap(),
        rollcall::connect::ws::Incoming::Text(_)
    ));
    let _ = blue;
}
