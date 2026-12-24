//! Stocktake: confirming spools are where Rollcall says, and finding the
//! ones not checked for a while.

use super::equipment::token_for;
use super::*;
use chrono::{DateTime, Duration, Utc};
use rollcall::db::q;

async fn add_spool(app: &Router, color: &str) -> String {
    let (status, s) = call(
        app,
        Method::POST,
        "/spools",
        Some(new_spool(color, "#336699", 800.0)),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{s}");
    s["id"].as_str().unwrap().to_string()
}

/// Makes a spool look added `ago` back, and checked `checked` back (or never).
async fn aged(pool: &Db, spool: &str, ago: Duration, checked: Option<Duration>) {
    let now = rollcall::db::now();
    pool.run(
        q("UPDATE spools SET created_at = $2, last_checked_at = $3 WHERE id = $1")
            .bind(spool.parse::<uuid::Uuid>().unwrap())
            .bind(now - ago)
            .bind(checked.map(|c| now - c)),
    )
    .await
    .unwrap();
}

fn time(v: &Value) -> DateTime<Utc> {
    v.as_str().unwrap().parse().unwrap()
}

async fn set_months(app: &Router, months: Value) -> (StatusCode, Value) {
    let (_, mut settings) = call(app, Method::GET, "/settings", None).await;
    settings["stocktake_flag_months"] = months;
    call(app, Method::PUT, "/settings", Some(settings)).await
}

async fn not_checked(app: &Router) -> Vec<String> {
    let (status, list) = call(app, Method::GET, "/spools?not_checked=true", None).await;
    assert_eq!(status, StatusCode::OK, "{list}");
    let mut colors: Vec<String> = list
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["color_name"].as_str().unwrap().to_string())
        .collect();
    colors.sort();
    colors
}

#[tokio::test]
async fn checking_a_spool_sets_when_it_was_checked() {
    let pool = test_db().await;
    let app = app(pool).await;
    let id = add_spool(&app, "Red").await;
    let (_, s) = call(&app, Method::GET, &format!("/spools/{id}"), None).await;
    assert!(s["last_checked_at"].is_null(), "{s}");

    let before = rollcall::db::now();
    let (status, s) = call(&app, Method::POST, &format!("/spools/{id}/checked"), None).await;
    assert_eq!(status, StatusCode::OK, "{s}");
    assert!(time(&s["last_checked_at"]) >= before, "{s}");
    // Nothing else changed: no weigh-in was logged.
    assert_eq!(s["remaining_weight_g"], 800.0, "{s}");
    let (_, events) = call(
        &app,
        Method::GET,
        &format!("/spools/{id}/weight-events"),
        None,
    )
    .await;
    assert!(
        events
            .as_array()
            .unwrap()
            .iter()
            .all(|e| e["kind"] != "weigh_in"),
        "{events}"
    );
    // An empty body works the same.
    let (status, _) = call(
        &app,
        Method::POST,
        &format!("/spools/{id}/checked"),
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn a_weight_given_with_a_check_is_a_weigh_in() {
    let pool = test_db().await;
    let app = app(pool).await;
    let id = add_spool(&app, "Red").await;
    // The scale reads 950 g; the empty spool is 250 g.
    let (status, s) = call(
        &app,
        Method::POST,
        &format!("/spools/{id}/checked"),
        Some(json!({ "gross_reading_g": 950 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{s}");
    assert_eq!(s["remaining_weight_g"], 700.0, "{s}");
    assert!(!s["last_checked_at"].is_null(), "{s}");
    let (_, events) = call(
        &app,
        Method::GET,
        &format!("/spools/{id}/weight-events"),
        None,
    )
    .await;
    assert_eq!(events[0]["kind"], "weigh_in", "{events}");
    assert_eq!(events[0]["gross_reading_g"], 950.0, "{events}");

    // What's left, typed as a net weight, is logged as a correction.
    let (status, s) = call(
        &app,
        Method::POST,
        &format!("/spools/{id}/checked"),
        Some(json!({ "remaining_g": 650 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{s}");
    assert_eq!(s["remaining_weight_g"], 650.0, "{s}");
    let (_, events) = call(
        &app,
        Method::GET,
        &format!("/spools/{id}/weight-events"),
        None,
    )
    .await;
    assert_eq!(events[0]["kind"], "correction", "{events}");

    // Not both at once.
    let (status, _) = call(
        &app,
        Method::POST,
        &format!("/spools/{id}/checked"),
        Some(json!({ "remaining_g": 650, "gross_reading_g": 900 })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn an_ordinary_weigh_in_checks_the_spool_too() {
    let pool = test_db().await;
    let app = app(pool).await;
    let id = add_spool(&app, "Red").await;
    let before = rollcall::db::now();
    let (status, change) = call(
        &app,
        Method::POST,
        &format!("/spools/{id}/weight"),
        Some(json!({ "kind": "weigh_in", "gross_reading_g": 900 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{change}");
    assert!(
        time(&change["spool"]["last_checked_at"]) >= before,
        "{change}"
    );

    // A quick deduct isn't a check: nobody had the spool in hand.
    let other = add_spool(&app, "Blue").await;
    let (status, change) = call(
        &app,
        Method::POST,
        &format!("/spools/{other}/weight"),
        Some(json!({ "kind": "correction", "delta_g": -10 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{change}");
    assert!(change["spool"]["last_checked_at"].is_null(), "{change}");
    for kind in ["quick_adjust", "print"] {
        let (status, change) = call(
            &app,
            Method::POST,
            &format!("/spools/{other}/weight"),
            Some(json!({ "kind": kind, "delta_g": -5 })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{kind}: {change}");
        assert!(
            change["spool"]["last_checked_at"].is_null(),
            "{kind}: {change}"
        );
    }
}

#[tokio::test]
async fn a_reading_from_the_scale_checks_the_spool() {
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    // 800 g left on a 250 g spool.
    let id = add_spool(&app, "Red").await;
    let before = rollcall::db::now();
    let (status, r) = call(
        &app,
        Method::POST,
        "/spools/scale",
        Some(json!({ "spool": id, "weight_g": 950 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{r}");
    assert_eq!(r["changed"], true, "{r}");
    assert_eq!(r["spool"]["remaining_weight_g"], 700.0, "{r}");
    assert!(time(&r["spool"]["last_checked_at"]) >= before, "{r}");
}

#[tokio::test]
async fn the_same_reading_again_checks_the_spool_at_most_hourly_and_changes_nothing_else() {
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    let id = add_spool(&app, "Blue").await;
    aged(&pool, &id, Duration::days(30), None).await;
    let (_, s) = call(&app, Method::GET, &format!("/spools/{id}"), None).await;
    let updated = s["updated_at"].clone();
    // 800 g left on a 250 g spool: the scale reads what Rollcall has.
    let same = || {
        call(
            &app,
            Method::POST,
            "/spools/scale",
            Some(json!({ "spool": id, "weight_g": 1050 })),
        )
    };
    let checked = || async {
        let (_, s) = call(&app, Method::GET, &format!("/spools/{id}"), None).await;
        assert_eq!(s["updated_at"], updated, "nothing about it changed: {s}");
        time(&s["last_checked_at"])
    };

    // Never checked: the spool was on the scale, so now it is.
    let before = rollcall::db::now();
    let (status, r) = same().await;
    assert_eq!(status, StatusCode::OK, "{r}");
    assert_eq!(r["changed"], false, "{r}");
    assert!(time(&r["spool"]["last_checked_at"]) >= before, "{r}");
    assert!(checked().await >= before);

    // Checked 10 minutes ago: left alone, so a spool resting on the scale
    // isn't a write every few seconds.
    aged(&pool, &id, Duration::days(30), Some(Duration::minutes(10))).await;
    let then = checked().await;
    let (_, r) = same().await;
    assert_eq!(time(&r["spool"]["last_checked_at"]), then, "{r}");
    assert_eq!(checked().await, then);

    // Checked 2 hours ago: checked again.
    aged(&pool, &id, Duration::days(30), Some(Duration::hours(2))).await;
    let before = rollcall::db::now();
    let (_, r) = same().await;
    assert!(time(&r["spool"]["last_checked_at"]) >= before, "{r}");
    assert!(checked().await >= before);

    let (_, events) = call(
        &app,
        Method::GET,
        &format!("/spools/{id}/weight-events"),
        None,
    )
    .await;
    assert_eq!(
        events.as_array().unwrap().len(),
        1,
        "only the first weight: {events}"
    );
}

#[tokio::test]
async fn a_spool_in_a_shared_location_is_checked_by_who_may_edit_it() {
    let pool = test_db().await;
    let st = state(pool.clone());
    let (alice, _) = as_user_in(st.clone(), "alice").await;
    let (bob, _) = as_user_in(st.clone(), "bob").await;
    let mut places = Vec::new();
    for name in ["Shed", "Loft"] {
        let (_, l) = call(
            &alice,
            Method::POST,
            "/locations",
            Some(json!({ "name": name, "kind": "shelf" })),
        )
        .await;
        places.push(l["id"].as_str().unwrap().to_string());
    }
    let mut spools = Vec::new();
    for (color, place) in [("Red", &places[0]), ("Blue", &places[1])] {
        let mut body = new_spool(color, "#336699", 800.0);
        body["location_id"] = json!(place);
        let (_, s) = call(&alice, Method::POST, "/spools", Some(body)).await;
        spools.push(s["id"].as_str().unwrap().to_string());
    }
    for (place, access) in [(&places[0], "edit"), (&places[1], "view")] {
        let (status, body) = call(
            &alice,
            Method::PUT,
            &format!("/locations/{place}/shares"),
            Some(json!({ "username": "bob", "access": access })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }

    // Bob lists both locations' spools, as the stocktake page does.
    for (place, spool) in places.iter().zip(&spools) {
        let (status, list) = call(
            &bob,
            Method::GET,
            &format!("/spools?location_id={place}"),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{list}");
        assert_eq!(list[0]["id"], spool.as_str(), "{list}");
    }

    // Shared to edit: he checks it, with a weight too.
    let (status, s) = call(
        &bob,
        Method::POST,
        &format!("/spools/{}/checked", spools[0]),
        Some(json!({ "gross_reading_g": 950 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{s}");
    assert!(!s["last_checked_at"].is_null(), "{s}");
    assert_eq!(s["remaining_weight_g"], 700.0, "{s}");

    // Shared to view: he sees it, but can't mark it checked, by hand or on the scale.
    let (status, body) = call(
        &bob,
        Method::POST,
        &format!("/spools/{}/checked", spools[1]),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    let (status, body) = call(
        &bob,
        Method::POST,
        "/spools/scale",
        Some(json!({ "spool": spools[1], "weight_g": 1050 })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    let (_, s) = call(&alice, Method::GET, &format!("/spools/{}", spools[1]), None).await;
    assert!(s["last_checked_at"].is_null(), "{s}");
}

#[tokio::test]
async fn the_not_checked_filter_follows_the_setting() {
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    let (_, settings) = call(&app, Method::GET, "/settings", None).await;
    assert_eq!(settings["stocktake_flag_months"], 6, "{settings}");

    let days = Duration::days;
    // Added 8 months ago, never checked: counts from when it was added.
    let never = add_spool(&app, "Never").await;
    aged(&pool, &never, days(240), None).await;
    // Added a year and a half ago, checked 4 months ago.
    let four = add_spool(&app, "Four months").await;
    aged(&pool, &four, days(540), Some(days(122))).await;
    // Checked 10 months ago.
    let ten = add_spool(&app, "Ten months").await;
    aged(&pool, &ten, days(540), Some(days(305))).await;
    // Added last week, never checked.
    let new = add_spool(&app, "New").await;
    aged(&pool, &new, days(7), None).await;

    assert_eq!(not_checked(&app).await, ["Never", "Ten months"]);

    let (status, s) = set_months(&app, json!(3)).await;
    assert_eq!(status, StatusCode::OK, "{s}");
    assert_eq!(s["stocktake_flag_months"], 3);
    assert_eq!(
        not_checked(&app).await,
        ["Four months", "Never", "Ten months"]
    );

    set_months(&app, json!(12)).await;
    assert!(not_checked(&app).await.is_empty());

    // Never: nothing is flagged.
    let (status, s) = set_months(&app, Value::Null).await;
    assert_eq!(status, StatusCode::OK, "{s}");
    assert!(s["stocktake_flag_months"].is_null(), "{s}");
    assert!(not_checked(&app).await.is_empty());

    // An update that leaves it out keeps it.
    set_months(&app, json!(6)).await;
    let (_, mut settings) = call(&app, Method::GET, "/settings", None).await;
    settings
        .as_object_mut()
        .unwrap()
        .remove("stocktake_flag_months");
    let (_, s) = call(&app, Method::PUT, "/settings", Some(settings)).await;
    assert_eq!(s["stocktake_flag_months"], 6, "{s}");

    // Checking one takes it off the list.
    call(&app, Method::POST, &format!("/spools/{ten}/checked"), None).await;
    assert_eq!(not_checked(&app).await, ["Never"]);
}

#[tokio::test]
async fn the_setting_takes_3_6_or_12_months_or_never() {
    let pool = test_db().await;
    let app = app(pool).await;
    for bad in [json!(0), json!(1), json!(5), json!(24), json!(-6)] {
        let (status, body) = set_months(&app, bad.clone()).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}: {body}");
    }
    for good in [json!(3), json!(6), json!(12), Value::Null] {
        let (status, body) = set_months(&app, good.clone()).await;
        assert_eq!(status, StatusCode::OK, "{good}: {body}");
        assert_eq!(body["stocktake_flag_months"], good);
    }
}

#[tokio::test]
async fn only_someone_who_may_change_a_spool_checks_it() {
    let pool = test_db().await;
    let st = state(pool.clone());
    let (alice, _) = as_user_in(st.clone(), "alice").await;
    let id = add_spool(&alice, "Red").await;
    let uri = format!("/spools/{id}/checked");

    // Another account's spool isn't there for them.
    let (bob, _) = as_user_in(st.clone(), "bob").await;
    let (status, _) = call(&bob, Method::POST, &uri, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // A view-only account changes nothing.
    let viewer = token_for(st.clone(), "vic", rollcall::models::Role::Viewer).await;
    let (status, body) = call(&viewer, Method::POST, &uri, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["error"]["code"], "view_only");

    let (_, s) = call(&alice, Method::GET, &format!("/spools/{id}"), None).await;
    assert!(s["last_checked_at"].is_null(), "{s}");
}

#[tokio::test]
async fn a_weight_that_would_use_the_spool_up_asks_first() {
    let pool = test_db().await;
    let app = app(pool).await;
    let id = add_spool(&app, "Red").await;
    let uri = format!("/spools/{id}/checked");
    // 240 g on the scale is less than the empty spool (250 g); 0 g left.
    for body in [
        json!({ "gross_reading_g": 240, "allow_empty": false }),
        json!({ "remaining_g": 0, "allow_empty": false }),
    ] {
        let (status, refused) = call(&app, Method::POST, &uri, Some(body.clone())).await;
        assert_eq!(status, StatusCode::CONFLICT, "{body}: {refused}");
        assert_eq!(refused["error"]["code"], "would_empty", "{refused}");
    }
    // Nothing changed, not even the check.
    let (_, s) = call(&app, Method::GET, &format!("/spools/{id}"), None).await;
    assert_eq!(s["remaining_weight_g"], 800.0, "{s}");
    assert!(s["last_checked_at"].is_null(), "{s}");

    // Said yes to: used up, and checked.
    let (status, s) = call(
        &app,
        Method::POST,
        &uri,
        Some(json!({ "remaining_g": 0, "allow_empty": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{s}");
    assert_eq!(s["status"], "empty", "{s}");
    assert!(!s["last_checked_at"].is_null(), "{s}");
}

#[tokio::test]
async fn used_up_and_archived_spools_are_never_flagged() {
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    for (color, status) in [
        ("Open", "active"),
        ("Used up", "empty"),
        ("Put away", "archived"),
    ] {
        let mut body = new_spool(color, "#336699", 800.0);
        body["status"] = json!(status);
        if status == "empty" {
            body["remaining_weight_g"] = json!(0);
        }
        let (code, s) = call(&app, Method::POST, "/spools", Some(body)).await;
        assert_eq!(code, StatusCode::CREATED, "{s}");
        aged(&pool, s["id"].as_str().unwrap(), Duration::days(400), None).await;
    }
    let (_, list) = call(
        &app,
        Method::GET,
        "/spools?not_checked=true&include_empty=true",
        None,
    )
    .await;
    let colors: Vec<&str> = list
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["color_name"].as_str().unwrap())
        .collect();
    assert_eq!(colors, ["Open"], "{list}");
}
