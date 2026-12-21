//! Looking after filament and printers: humidity, drying sessions, reorder alerts and suggestions, wear counters, tuned settings.

use super::*;

#[tokio::test]
async fn tuned_settings_per_printer() {
    let pool = test_db().await;
    let app = app(pool).await;
    let (_, spool) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Red", "#FF0000", 1000.0)),
    )
    .await;
    let fid = spool["filament_id"].as_str().unwrap().to_string();
    let (_, x1) = call(
        &app,
        Method::POST,
        "/printers",
        Some(json!({ "name": "X1C", "is_default": true })),
    )
    .await;
    let x1_id = x1["id"].as_str().unwrap().to_string();
    let uri = format!("/filaments/{fid}/tuned");

    let (status, list) = call(&app, Method::GET, &uri, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(list, json!([]));

    // One row for the printer, one for any printer.
    let (status, t) = call(
        &app,
        Method::PUT,
        &uri,
        Some(json!({
            "printer_id": x1_id, "nozzle_temp_c": 215, "flow_ratio": 0.98,
            "pressure_advance": 0.025, "notes": "  matte finish  ", "verified": true
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{t}");
    assert_eq!(t["printer_name"], "X1C");
    assert_eq!(t["flow_ratio"], 0.98);
    assert_eq!(t["notes"], "matte finish");
    let verified_at = t["verified_at"].clone();
    assert!(verified_at.is_string());
    let (_, any) = call(
        &app,
        Method::PUT,
        &uri,
        Some(json!({ "printer_id": null, "bed_temp_c": 60 })),
    )
    .await;
    assert!(any["printer_name"].is_null());
    assert!(any["verified_at"].is_null());

    // Saving again replaces the row and keeps the first verified date.
    let (_, t2) = call(
        &app,
        Method::PUT,
        &uri,
        Some(json!({ "printer_id": x1_id, "nozzle_temp_c": 220, "verified": true })),
    )
    .await;
    assert_eq!(t2["id"], t["id"]);
    assert_eq!(t2["nozzle_temp_c"], 220);
    assert!(t2["flow_ratio"].is_null());
    assert_eq!(t2["verified_at"], verified_at);
    let (_, t3) = call(
        &app,
        Method::PUT,
        &uri,
        Some(json!({ "printer_id": x1_id, "nozzle_temp_c": 220 })),
    )
    .await;
    assert!(t3["verified_at"].is_null());

    // The any-printer row is listed first.
    let (_, list) = call(&app, Method::GET, &uri, None).await;
    let list = list.as_array().unwrap();
    assert_eq!(list.len(), 2);
    assert!(list[0]["printer_id"].is_null());
    assert_eq!(list[1]["printer_id"], x1_id.as_str());

    // Bad values, an unknown printer, and an unknown filament.
    let (status, _) = call(
        &app,
        Method::PUT,
        &uri,
        Some(json!({ "printer_id": x1_id, "flow_ratio": 3 })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (status, _) = call(
        &app,
        Method::PUT,
        &uri,
        Some(json!({ "printer_id": "0193b0c4-8a7e-7c1e-9d2f-5b1a2c3d4e5f" })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "not one of your printers");
    let missing = "/filaments/0193b0c4-8a7e-7c1e-9d2f-5b1a2c3d4e5f/tuned";
    let (status, _) = call(&app, Method::GET, missing, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = call(&app, Method::PUT, missing, Some(json!({}))).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Deleting a printer removes its settings; deleting a row works once.
    let (status, _) = call(&app, Method::DELETE, &format!("/printers/{x1_id}"), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, list) = call(&app, Method::GET, &uri, None).await;
    assert_eq!(list.as_array().unwrap().len(), 1);
    let any_id = any["id"].as_str().unwrap();
    let (status, _) = call(&app, Method::DELETE, &format!("/tuned/{any_id}"), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = call(&app, Method::DELETE, &format!("/tuned/{any_id}"), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn humidity_readings() {
    let pool = test_db().await;
    let app = app(pool).await;
    let (_, spool) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Red", "#FF0000", 1000.0)),
    )
    .await;
    let uri = format!("/spools/{}/humidity", spool["id"].as_str().unwrap());

    let (status, list) = call(&app, Method::GET, &uri, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(list, json!([]));

    let (status, older) = call(
        &app,
        Method::POST,
        &uri,
        Some(
            json!({ "measured_at": "2026-11-20T12:00:00Z", "humidity_pct": 42.5,
                     "temperature_c": 21, "note": " in the dry box " }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{older}");
    assert_eq!(older["humidity_pct"], 42.5);
    assert_eq!(older["note"], "in the dry box");
    // No date means now.
    let (_, newer) = call(
        &app,
        Method::POST,
        &uri,
        Some(json!({ "humidity_pct": 18 })),
    )
    .await;
    assert!(newer["temperature_c"].is_null());

    let (_, list) = call(&app, Method::GET, &uri, None).await;
    let ids: Vec<_> = list
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["id"].clone())
        .collect();
    assert_eq!(ids, vec![newer["id"].clone(), older["id"].clone()]);

    let (status, _) = call(
        &app,
        Method::POST,
        &uri,
        Some(json!({ "humidity_pct": 120 })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let missing = "/spools/0193b0c4-8a7e-7c1e-9d2f-5b1a2c3d4e5f/humidity";
    let (status, _) = call(&app, Method::GET, missing, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = call(
        &app,
        Method::POST,
        missing,
        Some(json!({ "humidity_pct": 30 })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let del = format!("/humidity/{}", older["id"].as_str().unwrap());
    let (status, _) = call(&app, Method::DELETE, &del, None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = call(&app, Method::DELETE, &del, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Deleting the spool deletes its readings.
    let (status, _) = call(
        &app,
        Method::DELETE,
        &format!("/spools/{}", spool["id"].as_str().unwrap()),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn reorder_alerts_and_print_again() {
    let pool = test_db().await;
    let app = app(pool).await;
    // Two 1 kg spools of red in one entry.
    let mut body = new_spool("Red", "#ff0000", 0.0);
    body.as_object_mut().unwrap().remove("remaining_weight_g");
    body["initial_weight_g"] = json!(2000);
    body["spool_count"] = json!(2);
    let (_, red) = call(&app, Method::POST, "/spools", Some(body)).await;
    let id = red["id"].as_str().unwrap().to_string();
    let fid = red["filament_id"].as_str().unwrap().to_string();
    let reorder = format!("/filaments/{fid}/reorder");
    // Only the count rule here: being warned by the pace of use has its own
    // test (`reorder_suggestions_from_use`).
    let (status, _) = call(
        &app,
        Method::PUT,
        "/reorder/settings",
        Some(json!({ "days_ahead": 0 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (_, none) = call(&app, Method::GET, "/reorder", None).await;
    assert_eq!(none, json!([]));
    let (status, _) = call(
        &app,
        Method::PUT,
        &reorder,
        Some(json!({"reorder_below": 0})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    // Keep 3: two left is time to reorder.
    let (status, f) = call(
        &app,
        Method::PUT,
        &reorder,
        Some(json!({"reorder_below": 3})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{f}");
    assert_eq!(f["reorder_below"], 3);
    let (_, list) = call(&app, Method::GET, "/reorder", None).await;
    assert_eq!(list.as_array().unwrap().len(), 1, "{list}");
    assert_eq!(list[0]["filament_id"], fid.as_str());
    assert_eq!(list[0]["spools_left"], 2);
    assert_eq!(list[0]["spool_id"], id.as_str());
    // Keep 2: enough.
    call(
        &app,
        Method::PUT,
        &reorder,
        Some(json!({"reorder_below": 2})),
    )
    .await;
    let (_, list) = call(&app, Method::GET, "/reorder", None).await;
    assert_eq!(list, json!([]));
    // Using up a whole spool drops it below.
    call(
        &app,
        Method::POST,
        &format!("/spools/{id}/weight"),
        Some(json!({ "kind": "quick_adjust", "delta_g": -1000 })),
    )
    .await;
    let (_, list) = call(&app, Method::GET, "/reorder", None).await;
    assert_eq!(list[0]["spools_left"], 1, "{list}");
    // Off again.
    call(
        &app,
        Method::PUT,
        &reorder,
        Some(json!({"reorder_below": null})),
    )
    .await;
    let (_, list) = call(&app, Method::GET, "/reorder", None).await;
    assert_eq!(list, json!([]));

    // Print again takes the same filament from the same spool.
    let (_, change) = call(
        &app,
        Method::POST,
        &format!("/spools/{id}/weight"),
        Some(json!({ "kind": "print", "delta_g": -25, "print_name": "Clip" })),
    )
    .await;
    assert_eq!(change["spool"]["remaining_weight_g"], 975.0);
    let (_, prints) = call(&app, Method::GET, "/prints", None).await;
    let first = prints[0]["id"].as_str().unwrap().to_string();
    let (status, again) = call(&app, Method::POST, &format!("/prints/{first}/again"), None).await;
    assert_eq!(status, StatusCode::CREATED, "{again}");
    assert_eq!(again["name"], "Clip");
    assert_ne!(again["id"], first.as_str());
    assert_eq!(again["outcome"], "success");
    assert_eq!(again["slots"][0]["status"], "logged");
    assert_eq!(again["slots"][0]["spool_id"], id.as_str());
    assert_eq!(again["slots"][0]["grams"], 25.0);
    let (_, s) = call(&app, Method::GET, &format!("/spools/{id}"), None).await;
    assert_eq!(s["remaining_weight_g"], 950.0);
    // Again and again: each is its own print.
    let (status, _) = call(&app, Method::POST, &format!("/prints/{first}/again"), None).await;
    assert_eq!(status, StatusCode::CREATED);
    let (_, prints) = call(&app, Method::GET, "/prints", None).await;
    assert_eq!(prints.as_array().unwrap().len(), 3);
    let (_, history) = call(
        &app,
        Method::GET,
        &format!("/spools/{id}/weight-events"),
        None,
    )
    .await;
    assert_eq!(history[0]["note"], "Printed again");
}

/// A webhook channel for `events` (and running low when `low_stock`).
async fn care_channel(app: &Router, url: &str, low_stock: bool, events: Value) {
    let (status, channel) = call(
        app,
        Method::POST,
        "/notifications/channels",
        Some(json!({
            "kind": "webhook", "name": "Hook", "url": url,
            "on_low_stock": low_stock, "on_print_pending": false, "on_drying_due": false,
            "events": events
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{channel}");
}

fn care_titles(got: &Arc<std::sync::Mutex<Vec<(HeaderMap, Value)>>>) -> Vec<String> {
    got.lock()
        .unwrap()
        .iter()
        .map(|g| g.1["title"].as_str().unwrap_or_default().to_string())
        .collect()
}

#[tokio::test]
async fn reorder_suggestions_from_use() {
    use rollcall::db::q;
    let pool = test_db().await;
    let st = state(pool.clone());
    let (app, me) = as_user_in(st.clone(), "alice").await;
    let me: uuid::Uuid = me.parse().unwrap();
    let (url, got) = webhook_receiver().await;
    care_channel(&app, &url, true, json!([])).await;

    // A kilo of blue, in use for two months.
    let (_, blue) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Blue", "#0000ff", 1000.0)),
    )
    .await;
    let id = blue["id"].as_str().unwrap().to_string();
    let uid: uuid::Uuid = id.parse().unwrap();
    let fid = blue["filament_id"].as_str().unwrap().to_string();
    let ago = |days: i64| rollcall::db::now() - chrono::Duration::days(days);
    pool.run(
        q("UPDATE spools SET opened_at = $1, created_at = $1, status = 'active' WHERE id = $2")
            .bind(ago(60))
            .bind(uid),
    )
    .await
    .unwrap();
    // The default: warned two weeks ahead. Nothing was used, so nothing is said.
    let (status, outlook) = call(&app, Method::GET, "/reorder/outlook", None).await;
    assert_eq!(status, StatusCode::OK, "{outlook}");
    assert_eq!(outlook["days_ahead"], 14);
    assert_eq!(outlook["filaments"], json!([]));
    let (_, list) = call(&app, Method::GET, "/reorder", None).await;
    assert_eq!(list, json!([]));

    // 300 g went ten days ago: 10 g a day lately, 5 a day over the two
    // months it has been open, the recent month counting double.
    let weight = format!("/spools/{id}/weight");
    let (status, _) = call(
        &app,
        Method::POST,
        &weight,
        Some(json!({ "kind": "print", "delta_g": -300, "print_name": "Vase" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    pool.run(
        q("UPDATE spool_weight_events SET created_at = $1 WHERE spool_id = $2 AND kind = 'print'")
            .bind(ago(10))
            .bind(uid),
    )
    .await
    .unwrap();
    let (_, outlook) = call(&app, Method::GET, "/reorder/outlook", None).await;
    let f = &outlook["filaments"][0];
    assert_eq!(f["filament_id"], fid.as_str(), "{outlook}");
    assert_eq!(f["grams_per_day"], 8.3);
    assert_eq!(f["grams_left"], 700.0);
    assert_eq!(f["days_left"], 84);
    assert_eq!(f["skipped"], false);
    // All the PETG together reads the same with one filament of it.
    assert_eq!(outlook["materials"][0]["material_code"], "PETG");
    assert_eq!(outlook["materials"][0]["days_left"], 84);
    assert_eq!(outlook["materials"][0]["due"], false);
    // 84 days is a long way off.
    let (_, list) = call(&app, Method::GET, "/reorder", None).await;
    assert_eq!(list, json!([]));
    st.notify.scan(me).await.unwrap();
    assert_eq!(care_titles(&got), Vec::<String>::new());

    // Warned 90 days ahead, it's on the list, with the reason.
    for bad in [-1, 366] {
        let (status, _) = call(
            &app,
            Method::PUT,
            "/reorder/settings",
            Some(json!({ "days_ahead": bad })),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }
    let ahead = |days: i32| {
        let app = app.clone();
        async move {
            let (status, saved) = call(
                &app,
                Method::PUT,
                "/reorder/settings",
                Some(json!({ "days_ahead": days })),
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{saved}");
            assert_eq!(saved["days_ahead"], days);
        }
    };
    ahead(90).await;
    let (_, list) = call(&app, Method::GET, "/reorder", None).await;
    assert_eq!(list.as_array().unwrap().len(), 1, "{list}");
    assert_eq!(list[0]["filament_id"], fid.as_str());
    assert_eq!(list[0]["reasons"], json!(["days"]));
    assert_eq!(list[0]["reason"], "about 84 days left at 8.3 g a day");
    assert_eq!(list[0]["reorder_below"], Value::Null);
    assert_eq!(list[0]["spool_id"], id.as_str());
    let (_, outlook) = call(&app, Method::GET, "/reorder/outlook", None).await;
    assert_eq!(outlook["materials"][0]["due"], true);

    // Told once, through the channel that hears about running low.
    st.notify.scan(me).await.unwrap();
    st.notify.scan(me).await.unwrap();
    assert_eq!(care_titles(&got), ["Time to reorder a filament"]);
    {
        let got = got.lock().unwrap();
        assert_eq!(got[0].1["event"], "reorder");
        assert_eq!(got[0].1["items"][0]["id"], fid.as_str());
        assert_eq!(
            got[0].1["items"][0]["detail"],
            "about 84 days left at 8.3 g a day"
        );
    }
    // A little under the days it has left, it's off the list but not
    // forgotten: back on the list, it isn't told a second time.
    ahead(80).await;
    let (_, list) = call(&app, Method::GET, "/reorder", None).await;
    assert_eq!(list, json!([]));
    st.notify.scan(me).await.unwrap();
    ahead(90).await;
    st.notify.scan(me).await.unwrap();
    assert_eq!(
        care_titles(&got).len(),
        1,
        "one message for one running out"
    );

    // Keeping two of it as well gives both reasons.
    let (status, _) = call(
        &app,
        Method::PUT,
        &format!("/filaments/{fid}/reorder"),
        Some(json!({ "reorder_below": 2 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, list) = call(&app, Method::GET, "/reorder", None).await;
    assert_eq!(list[0]["reasons"], json!(["count", "days"]));
    assert_eq!(
        list[0]["reason"],
        "1 of 2 spools left, about 84 days left at 8.3 g a day"
    );
    call(
        &app,
        Method::PUT,
        &format!("/filaments/{fid}/reorder"),
        Some(json!({ "reorder_below": null })),
    )
    .await;

    // "Not this one": no longer suggested by its pace, and said so.
    let skip = format!("/reorder/skip/{fid}");
    let (status, _) = call(&app, Method::PUT, &skip, Some(json!({ "skip": true }))).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, list) = call(&app, Method::GET, "/reorder", None).await;
    assert_eq!(list, json!([]));
    let (_, outlook) = call(&app, Method::GET, "/reorder/outlook", None).await;
    assert_eq!(outlook["filaments"][0]["skipped"], true);
    let (status, _) = call(
        &app,
        Method::PUT,
        &format!("/reorder/skip/{}", uuid::Uuid::new_v4()),
        Some(json!({ "skip": true })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    // The scan forgets it, so suggested again it's told again.
    st.notify.scan(me).await.unwrap();
    call(&app, Method::PUT, &skip, Some(json!({ "skip": false }))).await;
    st.notify.scan(me).await.unwrap();
    assert_eq!(care_titles(&got).len(), 2);

    // Restocked: another kilo makes 1700 g, 204 days. Off the list, and
    // forgotten, so the next time it runs low is news again.
    let (status, _) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Blue", "#0000ff", 1000.0)),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let (_, list) = call(&app, Method::GET, "/reorder", None).await;
    assert_eq!(list, json!([]));
    st.notify.scan(me).await.unwrap();
    assert_eq!(care_titles(&got).len(), 2);

    // A print that was deleted, its filament put back, doesn't count as use.
    let (_, change) = call(
        &app,
        Method::POST,
        &weight,
        Some(json!({ "kind": "print", "delta_g": -200, "print_name": "Mistake" })),
    )
    .await;
    assert_eq!(change["spool"]["remaining_weight_g"], 500.0);
    let (_, outlook) = call(&app, Method::GET, "/reorder/outlook", None).await;
    assert_eq!(outlook["filaments"][0]["grams_per_day"], 13.9, "{outlook}");
    let (_, prints) = call(&app, Method::GET, "/prints", None).await;
    assert_eq!(prints[0]["name"], "Mistake");
    let mistake = prints[0]["id"].as_str().unwrap().to_string();
    let (status, _) = call(&app, Method::DELETE, &format!("/prints/{mistake}"), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, outlook) = call(&app, Method::GET, "/reorder/outlook", None).await;
    assert_eq!(outlook["filaments"][0]["grams_per_day"], 8.3, "{outlook}");
    assert_eq!(outlook["filaments"][0]["grams_left"], 1700.0);

    // More use quickens the pace.
    let (_, change) = call(
        &app,
        Method::POST,
        &weight,
        Some(json!({ "kind": "quick_adjust", "delta_g": -600 })),
    )
    .await;
    assert_eq!(change["spool"]["remaining_weight_g"], 100.0);
    let (_, outlook) = call(&app, Method::GET, "/reorder/outlook", None).await;
    // 900 g in the last month: 30 a day lately, 15 over the two months.
    assert_eq!(outlook["filaments"][0]["grams_per_day"], 25.0);
    assert_eq!(outlook["filaments"][0]["days_left"], 44);

    // Used up altogether, it stays on the list as used up.
    ahead(14).await;
    for s in [&id, &outlook_spool(&app, &fid, &id).await] {
        pool.run(
            q(
                "UPDATE spools SET status = 'empty', remaining_weight_g = 0, emptied_at = $2 \
               WHERE id = $1",
            )
            .bind(s.parse::<uuid::Uuid>().unwrap())
            .bind(rollcall::db::now()),
        )
        .await
        .unwrap();
    }
    let (_, list) = call(&app, Method::GET, "/reorder", None).await;
    assert_eq!(list[0]["reason"], "used up, at 25 g a day", "{list}");
    assert_eq!(list[0]["days_left"], 0);
    assert_eq!(list[0]["spools_left"], 0);

    // Turned off, only the count rule is left.
    ahead(0).await;
    let (_, list) = call(&app, Method::GET, "/reorder", None).await;
    assert_eq!(list, json!([]));
    let (_, outlook) = call(&app, Method::GET, "/reorder/outlook", None).await;
    assert_eq!(outlook["filaments"], json!([]));

    // Someone else sees none of it and can't change it.
    let (bob, _) = as_user_in(st.clone(), "bob").await;
    let (_, theirs) = call(&bob, Method::GET, "/reorder/outlook", None).await;
    assert_eq!(theirs["filaments"], json!([]));
    assert_eq!(theirs["days_ahead"], 14);
    let (status, _) = call(&bob, Method::PUT, &skip, Some(json!({ "skip": true }))).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

/// The other spool of a filament than `not`.
async fn outlook_spool(app: &Router, filament: &str, not: &str) -> String {
    let (_, all) = call(app, Method::GET, "/spools?include_empty=true", None).await;
    all.as_array()
        .unwrap()
        .iter()
        .find(|s| s["filament_id"] == filament && s["id"] != not)
        .map(|s| s["id"].as_str().unwrap().to_string())
        .expect("a second spool of the filament")
}

/// A print one of the account's printers logged `hours_ago` hours ago,
/// that ran for `hours` and took `grams` from `spool`.
async fn care_print(
    pool: &Db,
    owner: uuid::Uuid,
    printer: &str,
    spool: &str,
    hours_ago: i64,
    hours: i32,
    grams: i32,
) {
    use rollcall::db::q;
    let id = rollcall::db::new_id();
    let at = rollcall::db::now() - chrono::Duration::hours(hours_ago);
    pool.run(
        q("INSERT INTO prints \
           (id, owner_id, name, fingerprint, outcome, created_at, finished_at, printer_id, duration_s) \
           VALUES ($1, $2, 'Bracket', $3, 'success', $4, $4, $5, $6)")
        .bind(id)
        .bind(owner)
        .bind(format!("printer:test:{id}"))
        .bind(at)
        .bind(printer.parse::<uuid::Uuid>().unwrap())
        .bind(hours * 3600),
    )
    .await
    .unwrap();
    pool.run(
        q(
            "INSERT INTO print_slots (print_id, slot, grams, status, spool_id) \
           VALUES ($1, 1, $2, 'logged', $3)",
        )
        .bind(id)
        .bind(grams)
        .bind(spool.parse::<uuid::Uuid>().unwrap()),
    )
    .await
    .unwrap();
}

#[tokio::test]
async fn wear_counters_and_maintenance_due() {
    let pool = test_db().await;
    let st = state(pool.clone());
    let (app, me) = as_user_in(st.clone(), "alice").await;
    let me: uuid::Uuid = me.parse().unwrap();
    let (url, got) = webhook_receiver().await;
    care_channel(&app, &url, false, json!(["maintenance_due"])).await;

    let (_, x1) = call(
        &app,
        Method::POST,
        "/printers",
        Some(json!({ "name": "X1C" })),
    )
    .await;
    let x1 = x1["id"].as_str().unwrap().to_string();
    let (_, mk4) = call(
        &app,
        Method::POST,
        "/printers",
        Some(json!({ "name": "MK4" })),
    )
    .await;
    let mk4 = mk4["id"].as_str().unwrap().to_string();
    // Plain PETG, and a carbon-fibre one (abrasive by its material).
    let (_, plain) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Grey", "#888888", 1000.0)),
    )
    .await;
    let plain = plain["id"].as_str().unwrap().to_string();
    let mut cf = new_spool("Black", "#000000", 1000.0);
    cf["filament"]["material_code"] = json!("PETG-CF");
    let (status, cf) = call(&app, Method::POST, "/spools", Some(cf)).await;
    assert_eq!(status, StatusCode::CREATED, "{cf}");
    assert_eq!(cf["is_abrasive"], true);
    let cf = cf["id"].as_str().unwrap().to_string();

    let nozzle = |name: &str, printer: &str, installed: bool| {
        json!({
            "category": "accessory", "kind": "nozzle", "name": name,
            "printer_id": printer, "nozzle_diameter_mm": 0.4, "installed": installed
        })
    };
    let (status, brass) = call(
        &app,
        Method::POST,
        "/equipment",
        Some(nozzle("Brass 0.4", &x1, true)),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{brass}");
    let brass = brass["id"].as_str().unwrap().to_string();
    // A spare for the same printer counts nothing.
    let (_, spare) = call(
        &app,
        Method::POST,
        "/equipment",
        Some(nozzle("Hardened 0.4", &x1, false)),
    )
    .await;
    let spare = spare["id"].as_str().unwrap().to_string();
    let wear_of = |id: &str| {
        let app = app.clone();
        let id = id.to_string();
        async move {
            let (status, all) = call(&app, Method::GET, "/equipment/wear", None).await;
            assert_eq!(status, StatusCode::OK, "{all}");
            all.as_array()
                .unwrap()
                .iter()
                .find(|w| w["equipment_id"] == id.as_str())
                .cloned()
        }
    };
    let w = wear_of(&brass).await.expect("it's on a printer");
    assert!(w["installed_since"].is_string(), "{w}");
    assert_eq!(w["prints"], 0);
    assert_eq!(w["due"], false);
    assert_eq!(w["periods"].as_array().unwrap().len(), 1);
    assert_eq!(w["periods"][0]["printer_name"], "X1C");
    assert!(
        wear_of(&spare).await.is_none(),
        "never on a printer, no limit"
    );

    // Prints from before it went on don't count: it went on a day ago, as
    // far as Rollcall knows, until the date is put right.
    care_print(&pool, me, &x1, &plain, 30, 5, 100).await;
    care_print(&pool, me, &x1, &cf, 20, 3, 60).await;
    // The other printer's prints never count.
    care_print(&pool, me, &mk4, &plain, 20, 9, 500).await;
    let w = wear_of(&brass).await.unwrap();
    assert_eq!(w["prints"], 0, "{w}");
    let since = rollcall::db::now() - chrono::Duration::hours(48);
    let limits = |hours: Value, since: Value| {
        json!({
            "replace_after_hours": hours, "replace_after_g": null,
            "replace_after_abrasive_g": 50, "installed_since": since
        })
    };
    for bad in [json!(0), json!(-5)] {
        let (status, _) = call(
            &app,
            Method::PUT,
            &format!("/equipment/{brass}/wear"),
            Some(limits(bad, Value::Null)),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }
    let (status, _) = call(
        &app,
        Method::PUT,
        &format!("/equipment/{brass}/wear"),
        Some(limits(
            json!(10),
            json!(rollcall::db::now() + chrono::Duration::hours(2)),
        )),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "not in the future");
    let (status, w) = call(
        &app,
        Method::PUT,
        &format!("/equipment/{brass}/wear"),
        Some(limits(json!(10), json!(since))),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{w}");
    // Both prints on the X1C since: 8 hours, 160 g, 60 of it abrasive.
    assert_eq!(w["prints"], 2);
    assert_eq!(w["hours"], 8.0);
    assert_eq!(w["grams"], 160.0);
    assert_eq!(w["abrasive_grams"], 60.0);
    assert_eq!(w["replace_after_hours"], 10.0);
    assert_eq!(w["due"], true, "past the abrasive grams");
    assert_eq!(w["due_reason"], "60 of 50 g abrasive");
    // The spare has no stay to date.
    let (status, _) = call(
        &app,
        Method::PUT,
        &format!("/equipment/{spare}/wear"),
        Some(limits(json!(10), json!(since))),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // Told once, however often it's looked at.
    st.notify.scan(me).await.unwrap();
    st.notify.scan(me).await.unwrap();
    assert_eq!(care_titles(&got), ["An item is due for replacement"]);
    {
        let got = got.lock().unwrap();
        assert_eq!(got[0].1["event"], "maintenance_due");
        assert_eq!(got[0].1["items"][0]["kind"], "equipment");
        assert_eq!(got[0].1["items"][0]["id"], brass.as_str());
        assert_eq!(got[0].1["items"][0]["name"], "Brass 0.4");
        assert_eq!(got[0].1["items"][0]["detail"], "60 of 50 g abrasive");
    }

    // Replaced: the counters start again, and the next time is news.
    let (status, w) = call(
        &app,
        Method::POST,
        &format!("/equipment/{brass}/wear/reset"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{w}");
    assert_eq!(w["prints"], 0);
    assert_eq!(w["due"], false);
    assert!(w["reset_at"].is_string());
    st.notify.scan(me).await.unwrap();
    assert_eq!(care_titles(&got).len(), 1);

    // Swapped: the brass one comes off and the hardened one goes on. A
    // print after that counts for the hardened one only.
    let (status, _) = call(
        &app,
        Method::PUT,
        &format!("/equipment/{brass}"),
        Some(nozzle("Brass 0.4", &x1, false)),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = call(
        &app,
        Method::PUT,
        &format!("/equipment/{spare}"),
        Some(nozzle("Hardened 0.4", &x1, true)),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    care_print(&pool, me, &x1, &cf, 0, 2, 80).await;
    let old = wear_of(&brass).await.unwrap();
    assert_eq!(old["prints"], 0, "{old}");
    assert_eq!(old["installed_since"], Value::Null);
    assert!(old["periods"][0]["removed_at"].is_string());
    let new = wear_of(&spare).await.unwrap();
    assert_eq!(new["prints"], 1, "{new}");
    assert_eq!(new["hours"], 2.0);
    assert_eq!(new["abrasive_grams"], 80.0);
    // Saving it again as it is doesn't start a new stay.
    call(
        &app,
        Method::PUT,
        &format!("/equipment/{spare}"),
        Some(nozzle("Hardened 0.4 HF", &x1, true)),
    )
    .await;
    let new = wear_of(&spare).await.unwrap();
    assert_eq!(new["periods"].as_array().unwrap().len(), 1);
    assert_eq!(new["prints"], 1);
    // Moved to the other printer: a second stay, the first one closed.
    call(
        &app,
        Method::PUT,
        &format!("/equipment/{spare}"),
        Some(nozzle("Hardened 0.4 HF", &mk4, true)),
    )
    .await;
    let new = wear_of(&spare).await.unwrap();
    assert_eq!(new["periods"].as_array().unwrap().len(), 2, "{new}");
    assert_eq!(new["periods"][1]["printer_name"], "MK4");
    assert_eq!(new["prints"], 1, "what it did on the X1C stays counted");

    // Someone else's item isn't there to set.
    let (bob, _) = as_user_in(st.clone(), "bob").await;
    let (status, _) = call(
        &bob,
        Method::POST,
        &format!("/equipment/{brass}/wear/reset"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (_, theirs) = call(&bob, Method::GET, "/equipment/wear", None).await;
    assert_eq!(theirs, json!([]));
}

#[tokio::test]
async fn humidity_for_a_location() {
    use rollcall::db::q;
    let pool = test_db().await;
    let st = state(pool.clone());
    let (app, me) = as_user_in(st.clone(), "alice").await;
    let me: uuid::Uuid = me.parse().unwrap();
    let (url, got) = webhook_receiver().await;
    care_channel(&app, &url, false, json!(["humidity_high"])).await;

    // An AMS with a slot in it, and a spool in the slot.
    let (status, ams) = call(
        &app,
        Method::POST,
        "/locations",
        Some(json!({ "name": "AMS", "kind": "dry_box" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{ams}");
    let ams = ams["id"].as_str().unwrap().to_string();
    let (_, slot) = call(
        &app,
        Method::POST,
        "/locations",
        Some(json!({ "name": "Slot 1", "kind": "ams_slot", "parent_id": ams })),
    )
    .await;
    let slot = slot["id"].as_str().unwrap().to_string();
    let (_, shelf) = call(
        &app,
        Method::POST,
        "/locations",
        Some(json!({ "name": "Shelf", "kind": "shelf" })),
    )
    .await;
    let shelf = shelf["id"].as_str().unwrap().to_string();
    let mut body = new_spool("Blue", "#0000ff", 900.0);
    body["location_id"] = json!(slot);
    let (status, spool) = call(&app, Method::POST, "/spools", Some(body)).await;
    assert_eq!(status, StatusCode::CREATED, "{spool}");
    let sid = spool["id"].as_str().unwrap().to_string();

    let (_, none) = call(&app, Method::GET, "/locations/humidity", None).await;
    assert_eq!(none, json!([]));
    // A reading for the AMS.
    let (status, bad) = call(
        &app,
        Method::POST,
        &format!("/locations/{ams}/humidity"),
        Some(json!({ "humidity_pct": 120 })),
    )
    .await;
    assert!(
        status.is_client_error() || status.is_server_error(),
        "{bad}"
    );
    let reading = |location: &str, pct: f64| {
        let app = app.clone();
        let uri = format!("/locations/{location}/humidity");
        async move {
            let (status, r) = call(
                &app,
                Method::POST,
                &uri,
                Some(json!({ "humidity_pct": pct, "temperature_c": 22.5 })),
            )
            .await;
            assert_eq!(status, StatusCode::CREATED, "{r}");
            // Readings are told apart by their time.
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            r
        }
    };
    let first = reading(&ams, 18.0).await;
    assert_eq!(first["location_id"], ams.as_str());
    assert_eq!(first["location_name"], "AMS");
    assert_eq!(first["spool_id"], Value::Null);
    reading(&ams, 21.0).await;

    // It shows for the location, with its trend, oldest first.
    let (_, places) = call(&app, Method::GET, "/locations/humidity", None).await;
    assert_eq!(places.as_array().unwrap().len(), 1, "{places}");
    assert_eq!(places[0]["location_id"], ams.as_str());
    assert_eq!(places[0]["humidity_pct"], 21.0);
    assert_eq!(places[0]["temperature_c"], 22.5);
    assert_eq!(places[0]["trend"], json!([18.0, 21.0]));
    let (_, own) = call(
        &app,
        Method::GET,
        &format!("/locations/{ams}/humidity"),
        None,
    )
    .await;
    assert_eq!(own.as_array().unwrap().len(), 2);
    assert_eq!(own[0]["humidity_pct"], 21.0, "newest first");

    // And for the spool in the slot inside it, next to the spool's own.
    let (_, own_reading) = call(
        &app,
        Method::POST,
        &format!("/spools/{sid}/humidity"),
        Some(json!({ "humidity_pct": 30 })),
    )
    .await;
    assert_eq!(own_reading["spool_id"], sid.as_str());
    assert_eq!(own_reading["location_id"], Value::Null);
    let (_, seen) = call(&app, Method::GET, &format!("/spools/{sid}/humidity"), None).await;
    let pcts: Vec<f64> = seen
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["humidity_pct"].as_f64().unwrap())
        .collect();
    assert_eq!(pcts, [30.0, 21.0, 18.0], "{seen}");
    assert_eq!(seen[1]["location_name"], "AMS");
    // A reading for the slot itself is nearer than the AMS's.
    reading(&slot, 25.0).await;
    let (_, seen) = call(&app, Method::GET, &format!("/spools/{sid}/humidity"), None).await;
    let from: Vec<&str> = seen
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|r| r["location_name"].as_str())
        .collect();
    assert_eq!(from, ["Slot 1"], "{seen}");

    // Over the limit, the place is told once, with what's kept in it.
    let (_, settings) = call(&app, Method::GET, "/settings", None).await;
    let mut wanted = settings.clone();
    wanted["humidity_alert_pct"] = json!(40);
    let (status, _) = call(&app, Method::PUT, "/settings", Some(wanted)).await;
    assert_eq!(status, StatusCode::OK);
    st.notify.scan(me).await.unwrap();
    assert_eq!(care_titles(&got), Vec::<String>::new());
    // The shelf is humid too, but nothing is kept there.
    reading(&shelf, 70.0).await;
    reading(&ams, 55.0).await;
    st.notify.scan(me).await.unwrap();
    assert_eq!(
        care_titles(&got),
        Vec::<String>::new(),
        "the slot's own reading is the newer word on the spool"
    );
    reading(&slot, 52.0).await;
    st.notify.scan(me).await.unwrap();
    st.notify.scan(me).await.unwrap();
    assert_eq!(care_titles(&got), ["Humidity is high in a location"]);
    {
        let got = got.lock().unwrap();
        assert_eq!(got[0].1["items"][0]["kind"], "location");
        assert_eq!(got[0].1["items"][0]["id"], slot.as_str());
        assert_eq!(got[0].1["items"][0]["name"], "Slot 1");
        assert_eq!(got[0].1["items"][0]["detail"], "52%, with 1 spool");
        assert_eq!(
            got[0].1["url"],
            format!("http://rollcall.test/?location_id={slot}")
        );
    }
    // Wavering just under the limit is the same message; well under clears it.
    reading(&slot, 38.0).await;
    st.notify.scan(me).await.unwrap();
    reading(&slot, 41.0).await;
    st.notify.scan(me).await.unwrap();
    assert_eq!(care_titles(&got).len(), 1);
    reading(&slot, 20.0).await;
    st.notify.scan(me).await.unwrap();
    reading(&slot, 60.0).await;
    st.notify.scan(me).await.unwrap();
    assert_eq!(care_titles(&got).len(), 2);

    // A spool loaded in a printer isn't kept at its location, so the slot
    // has nothing to tell about; the spool's own reading (an AMS's) names
    // the printer slot it's in.
    let (_, printer) = call(
        &app,
        Method::POST,
        "/printers",
        Some(json!({ "name": "P3C" })),
    )
    .await;
    let printer_id = printer["id"].as_str().unwrap().to_string();
    let loaded = put_in_printer(&app, &printer_id, 1, &sid).await;
    reading(&slot, 20.0).await;
    st.notify.scan(me).await.unwrap();
    reading(&slot, 60.0).await;
    st.notify.scan(me).await.unwrap();
    assert_eq!(care_titles(&got).len(), 2, "{:?}", care_titles(&got));
    let (status, _) = call(
        &app,
        Method::POST,
        &format!("/spools/{loaded}/humidity"),
        Some(json!({ "humidity_pct": 70 })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    st.notify.scan(me).await.unwrap();
    {
        let got = got.lock().unwrap();
        let last = &got.last().unwrap().1["items"][0];
        assert_eq!(last["kind"], "spool", "{last}");
        assert_eq!(last["detail"], "70% in P3C slot 2", "{last}");
    }
    // Its own list leaves the slot's readings out while it's loaded.
    let (_, seen) = call(
        &app,
        Method::GET,
        &format!("/spools/{loaded}/humidity"),
        None,
    )
    .await;
    let pcts: Vec<f64> = seen
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["humidity_pct"].as_f64().unwrap())
        .collect();
    assert_eq!(pcts, [70.0, 30.0], "{seen}");
    // And so does the count of them all.
    let req = Request::builder()
        .method(Method::GET)
        .uri(format!("/spools/{loaded}/humidity?limit=1"))
        .body(Body::empty())
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.headers()["x-total-count"], "2");

    // A sensor on the AMS's topic writes one reading for the place, not
    // one for each spool in it.
    let before: i64 = pool
        .scalar(q("SELECT count(*) FROM humidity_readings"))
        .await
        .unwrap();
    let (status, input) = call(
        &app,
        Method::POST,
        "/mqtt-inputs",
        Some(json!({ "topic": "zigbee2mqtt/ams", "kind": "humidity", "location_id": shelf })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{input}");
    let inputs = rollcall::repo::mqtt_inputs::all(&pool).await.unwrap();
    let mut kept = rollcall::notify::ingest::Kept::default();
    let (said, changed) =
        rollcall::notify::ingest::take(&pool, &mut kept, &inputs[0], br#"{"humidity":33.3}"#).await;
    assert_eq!(said, "33.3%");
    assert_eq!(changed, Some(me));
    let after: i64 = pool
        .scalar(q("SELECT count(*) FROM humidity_readings"))
        .await
        .unwrap();
    assert_eq!(after, before + 1);
    let (_, places) = call(&app, Method::GET, "/locations/humidity", None).await;
    let shelf_now = places
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["location_id"] == shelf.as_str())
        .unwrap();
    assert_eq!(shelf_now["humidity_pct"], 33.3);

    // A reading is deleted like a spool's; someone else can't see or add any.
    let (bob, _) = as_user_in(st.clone(), "bob").await;
    let id = first["id"].as_str().unwrap();
    let (status, _) = call(&bob, Method::DELETE, &format!("/humidity/{id}"), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = call(
        &bob,
        Method::GET,
        &format!("/locations/{ams}/humidity"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = call(
        &bob,
        Method::POST,
        &format!("/locations/{ams}/humidity"),
        Some(json!({ "humidity_pct": 10 })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (_, theirs) = call(&bob, Method::GET, "/locations/humidity", None).await;
    assert_eq!(theirs, json!([]));
    let (status, _) = call(&app, Method::DELETE, &format!("/humidity/{id}"), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, own) = call(
        &app,
        Method::GET,
        &format!("/locations/{ams}/humidity"),
        None,
    )
    .await;
    assert_eq!(own.as_array().unwrap().len(), 2);
    // Deleting the location takes its readings with it.
    let (status, _) = call(&app, Method::DELETE, &format!("/locations/{shelf}"), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, places) = call(&app, Method::GET, "/locations/humidity", None).await;
    assert!(
        places
            .as_array()
            .unwrap()
            .iter()
            .all(|p| p["location_id"] != shelf.as_str())
    );
}

#[tokio::test]
async fn drying_sessions() {
    use rollcall::db::q;
    let pool = test_db().await;
    let st = state(pool.clone());
    let (app, me) = as_user_in(st.clone(), "alice").await;
    let me: uuid::Uuid = me.parse().unwrap();
    let (url, got) = webhook_receiver().await;
    care_channel(&app, &url, false, json!(["drying_finished"])).await;
    // The channel has been there a while: what happened before there was
    // anywhere to tell it isn't told.
    pool.run(
        q("UPDATE notification_channels SET created_at = $1")
            .bind(rollcall::db::now() - chrono::Duration::hours(1)),
    )
    .await
    .unwrap();

    // An open spool, and a sealed entry of two.
    let (_, open) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Green", "#00ff00", 800.0)),
    )
    .await;
    let open_id = open["id"].as_str().unwrap().to_string();
    pool.run(
        q("UPDATE spools SET status = 'active' WHERE id = $1")
            .bind(open_id.parse::<uuid::Uuid>().unwrap()),
    )
    .await
    .unwrap();
    let mut two = new_spool("Red", "#ff0000", 0.0);
    two.as_object_mut().unwrap().remove("remaining_weight_g");
    two["initial_weight_g"] = json!(2000);
    two["spool_count"] = json!(2);
    let (_, two) = call(&app, Method::POST, "/spools", Some(two)).await;
    let two_id = two["id"].as_str().unwrap().to_string();
    let (status, dryer) = call(
        &app,
        Method::POST,
        "/dryers",
        Some(json!({ "name": "Sunlu S4", "slots": 4 })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{dryer}");
    let dryer = dryer["id"].as_str().unwrap().to_string();

    // What the filament says: PETG dries at 65°C for 8 hours.
    let (status, d) = call(
        &app,
        Method::GET,
        &format!("/spools/{open_id}/drying"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{d}");
    assert_eq!(d["sessions"], json!([]));
    assert_eq!(d["suggested"]["temperature_c"], 65);
    assert_eq!(d["suggested"]["planned_min"], 480);

    // Checked before anything changes.
    for (bad, why) in [
        (json!({ "spool_ids": [] }), "no spools"),
        (
            json!({ "spool_ids": [open_id], "temperature_c": 300 }),
            "too hot",
        ),
        (
            json!({ "spool_ids": [open_id], "planned_min": 0 }),
            "no time",
        ),
    ] {
        let (status, body) = call(&app, Method::POST, "/spools/drying", Some(bad)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{why}: {body}");
    }
    let (status, _) = call(
        &app,
        Method::POST,
        "/spools/drying",
        Some(json!({ "spool_ids": [open_id], "dryer_id": uuid::Uuid::new_v4() })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Both go in for four hours at 55°C.
    let (status, sessions) = call(
        &app,
        Method::POST,
        "/spools/drying",
        Some(json!({
            "spool_ids": [open_id, two_id, open_id], "temperature_c": 55, "planned_min": 240,
            "dryer_id": dryer, "note": "  after the rain  "
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{sessions}");
    let sessions = sessions.as_array().unwrap().clone();
    assert_eq!(sessions.len(), 2, "each spool once");
    assert_eq!(sessions[0]["spool_id"], open_id.as_str());
    assert_eq!(sessions[0]["batch_id"], sessions[1]["batch_id"]);
    assert_eq!(sessions[0]["dryer_name"], "Sunlu S4");
    assert_eq!(sessions[0]["temperature_c"], 55);
    assert_eq!(sessions[0]["planned_min"], 240);
    assert_eq!(sessions[0]["note"], "after the rain");
    assert!(sessions[0]["ends_at"].is_string());
    assert_eq!(sessions[0]["ended_at"], Value::Null);
    assert!(
        sessions[0]["spool_name"]
            .as_str()
            .unwrap()
            .contains("Green")
    );
    // One of the sealed two was taken out to dry; the other stays sealed.
    let dried_red = sessions[1]["spool_id"].as_str().unwrap().to_string();
    assert_ne!(dried_red, two_id);
    let (_, rest) = call(&app, Method::GET, &format!("/spools/{two_id}"), None).await;
    assert_eq!(rest["status"], "sealed");
    assert_eq!(rest["spool_count"], 1);
    for id in [&open_id, &dried_red] {
        let (_, s) = call(&app, Method::GET, &format!("/spools/{id}"), None).await;
        assert_eq!(s["status"], "drying", "{s}");
    }
    let (_, running) = call(&app, Method::GET, "/spools/drying", None).await;
    assert_eq!(running.as_array().unwrap().len(), 2);
    // Already drying: not twice.
    let (status, twice) = call(
        &app,
        Method::POST,
        "/spools/drying",
        Some(json!({ "spool_ids": [open_id] })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{twice}");
    let green = sessions[0]["id"].as_str().unwrap().to_string();
    let red = sessions[1]["id"].as_str().unwrap().to_string();
    let (status, _) = call(
        &app,
        Method::DELETE,
        &format!("/spools/drying/{green}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "it's still drying");

    // Taken out by hand: back in use, dried now, and kept as history.
    let (status, ended) = call(
        &app,
        Method::POST,
        &format!("/spools/drying/{green}/end"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{ended}");
    assert_eq!(ended["ended_by"], "hand");
    assert!(ended["ended_at"].is_string());
    let (_, s) = call(&app, Method::GET, &format!("/spools/{open_id}"), None).await;
    assert_eq!(s["status"], "active");
    assert!(s["last_dried_at"].is_string(), "{s}");
    assert_eq!(s["needs_drying"], false);
    // Ending it again changes nothing.
    let (status, again) = call(
        &app,
        Method::POST,
        &format!("/spools/drying/{green}/end"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(again["ended_at"], ended["ended_at"]);
    let (_, d) = call(
        &app,
        Method::GET,
        &format!("/spools/{open_id}/drying"),
        None,
    )
    .await;
    assert_eq!(d["sessions"].as_array().unwrap().len(), 1);
    assert_eq!(d["sessions"][0]["ended_by"], "hand");

    // The other one's four hours run out: it ends by itself at the moment
    // they were up, and that is told once.
    st.notify.scan(me).await.unwrap();
    assert_eq!(care_titles(&got), Vec::<String>::new());
    assert!(
        rollcall::repo::drying::finish_due(&pool)
            .await
            .unwrap()
            .is_empty()
    );
    let started = rollcall::db::now() - chrono::Duration::minutes(250);
    pool.run(
        q("UPDATE drying_sessions SET started_at = $1 WHERE id = $2")
            .bind(started)
            .bind(red.parse::<uuid::Uuid>().unwrap()),
    )
    .await
    .unwrap();
    let done = rollcall::repo::drying::finish_due(&pool).await.unwrap();
    assert_eq!(done.len(), 1);
    assert_eq!(done[0].0.ended_by.as_deref(), Some("timer"));
    let up = started + chrono::Duration::minutes(240);
    assert_eq!(
        done[0].0.ended_at.unwrap().timestamp(),
        up.timestamp(),
        "at the moment the time was up, not when it was noticed"
    );
    let (_, s) = call(&app, Method::GET, &format!("/spools/{dried_red}"), None).await;
    assert_eq!(s["status"], "active");
    let dried: chrono::DateTime<chrono::Utc> =
        s["last_dried_at"].as_str().unwrap().parse().unwrap();
    assert_eq!(dried.timestamp(), up.timestamp());
    assert!(
        rollcall::repo::drying::finish_due(&pool)
            .await
            .unwrap()
            .is_empty()
    );
    st.notify.scan(me).await.unwrap();
    st.notify.scan(me).await.unwrap();
    assert_eq!(care_titles(&got), ["A spool has finished drying"]);
    {
        let got = got.lock().unwrap();
        assert_eq!(got[0].1["items"][0]["id"], dried_red.as_str());
        assert_eq!(got[0].1["items"][0]["detail"], "4 h at 55°C are up");
        assert_eq!(
            got[0].1["url"],
            format!("http://rollcall.test/spools/{dried_red}")
        );
    }
    let (_, running) = call(&app, Method::GET, "/spools/drying", None).await;
    assert_eq!(running, json!([]));

    // Left out, the filament's own time and temperature are used. Set to
    // another status by hand, the session is over.
    let (status, sessions) = call(
        &app,
        Method::POST,
        "/spools/drying",
        Some(json!({ "spool_ids": [open_id] })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{sessions}");
    assert_eq!(sessions[0]["temperature_c"], 65);
    assert_eq!(sessions[0]["planned_min"], 480);
    let (_, s) = call(&app, Method::GET, &format!("/spools/{open_id}"), None).await;
    let mut update = s.clone();
    update["status"] = json!("active");
    let (status, s) = call(
        &app,
        Method::PUT,
        &format!("/spools/{open_id}"),
        Some(update),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{s}");
    let (_, d) = call(
        &app,
        Method::GET,
        &format!("/spools/{open_id}/drying"),
        None,
    )
    .await;
    assert_eq!(d["sessions"].as_array().unwrap().len(), 2);
    assert_eq!(d["sessions"][0]["ended_by"], "other", "{d}");
    // A finished session can be taken out of the history.
    let (status, _) = call(
        &app,
        Method::DELETE,
        &format!("/spools/drying/{green}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, d) = call(
        &app,
        Method::GET,
        &format!("/spools/{open_id}/drying"),
        None,
    )
    .await;
    assert_eq!(d["sessions"].as_array().unwrap().len(), 1);

    // A used-up spool isn't dried, and someone else's isn't theirs to dry.
    pool.run(
        q(
            "UPDATE spools SET status = 'empty', remaining_weight_g = 0, emptied_at = $2 \
           WHERE id = $1",
        )
        .bind(open_id.parse::<uuid::Uuid>().unwrap())
        .bind(rollcall::db::now()),
    )
    .await
    .unwrap();
    let (status, _) = call(
        &app,
        Method::POST,
        "/spools/drying",
        Some(json!({ "spool_ids": [open_id] })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (bob, _) = as_user_in(st.clone(), "bob").await;
    let (status, _) = call(
        &bob,
        Method::POST,
        "/spools/drying",
        Some(json!({ "spool_ids": [dried_red] })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = call(
        &bob,
        Method::GET,
        &format!("/spools/{dried_red}/drying"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = call(
        &bob,
        Method::POST,
        &format!("/spools/drying/{red}/end"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn tuned_settings_per_nozzle_size() {
    let pool = test_db().await;
    let app = app(pool).await;
    let (_, spool) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Red", "#FF0000", 1000.0)),
    )
    .await;
    let fid = spool["filament_id"].as_str().unwrap().to_string();
    let (_, x1) = call(
        &app,
        Method::POST,
        "/printers",
        Some(json!({ "name": "X1C" })),
    )
    .await;
    let x1 = x1["id"].as_str().unwrap().to_string();
    let tuned = format!("/filaments/{fid}/tuned");
    let save = |body: Value| {
        let app = app.clone();
        let tuned = tuned.clone();
        async move { call(&app, Method::PUT, &tuned, Some(body)).await }
    };

    // For any nozzle, as before, when no size is given.
    let (status, any) = save(json!({ "printer_id": x1, "nozzle_temp_c": 240 })).await;
    assert_eq!(status, StatusCode::OK, "{any}");
    assert_eq!(any["nozzle_diameter_mm"], Value::Null);
    // The same printer with a 0.6 nozzle is another row.
    let (status, wide) = save(json!({
        "printer_id": x1, "nozzle_diameter_mm": 0.6, "nozzle_temp_c": 250,
        "max_volumetric_speed_mm3_s": 18
    }))
    .await;
    assert_eq!(status, StatusCode::OK, "{wide}");
    assert_eq!(wide["nozzle_diameter_mm"], 0.6);
    assert_ne!(wide["id"], any["id"]);
    // Saved again (0.60 is the same size) it's replaced, not added.
    let (status, again) = save(json!({
        "printer_id": x1, "nozzle_diameter_mm": 0.60, "nozzle_temp_c": 255
    }))
    .await;
    assert_eq!(status, StatusCode::OK, "{again}");
    assert_eq!(again["id"], wide["id"]);
    assert_eq!(again["nozzle_temp_c"], 255);
    assert_eq!(again["max_volumetric_speed_mm3_s"], Value::Null);
    // A size for any printer, too.
    let (status, fine) = save(json!({
        "printer_id": null, "nozzle_diameter_mm": 0.2, "print_speed_mm_s": 60
    }))
    .await;
    assert_eq!(status, StatusCode::OK, "{fine}");
    let (status, _) = save(json!({ "printer_id": x1, "nozzle_diameter_mm": 0.25 })).await;
    assert_eq!(status, StatusCode::OK);

    // Any printer first; for a printer, any size first, then by size.
    let (_, list) = call(&app, Method::GET, &tuned, None).await;
    let keys: Vec<(bool, Option<f64>)> = list
        .as_array()
        .unwrap()
        .iter()
        .map(|t| (t["printer_id"].is_null(), t["nozzle_diameter_mm"].as_f64()))
        .collect();
    assert_eq!(
        keys,
        [
            (true, Some(0.2)),
            (false, None),
            (false, Some(0.25)),
            (false, Some(0.6))
        ],
        "{list}"
    );
    // The any-nozzle row is still found and replaced by a save without a size.
    let (_, any2) = save(json!({ "printer_id": x1, "nozzle_temp_c": 245 })).await;
    assert_eq!(any2["id"], any["id"]);
    let (_, list) = call(&app, Method::GET, &tuned, None).await;
    assert_eq!(list.as_array().unwrap().len(), 4);

    for bad in [0.0, -0.4, 12.0] {
        let (status, body) = save(json!({ "printer_id": x1, "nozzle_diameter_mm": bad })).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}: {body}");
    }
}

/// What this task added comes back from a backup: a location's reading
/// (which has no spool), a drying session, an item's stays on a printer
/// and its limits, the days ahead, a skipped filament, a nozzle size.
#[tokio::test]
async fn care_records_are_backed_up() {
    let pool = test_db().await;
    let st = state(pool.clone());
    let uploads = st.uploads.clone();
    let backups = st.backups.clone();
    let (app, _) = as_user_in(st.clone(), "alice").await;

    let (_, place) = call(
        &app,
        Method::POST,
        "/locations",
        Some(json!({ "name": "Dry box", "kind": "dry_box" })),
    )
    .await;
    let place = place["id"].as_str().unwrap().to_string();
    call(
        &app,
        Method::POST,
        &format!("/locations/{place}/humidity"),
        Some(json!({ "humidity_pct": 19.5 })),
    )
    .await;
    let (_, spool) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Green", "#00ff00", 800.0)),
    )
    .await;
    let sid = spool["id"].as_str().unwrap().to_string();
    let fid = spool["filament_id"].as_str().unwrap().to_string();
    let (status, _) = call(
        &app,
        Method::POST,
        "/spools/drying",
        Some(json!({ "spool_ids": [sid], "planned_min": 90, "temperature_c": 50 })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let (_, x1) = call(
        &app,
        Method::POST,
        "/printers",
        Some(json!({ "name": "X1C" })),
    )
    .await;
    let x1 = x1["id"].as_str().unwrap().to_string();
    let (_, nozzle) = call(
        &app,
        Method::POST,
        "/equipment",
        Some(json!({
            "category": "accessory", "kind": "nozzle", "name": "Brass 0.4",
            "printer_id": x1, "installed": true
        })),
    )
    .await;
    let nozzle = nozzle["id"].as_str().unwrap().to_string();
    call(
        &app,
        Method::PUT,
        &format!("/equipment/{nozzle}/wear"),
        Some(json!({
            "replace_after_hours": 300, "replace_after_g": null, "replace_after_abrasive_g": 500
        })),
    )
    .await;
    call(
        &app,
        Method::PUT,
        "/reorder/settings",
        Some(json!({ "days_ahead": 21 })),
    )
    .await;
    call(
        &app,
        Method::PUT,
        &format!("/reorder/skip/{fid}"),
        Some(json!({ "skip": true })),
    )
    .await;
    call(
        &app,
        Method::PUT,
        &format!("/filaments/{fid}/tuned"),
        Some(json!({ "printer_id": x1, "nozzle_diameter_mm": 0.6, "nozzle_temp_c": 250 })),
    )
    .await;

    let made = rollcall::backup::create(&pool, &uploads, &backups)
        .await
        .unwrap();
    // Everything goes, then comes back from the file.
    call(&app, Method::DELETE, &format!("/locations/{place}"), None).await;
    call(&app, Method::DELETE, &format!("/spools/{sid}"), None).await;
    call(&app, Method::DELETE, &format!("/equipment/{nozzle}"), None).await;
    rollcall::backup::restore(&pool, &uploads, &backups.join(&made.name))
        .await
        .unwrap();

    let (_, places) = call(&app, Method::GET, "/locations/humidity", None).await;
    assert_eq!(places[0]["location_id"], place.as_str(), "{places}");
    assert_eq!(places[0]["humidity_pct"], 19.5);
    let (_, d) = call(&app, Method::GET, &format!("/spools/{sid}/drying"), None).await;
    assert_eq!(d["sessions"][0]["planned_min"], 90, "{d}");
    assert_eq!(d["sessions"][0]["temperature_c"], 50);
    let (_, wear) = call(&app, Method::GET, "/equipment/wear", None).await;
    assert_eq!(wear[0]["equipment_id"], nozzle.as_str(), "{wear}");
    assert_eq!(wear[0]["replace_after_hours"], 300.0);
    assert_eq!(wear[0]["replace_after_abrasive_g"], 500.0);
    assert_eq!(wear[0]["periods"].as_array().unwrap().len(), 1);
    let (_, outlook) = call(&app, Method::GET, "/reorder/outlook", None).await;
    assert_eq!(outlook["days_ahead"], 21);
    let skipped: i64 = pool
        .scalar(rollcall::db::q("SELECT count(*) FROM reorder_skips"))
        .await
        .unwrap();
    assert_eq!(skipped, 1);
    let (_, tuned) = call(&app, Method::GET, &format!("/filaments/{fid}/tuned"), None).await;
    assert_eq!(tuned[0]["nozzle_diameter_mm"], 0.6);
}
