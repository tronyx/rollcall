//! Exchange rates: the daily fetch (from a stub, never the internet), typed
//! rates, and totals in several currencies added up in your own.

use super::*;
use rollcall::repo::rates::{self, Fetched};
use std::sync::atomic::{AtomicUsize, Ordering};

/// The API as an admin and as a member, on one database.
async fn admin_and_member() -> (Db, Router, Router) {
    let pool = test_db().await;
    let st = state(pool.clone());
    let (admin, _) = as_user_in(st.clone(), "ada").await;
    let (member, _) = as_user_in(st, "max").await;
    (pool, admin, member)
}

/// A stand-in for Frankfurter on a local port: it answers `body` with
/// `status`, and counts the requests.
async fn stub(status: StatusCode, body: &'static str) -> (String, Arc<AtomicUsize>) {
    let hits = Arc::new(AtomicUsize::new(0));
    let count = hits.clone();
    let app = Router::new().route(
        "/latest",
        axum::routing::get(move || {
            let count = count.clone();
            async move {
                count.fetch_add(1, Ordering::SeqCst);
                (status, body)
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (format!("http://{addr}/latest"), hits)
}

const ANSWER: &str = r#"{"amount":1.0,"base":"EUR","date":"2026-12-23","rates":{"USD":1.04,"GBP":0.83,"JPY":163.5}}"#;

async fn rate_of(app: &Router, currency: &str) -> Value {
    let (status, r) = call(app, Method::GET, "/exchange-rates", None).await;
    assert_eq!(status, StatusCode::OK, "{r}");
    r["rates"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["currency"] == currency)
        .cloned()
        .unwrap_or(Value::Null)
}

async fn set_rates(app: &Router, body: Value) -> (StatusCode, Value) {
    call(app, Method::PUT, "/exchange-rates", Some(body)).await
}

#[tokio::test]
async fn everyone_sees_the_rates_and_only_admins_change_them() {
    let (_, admin, member) = admin_and_member().await;
    let (status, r) = call(&member, Method::GET, "/exchange-rates", None).await;
    assert_eq!(status, StatusCode::OK, "{r}");
    assert_eq!(r["fetch"], true, "on unless turned off");
    assert_eq!(r["fetched_at"], Value::Null);
    assert_eq!(r["home"], "USD");
    assert_eq!(r["rates"], json!([]));
    // Which currencies the server uses is for admins.
    assert_eq!(r["in_use"], json!([]));
    let (_, r) = call(&admin, Method::GET, "/exchange-rates", None).await;
    assert_eq!(r["in_use"], json!(["USD"]), "{r}");

    let (status, _) = set_rates(&member, json!({ "manual": { "USD": 1.2 } })).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = set_rates(&member, json!({ "fetch": false })).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, r) = set_rates(&admin, json!({ "manual": { "usd": 1.2 } })).await;
    assert_eq!(status, StatusCode::OK, "{r}");
    let usd = rate_of(&member, "USD").await;
    assert_eq!(usd["rate"], 1.2, "{usd}");
    assert_eq!(usd["source"], "manual");
    assert_eq!(usd["manual"], 1.2);
    assert_eq!(usd["fetched"], Value::Null);

    for bad in [
        json!({ "manual": { "EUR": 1.0 } }),
        json!({ "manual": { "DOLLARS": 1.0 } }),
        json!({ "manual": { "GBP": 0 } }),
        json!({ "manual": { "GBP": -2 } }),
        // Too small to keep alike on every database.
        json!({ "manual": { "GBP": 0.0000001 } }),
    ] {
        let (status, err) = set_rates(&admin, bad.clone()).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}: {err}");
    }

    // Null takes a typed rate away.
    let (status, _) = set_rates(&admin, json!({ "manual": { "USD": null } })).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(rate_of(&member, "USD").await, Value::Null);
}

#[tokio::test]
async fn the_daily_fetch_stores_the_rates_and_typed_ones_win() {
    let (pool, admin, _) = admin_and_member().await;
    let (url, hits) = stub(StatusCode::OK, ANSWER).await;
    let http = rates::client().unwrap();
    assert_eq!(
        rates::fetch(&pool, &http, &url).await.unwrap(),
        Fetched::Stored(3)
    );
    assert_eq!(hits.load(Ordering::SeqCst), 1);
    let usd = rate_of(&admin, "USD").await;
    assert_eq!(usd["rate"], 1.04, "{usd}");
    assert_eq!(usd["source"], "ecb");
    assert_eq!(usd["date"], "2026-12-23");
    let (_, r) = call(&admin, Method::GET, "/exchange-rates", None).await;
    assert!(r["fetched_at"].is_string(), "{r}");

    // A typed rate wins, and the bank's is still shown beside it.
    set_rates(&admin, json!({ "manual": { "USD": 1.25 } })).await;
    let usd = rate_of(&admin, "USD").await;
    assert_eq!(usd["rate"], 1.25, "{usd}");
    assert_eq!(usd["fetched"], 1.04);
    rates::fetch(&pool, &http, &url).await.unwrap();
    assert_eq!(rate_of(&admin, "USD").await["rate"], 1.25);
}

#[tokio::test]
async fn a_failed_fetch_keeps_the_old_rates() {
    let (pool, admin, _) = admin_and_member().await;
    let http = rates::client().unwrap();
    let (good, _) = stub(StatusCode::OK, ANSWER).await;
    rates::fetch(&pool, &http, &good).await.unwrap();
    for (status, body) in [
        (StatusCode::INTERNAL_SERVER_ERROR, "down"),
        (StatusCode::OK, "<html>not rates</html>"),
    ] {
        let (bad, _) = stub(status, body).await;
        assert!(rates::fetch(&pool, &http, &bad).await.is_err());
        assert_eq!(rate_of(&admin, "GBP").await["rate"], 0.83);
    }
}

#[tokio::test]
async fn turned_off_the_fetch_asks_nothing() {
    let (pool, admin, _) = admin_and_member().await;
    let (url, hits) = stub(StatusCode::OK, ANSWER).await;
    let (status, r) = set_rates(&admin, json!({ "fetch": false })).await;
    assert_eq!(status, StatusCode::OK, "{r}");
    assert_eq!(r["fetch"], false, "{r}");
    let http = rates::client().unwrap();
    assert_eq!(
        rates::fetch(&pool, &http, &url).await.unwrap(),
        Fetched::Off
    );
    assert_eq!(hits.load(Ordering::SeqCst), 0, "no request at all");
    assert_eq!(rate_of(&admin, "USD").await, Value::Null);
    // Typed rates still work without it.
    set_rates(&admin, json!({ "manual": { "USD": 1.1 } })).await;
    assert_eq!(rate_of(&admin, "USD").await["rate"], 1.1);
}

async fn priced(app: &Router, color: &str, left: f64, price: f64, currency: &str) -> String {
    let mut body = new_spool(color, "#000000", left);
    body["initial_weight_g"] = json!(1000);
    body["purchase_price"] = json!(price);
    body["currency"] = json!(currency);
    let (status, s) = call(app, Method::POST, "/spools", Some(body)).await;
    assert_eq!(status, StatusCode::CREATED, "{s}");
    s["id"].as_str().unwrap().to_string()
}

/// The Value tile: one total in your currency, saying how many spools were
/// converted and the rates' date. A currency with no rate stays apart.
#[tokio::test]
async fn the_value_adds_up_in_your_currency() {
    let (_, admin, _) = admin_and_member().await;
    priced(&admin, "Black", 500.0, 20.0, "USD").await;
    // Three rolls in one entry, 30 for the three.
    let mut red = new_spool("Red", "#ff0000", 750.0);
    red["initial_weight_g"] = json!(3000);
    red["purchase_price"] = json!(30);
    red["currency"] = json!("EUR");
    red["spool_count"] = json!(3);
    let (status, r) = call(&admin, Method::POST, "/spools", Some(red)).await;
    assert_eq!(status, StatusCode::CREATED, "{r}");
    priced(&admin, "Blue", 1000.0, 1000.0, "JPY").await;

    // No rates yet: one amount per currency, as before.
    let (_, stats) = call(&admin, Method::GET, "/stats", None).await;
    assert_eq!(stats["value_converted"], 0, "{stats}");
    assert_eq!(stats["value_rates_date"], Value::Null);
    assert_eq!(stats["value_left"].as_array().unwrap().len(), 3, "{stats}");

    // 1 EUR is 1.25 USD: the 7.50 EUR left is 9.375 USD.
    set_rates(&admin, json!({ "manual": { "USD": 1.25 } })).await;
    let (_, stats) = call(&admin, Method::GET, "/stats", None).await;
    assert_eq!(
        stats["value_left"],
        json!([
            { "currency": "USD", "amount": 19.38 },
            { "currency": "JPY", "amount": 1000.0 }
        ]),
        "{stats}"
    );
    // Each roll counts.
    assert_eq!(stats["value_converted"], 3);
    assert_eq!(
        stats["value_rates_date"],
        rate_of(&admin, "USD").await["date"]
    );
}

/// The Stats page's cost totals, added up in your currency.
#[tokio::test]
async fn usage_costs_add_up_in_your_currency() {
    let (_, admin, _) = admin_and_member().await;
    let usd = priced(&admin, "Black", 1000.0, 20.0, "USD").await;
    let eur = priced(&admin, "Red", 1000.0, 30.0, "EUR").await;
    let gbp = priced(&admin, "Blue", 1000.0, 10.0, "GBP").await;
    for id in [&usd, &eur, &gbp] {
        let (status, r) = call(
            &admin,
            Method::POST,
            &format!("/spools/{id}/weight"),
            Some(json!({ "kind": "quick_adjust", "delta_g": -100 })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{r}");
    }
    let (_, usage) = call(&admin, Method::GET, "/stats/usage", None).await;
    assert_eq!(
        usage["totals"]["home"],
        Value::Null,
        "nothing to convert yet"
    );

    set_rates(&admin, json!({ "manual": { "USD": 1.25 } })).await;
    let (_, usage) = call(&admin, Method::GET, "/stats/usage", None).await;
    let home = &usage["totals"]["home"];
    // 2 USD, and 3 EUR at 1.25; the 1 GBP has no rate.
    assert_eq!(home["currency"], "USD", "{usage}");
    assert_eq!(
        home["filament"],
        json!({ "USD": 5.75, "GBP": 1.0 }),
        "{home}"
    );
    assert_eq!(home["other"], json!({ "USD": 5.75, "GBP": 1.0 }), "{home}");
    assert_eq!(home["total"], json!({ "USD": 5.75, "GBP": 1.0 }), "{home}");
    assert_eq!(home["converted"], json!(["EUR"]));
    assert!(home["rates_date"].is_string(), "{home}");
    // The amounts as they were stay in their own currencies.
    assert_eq!(usage["totals"]["other_costs"]["EUR"], 3.0);
}

/// Merging entries priced in two currencies converts to the kept entry's
/// currency at today's rate, and the history says so. Without a rate it is
/// refused, as before.
#[tokio::test]
async fn merging_prices_in_two_currencies_converts_them() {
    let (_, admin, _) = admin_and_member().await;
    let usd = priced(&admin, "Red", 1000.0, 20.0, "USD").await;
    let eur = priced(&admin, "Red", 1000.0, 16.0, "EUR").await;
    let (status, err) = call(
        &admin,
        Method::POST,
        &format!("/spools/{usd}/merge"),
        Some(json!({ "spool_ids": [eur] })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{err}");
    assert!(err.to_string().contains("exchange rate for USD"), "{err}");

    set_rates(&admin, json!({ "manual": { "USD": 1.25 } })).await;
    let (status, m) = call(
        &admin,
        Method::POST,
        &format!("/spools/{usd}/merge"),
        Some(json!({ "spool_ids": [eur] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{m}");
    assert_eq!(m["currency"], "USD");
    assert_eq!(m["purchase_price"], 40.0, "{m}");
    let (_, history) = call(
        &admin,
        Method::GET,
        &format!("/spools/{usd}/weight-events"),
        None,
    )
    .await;
    let note = history[0]["note"].as_str().unwrap_or_default().to_string();
    assert!(note.contains("16.00 EUR"), "{history}");
    assert!(note.contains("converted to USD"), "{history}");
}

/// The API as an admin and a member, fetching from `url`.
async fn fetching_from(url: &str) -> (Db, AppState, Router, Router) {
    let pool = test_db().await;
    let st = AppState {
        rates: rates::Fetcher::new(url),
        ..state(pool.clone())
    };
    let (admin, _) = as_user_in(st.clone(), "ada").await;
    let (member, _) = as_user_in(st.clone(), "max").await;
    (pool, st, admin, member)
}

#[tokio::test]
async fn fetch_now_is_for_admins_and_says_how_it_went() {
    let (url, hits) = stub(StatusCode::OK, ANSWER).await;
    let (_, _, admin, member) = fetching_from(&url).await;
    let now = "/admin/exchange-rates/fetch";
    let (status, _) = call(&member, Method::POST, now, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(hits.load(Ordering::SeqCst), 0);

    let (status, r) = call(&admin, Method::POST, now, None).await;
    assert_eq!(status, StatusCode::OK, "{r}");
    assert_eq!(hits.load(Ordering::SeqCst), 1);
    assert!(r["fetched_at"].is_string(), "{r}");
    assert_eq!(rate_of(&admin, "USD").await["fetched"], 1.04);

    // Off, it asks nothing.
    set_rates(&admin, json!({ "fetch": false })).await;
    let (status, err) = call(&admin, Method::POST, now, None).await;
    assert_eq!(status, StatusCode::CONFLICT, "{err}");
    assert_eq!(hits.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn fetch_now_reports_a_failure() {
    let (url, _) = stub(StatusCode::INTERNAL_SERVER_ERROR, "down").await;
    let (_, _, admin, _) = fetching_from(&url).await;
    let (status, err) = call(&admin, Method::POST, "/admin/exchange-rates/fetch", None).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{err}");
    assert!(err.to_string().contains("couldn't be fetched"), "{err}");
}

/// An answer far bigger than any real one is refused.
#[tokio::test]
async fn a_huge_answer_is_refused() {
    let big: &'static str =
        Box::leak(format!("{{\"pad\":\"{}\"}}", "x".repeat(200_000)).into_boxed_str());
    let (url, _) = stub(StatusCode::OK, big).await;
    let pool = test_db().await;
    let http = rates::client().unwrap();
    let err = rates::fetch(&pool, &http, &url).await.unwrap_err();
    assert!(err.to_string().contains("too large"), "{err}");
}

/// Turning the fetch back on fetches soon, not a day later.
#[tokio::test]
async fn turning_the_fetch_on_fetches_soon() {
    let (url, hits) = stub(StatusCode::OK, ANSWER).await;
    let (pool, st, admin, _) = fetching_from(&url).await;
    // The daily task, with its first round an hour away.
    tokio::spawn(
        st.rates
            .clone()
            .run(pool, std::time::Duration::from_secs(3600)),
    );
    set_rates(&admin, json!({ "fetch": false })).await;
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    assert_eq!(hits.load(Ordering::SeqCst), 0);
    let (status, _) = set_rates(&admin, json!({ "fetch": true })).await;
    assert_eq!(status, StatusCode::OK);
    until("the fetch", || async { hits.load(Ordering::SeqCst) == 1 }).await;
    // Saving with it already on doesn't fetch again.
    set_rates(&admin, json!({ "fetch": true })).await;
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    assert_eq!(hits.load(Ordering::SeqCst), 1);
}

/// With the fetch off, the bank's rates fetched before stay in use, with
/// their date; a typed rate still wins.
#[tokio::test]
async fn with_the_fetch_off_the_last_bank_rates_stay_in_use() {
    let (pool, admin, _) = admin_and_member().await;
    let (url, _) = stub(StatusCode::OK, ANSWER).await;
    rates::fetch(&pool, &rates::client().unwrap(), &url)
        .await
        .unwrap();
    set_rates(&admin, json!({ "fetch": false })).await;
    let usd = rate_of(&admin, "USD").await;
    assert_eq!(usd["rate"], 1.04, "{usd}");
    assert_eq!(usd["fetched_date"], "2026-12-23", "{usd}");
    priced(&admin, "Black", 1000.0, 10.4, "USD").await;
    priced(&admin, "Red", 1000.0, 10.0, "EUR").await;
    let (_, stats) = call(&admin, Method::GET, "/stats", None).await;
    assert_eq!(
        stats["value_left"],
        json!([{ "currency": "USD", "amount": 20.8 }])
    );
    assert_eq!(stats["value_rates_date"], "2026-12-23");
    // A typed rate keeps the bank's own date beside it.
    set_rates(&admin, json!({ "manual": { "USD": 1.2 } })).await;
    let usd = rate_of(&admin, "USD").await;
    assert_eq!(usd["rate"], 1.2);
    assert_eq!(usd["fetched_date"], "2026-12-23", "{usd}");
}

/// Converting between two currencies that both need a rate, with EUR as
/// your own currency in one case.
#[tokio::test]
async fn totals_convert_between_any_two_currencies() {
    let (_, admin, _) = admin_and_member().await;
    set_rates(&admin, json!({ "manual": { "USD": 1.25, "GBP": 0.8 } })).await;
    priced(&admin, "Black", 1000.0, 10.0, "GBP").await;
    priced(&admin, "Red", 1000.0, 5.0, "USD").await;
    // 10 GBP is 12.50 EUR, which is 15.625 USD.
    let (_, stats) = call(&admin, Method::GET, "/stats", None).await;
    assert_eq!(
        stats["value_left"],
        json!([{ "currency": "USD", "amount": 20.63 }]),
        "{stats}"
    );
    let (_, mut settings) = call(&admin, Method::GET, "/settings", None).await;
    settings["default_currency"] = json!("EUR");
    let (status, s) = call(&admin, Method::PUT, "/settings", Some(settings)).await;
    assert_eq!(status, StatusCode::OK, "{s}");
    // 12.50 EUR and 4 EUR.
    let (_, stats) = call(&admin, Method::GET, "/stats", None).await;
    assert_eq!(
        stats["value_left"],
        json!([{ "currency": "EUR", "amount": 16.5 }]),
        "{stats}"
    );
    assert_eq!(stats["value_converted"], 2);
}

/// An admin's API tokens change the rates only with full access, and a
/// viewer never does. Anyone reads them, but only full admin access sees
/// which currencies are in use.
#[tokio::test]
async fn tokens_and_viewers_against_the_rates() {
    use super::auth::{a3_three_roles, a3_token};
    let (url, hits) = stub(StatusCode::OK, ANSWER).await;
    let pool = test_db().await;
    let st = AppState {
        rates: rates::Fetcher::new(&url),
        ..state(pool.clone())
    };
    let app = routes::api(st);
    let (ada, _, vic) = a3_three_roles(&app).await;
    let read = a3_token(&app, &ada, json!({ "name": "dashboard", "scope": "read" })).await;
    let write = a3_token(&app, &ada, json!({ "name": "slicer", "scope": "write" })).await;
    let full = a3_token(&app, &ada, json!({ "name": "backups", "scope": "full" })).await;
    let set = json!({ "manual": { "USD": 1.2 } });
    let fetch = "/admin/exchange-rates/fetch";

    // Everyone reads them; the currencies in use only with full access.
    for (who, in_use) in [
        (&read, json!([])),
        (&write, json!([])),
        (&vic, json!([])),
        (&full, json!(["USD"])),
    ] {
        let (status, _, r) = send(
            &app,
            Method::GET,
            "/exchange-rates",
            None,
            Some(who.clone()),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{r}");
        assert_eq!(r["in_use"], in_use, "{r}");
    }

    // A read or write token is refused, though its account is an admin's.
    for who in [&read, &write] {
        let (status, _, body) = send(
            &app,
            Method::PUT,
            "/exchange-rates",
            Some(set.clone()),
            Some(who.clone()),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
        assert_eq!(body["error"]["code"], "token_scope", "{body}");
        let (status, _, body) = send(&app, Method::POST, fetch, None, Some(who.clone())).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
        assert_eq!(body["error"]["code"], "token_scope", "{body}");
    }
    // A viewer is refused too.
    let (status, _, body) = send(
        &app,
        Method::PUT,
        "/exchange-rates",
        Some(set.clone()),
        Some(vic.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    let (status, _, body) = send(&app, Method::POST, fetch, None, Some(vic.clone())).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(hits.load(Ordering::SeqCst), 0, "nothing was fetched");
    let (_, _, r) = send(
        &app,
        Method::GET,
        "/exchange-rates",
        None,
        Some(ada.clone()),
    )
    .await;
    assert_eq!(r["rates"], json!([]), "nothing was changed: {r}");

    // A full token does what its admin does.
    let (status, _, r) = send(
        &app,
        Method::PUT,
        "/exchange-rates",
        Some(set),
        Some(full.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{r}");
    let (status, _, r) = send(&app, Method::POST, fetch, None, Some(full.clone())).await;
    assert_eq!(status, StatusCode::OK, "{r}");
    assert_eq!(hits.load(Ordering::SeqCst), 1);
    let usd = r["rates"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["currency"] == "USD")
        .cloned()
        .unwrap();
    assert_eq!(usd["rate"], 1.2, "{usd}");
    assert_eq!(usd["fetched"], 1.04, "{usd}");
}

/// A spool with no price, in another currency, needs no exchange rate to
/// be merged: only priced spools are converted, and the unpriced one costs
/// what the priced ones do, gram for gram. Prices all in one currency keep
/// it; prices in several are converted to the kept entry's currency, also
/// when the kept entry has no price.
#[tokio::test]
async fn merging_an_unpriced_entry_in_another_currency() {
    let (_, admin, _) = admin_and_member().await;
    let unpriced = |color: &str, currency: &str| {
        let mut body = new_spool(color, "#000000", 1000.0);
        body["initial_weight_g"] = json!(1000);
        body["currency"] = json!(currency);
        body["purchase_price"] = Value::Null;
        body
    };
    let merge = |kept: String, other: String| {
        let admin = admin.clone();
        async move {
            call(
                &admin,
                Method::POST,
                &format!("/spools/{kept}/merge"),
                Some(json!({ "spool_ids": [other] })),
            )
            .await
        }
    };

    // Kept: 20 USD. Merged in: an EUR spool with no price. No rates at all.
    let usd = priced(&admin, "Red", 1000.0, 20.0, "USD").await;
    let (status, eur) = call(
        &admin,
        Method::POST,
        "/spools",
        Some(unpriced("Red", "EUR")),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{eur}");
    let (status, m) = merge(usd, eur["id"].as_str().unwrap().to_string()).await;
    assert_eq!(status, StatusCode::OK, "{m}");
    assert_eq!(m["currency"], "USD", "{m}");
    assert_eq!(m["purchase_price"], 40.0, "{m}");

    // Kept: the unpriced EUR spool. Merged in: 16 GBP. The price is in GBP.
    let (status, kept) = call(
        &admin,
        Method::POST,
        "/spools",
        Some(unpriced("Blue", "EUR")),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{kept}");
    let gbp = priced(&admin, "Blue", 1000.0, 16.0, "GBP").await;
    let (status, m) = merge(kept["id"].as_str().unwrap().to_string(), gbp).await;
    assert_eq!(status, StatusCode::OK, "{m}");
    assert_eq!(m["currency"], "GBP", "{m}");
    assert_eq!(m["purchase_price"], 32.0, "{m}");

    // Kept: an unpriced EUR spool. Merged in: 16 GBP and 25 USD. Two
    // currencies are converted to the kept entry's, though it had no price,
    // and without the rates that is refused.
    let (status, kept) = call(
        &admin,
        Method::POST,
        "/spools",
        Some(unpriced("Green", "EUR")),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{kept}");
    let kept = kept["id"].as_str().unwrap().to_string();
    let gbp = priced(&admin, "Green", 1000.0, 16.0, "GBP").await;
    let usd = priced(&admin, "Green", 1000.0, 25.0, "USD").await;
    let both = |kept: String| {
        let admin = admin.clone();
        let (gbp, usd) = (gbp.clone(), usd.clone());
        async move {
            call(
                &admin,
                Method::POST,
                &format!("/spools/{kept}/merge"),
                Some(json!({ "spool_ids": [gbp, usd] })),
            )
            .await
        }
    };
    let (status, err) = both(kept.clone()).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{err}");
    assert!(err.to_string().contains("exchange rate"), "{err}");
    // 16 GBP and 25 USD are 20 EUR each: 40 EUR for two kilos, 60 for three.
    set_rates(&admin, json!({ "manual": { "USD": 1.25, "GBP": 0.8 } })).await;
    let (status, m) = both(kept).await;
    assert_eq!(status, StatusCode::OK, "{m}");
    assert_eq!(m["currency"], "EUR", "{m}");
    assert_eq!(m["purchase_price"], 60.0, "{m}");
}

/// The Stats page's totals are converted from what was kept, past the
/// cent, and rounded once at the end. 5 g of a 25 EUR kilo is 0.125 EUR:
/// at 1.25 that is 0.15625 USD, so 0.16, where 0.12 EUR converted is 0.15.
/// A failed 5 g print and a 5 g quick deduct cover each total.
#[tokio::test]
async fn usage_totals_convert_before_rounding() {
    let (_, admin, _) = admin_and_member().await;
    let eur = priced(&admin, "Red", 1000.0, 25.0, "EUR").await;
    let (status, print) = call(
        &admin,
        Method::POST,
        "/prints/by-hand",
        Some(json!({ "filaments": [{ "spool_id": eur, "grams": 5 }] })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{print}");
    let (status, p) = call(
        &admin,
        Method::PUT,
        &format!("/prints/{}", print["id"].as_str().unwrap()),
        Some(json!({ "project_id": null, "outcome": "failed" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{p}");
    let (status, r) = call(
        &admin,
        Method::POST,
        &format!("/spools/{eur}/weight"),
        Some(json!({ "kind": "quick_adjust", "delta_g": -5 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{r}");
    set_rates(&admin, json!({ "manual": { "USD": 1.25 } })).await;
    let (_, usage) = call(&admin, Method::GET, "/stats/usage", None).await;
    let totals = &usage["totals"];
    // As kept, each rounded on its own: 0.12 EUR.
    assert_eq!(totals["costs"], json!({ "EUR": 0.12 }), "{totals}");
    assert_eq!(totals["failed_costs"], json!({ "EUR": 0.12 }), "{totals}");
    assert_eq!(totals["other_costs"], json!({ "EUR": 0.12 }), "{totals}");
    let home = &totals["home"];
    assert_eq!(home["failed"], json!({ "USD": 0.16 }), "{home}");
    assert_eq!(home["other"], json!({ "USD": 0.16 }), "{home}");
    // 0.25 EUR is 0.3125 USD, where 0.24 EUR converted is 0.30.
    assert_eq!(home["filament"], json!({ "USD": 0.31 }), "{home}");
    assert_eq!(home["total"], json!({ "USD": 0.31 }), "{home}");
}
