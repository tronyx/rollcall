//! Notifications: channels and their events, signed webhooks, and the Home Assistant (MQTT) link.

use super::*;

#[tokio::test]
async fn notifications_tell_once() {
    let pool = test_db().await;
    let st = state(pool.clone());
    let (app, me) = as_user_in(st.clone(), "alice").await;
    let me: uuid::Uuid = me.parse().unwrap();
    let (url, got) = webhook_receiver().await;

    // Checking it.
    let (status, bad) = call(
        &app,
        Method::POST,
        "/notifications/channels",
        Some(json!({ "kind": "ntfy", "name": "Phone", "url": "not a url" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}");
    let (status, _) = call(
        &app,
        Method::POST,
        "/notifications/channels",
        Some(json!({ "kind": "home_assistant", "name": "HA", "url": "http://ha.local:8123", "target": "mobile_app_x" })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "Home Assistant needs a token"
    );

    let (status, channel) = call(
        &app,
        Method::POST,
        "/notifications/channels",
        Some(json!({
            "kind": "webhook", "name": "Hook", "url": url, "token": "s3cret",
            "on_drying_due": false
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{channel}");
    assert_eq!(channel["token_set"], true);
    assert!(channel.get("token").is_none());
    let cid = channel["id"].as_str().unwrap().to_string();

    // A test message, with the token.
    let (status, tested) = call(
        &app,
        Method::POST,
        &format!("/notifications/channels/{cid}/test"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{tested}");
    assert!(tested["last_sent_at"].is_string());
    {
        let got = got.lock().unwrap();
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].0["authorization"], "Bearer s3cret");
        assert_eq!(got[0].1["event"], "test");
    }

    // A low spool is told once.
    let (_, spool) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Green", "#00ff00", 120.0)),
    )
    .await;
    let sid = spool["id"].as_str().unwrap().to_string();
    st.notify.scan(me).await.unwrap();
    st.notify.scan(me).await.unwrap();
    {
        let got = got.lock().unwrap();
        assert_eq!(
            got.len(),
            2,
            "{:?}",
            got.iter().map(|g| &g.1).collect::<Vec<_>>()
        );
        assert_eq!(got[1].1["event"], "low_stock");
        assert_eq!(got[1].1["title"], "A spool is running low");
        assert_eq!(got[1].1["items"][0]["id"], sid.as_str());
        assert_eq!(
            got[1].1["url"],
            format!("http://rollcall.test/spools/{sid}")
        );
    }
    // Topped up, then low again: told again.
    let weight = format!("/spools/{sid}/weight");
    call(
        &app,
        Method::POST,
        &weight,
        Some(json!({ "kind": "correction", "delta_g": 500 })),
    )
    .await;
    st.notify.scan(me).await.unwrap();
    call(
        &app,
        Method::POST,
        &weight,
        Some(json!({ "kind": "correction", "delta_g": -500 })),
    )
    .await;
    st.notify.scan(me).await.unwrap();
    assert_eq!(got.lock().unwrap().len(), 3);

    // Turned off, nothing goes.
    let (status, _) = call(
        &app,
        Method::PUT,
        &format!("/notifications/channels/{cid}"),
        Some(json!({ "kind": "webhook", "name": "Hook", "url": url, "enabled": false })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, list) = call(&app, Method::GET, "/notifications/channels", None).await;
    assert_eq!(list[0]["token_set"], true, "kept with the same address");
    call(
        &app,
        Method::POST,
        &weight,
        Some(json!({ "kind": "correction", "delta_g": 500 })),
    )
    .await;
    st.notify.scan(me).await.unwrap();
    call(
        &app,
        Method::POST,
        &weight,
        Some(json!({ "kind": "correction", "delta_g": -500 })),
    )
    .await;
    st.notify.scan(me).await.unwrap();
    assert_eq!(got.lock().unwrap().len(), 3);

    // A channel that's down holds the news back: it's told when it's back,
    // once, and the channel isn't tried again on every check meanwhile.
    let up = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let hits = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let flaky = {
        let (up, hits, got) = (up.clone(), hits.clone(), got.clone());
        let app = Router::new().route(
            "/hook",
            axum::routing::post(move |headers: HeaderMap, body: String| {
                let (up, hits, got) = (up.clone(), hits.clone(), got.clone());
                async move {
                    hits.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    if !up.load(std::sync::atomic::Ordering::SeqCst) {
                        return StatusCode::BAD_GATEWAY;
                    }
                    let v = serde_json::from_str(&body).unwrap_or(Value::String(body));
                    got.lock().unwrap().push((headers, v));
                    StatusCode::NO_CONTENT
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        format!("http://{addr}/hook")
    };
    let hit = || hits.load(std::sync::atomic::Ordering::SeqCst);
    let (status, down) = call(
        &app,
        Method::POST,
        "/notifications/channels",
        Some(json!({ "kind": "webhook", "name": "Down", "url": flaky })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{down}");
    let down = down["id"].as_str().unwrap().to_string();
    let (_, second) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Teal", "#008080", 90.0)),
    )
    .await;
    let second = second["id"].as_str().unwrap().to_string();
    st.notify.scan(me).await.unwrap();
    assert_eq!(hit(), 1, "tried");
    assert_eq!(got.lock().unwrap().len(), 3, "and refused");
    let (_, list) = call(&app, Method::GET, "/notifications/channels", None).await;
    assert!(
        list[1]["last_error"].as_str().unwrap().contains("502"),
        "{list}"
    );
    st.notify.scan(me).await.unwrap();
    st.notify.scan(me).await.unwrap();
    assert_eq!(hit(), 1, "left alone for a while after failing");
    up.store(true, std::sync::atomic::Ordering::SeqCst);
    st.notify.scan(me).await.unwrap();
    assert_eq!(hit(), 1, "still resting");
    // A test that gets through ends the rest: the low spool is told now.
    let (status, _) = call(
        &app,
        Method::POST,
        &format!("/notifications/channels/{down}/test"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    st.notify.scan(me).await.unwrap();
    st.notify.scan(me).await.unwrap();
    {
        let got = got.lock().unwrap();
        assert_eq!(hit(), 3, "the failure, the test, the low spool");
        assert_eq!(got.len(), 5);
        assert_eq!(got[4].1["event"], "low_stock");
        assert_eq!(got[4].1["items"].as_array().unwrap().len(), 1);
        assert_eq!(got[4].1["items"][0]["id"], second.as_str());
    }
    // Down again, then set to another address: tried there straight away.
    up.store(false, std::sync::atomic::Ordering::SeqCst);
    let (_, third) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Plum", "#8e4585", 80.0)),
    )
    .await;
    st.notify.scan(me).await.unwrap();
    assert_eq!((hit(), got.lock().unwrap().len()), (4, 5));
    let (status, _) = call(
        &app,
        Method::PUT,
        &format!("/notifications/channels/{down}"),
        Some(json!({ "kind": "webhook", "name": "Down", "url": url })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    st.notify.scan(me).await.unwrap();
    st.notify.scan(me).await.unwrap();
    {
        let got = got.lock().unwrap();
        assert_eq!((hit(), got.len()), (4, 6));
        assert_eq!(got[5].1["items"][0]["id"], third["id"]);
    }
    let (status, _) = call(
        &app,
        Method::DELETE,
        &format!("/notifications/channels/{down}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    // A failing channel says why.
    let (_, dead) = call(
        &app,
        Method::POST,
        "/notifications/channels",
        Some(json!({ "kind": "ntfy", "name": "Gone", "url": "http://127.0.0.1:9/topic" })),
    )
    .await;
    let (status, err) = call(
        &app,
        Method::POST,
        &format!(
            "/notifications/channels/{}/test",
            dead["id"].as_str().unwrap()
        ),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{err}");
    let (_, list) = call(&app, Method::GET, "/notifications/channels", None).await;
    assert!(list[1]["last_error"].is_string());
    let (status, _) = call(
        &app,
        Method::DELETE,
        &format!("/notifications/channels/{}", dead["id"].as_str().unwrap()),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    // Slack and Discord get their own formats.
    for (kind, check) in [("slack", "text"), ("discord", "embeds")] {
        let (status, c) = call(
            &app,
            Method::POST,
            "/notifications/channels",
            Some(json!({ "kind": kind, "name": kind, "url": url })),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{c}");
        let (status, _) = call(
            &app,
            Method::POST,
            &format!("/notifications/channels/{}/test", c["id"].as_str().unwrap()),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let got = got.lock().unwrap();
        let last = &got.last().unwrap().1;
        assert!(last.get(check).is_some(), "{kind}: {last}");
        assert!(got.last().unwrap().0.get("authorization").is_none());
    }
    let (status, _) = call(
        &app,
        Method::POST,
        "/notifications/channels",
        Some(json!({ "kind": "telegram", "name": "TG", "token": "1:abc", "target": "not a chat" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, tg) = call(
        &app,
        Method::POST,
        "/notifications/channels",
        Some(json!({ "kind": "telegram", "name": "TG", "token": "1:abc", "target": "-100123", "url": "http://ignored" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(tg["url"], Value::Null);

    // Email needs a mail server, which an admin sets.
    let (status, i) = call(
        &app,
        Method::PUT,
        "/admin/integrations",
        Some(json!({
            "smtp_host": "mail.example.com", "smtp_port": 587, "smtp_from": "rollcall@example.com",
            "smtp_password": "pw", "mqtt_enabled": true, "mqtt_host": "broker.local"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{i}");
    assert_eq!(i["smtp_password_set"], true);
    assert_eq!(i["mqtt_prefix"], "homeassistant");
    assert!(i.get("smtp_password").is_none());
    let (_, i) = call(
        &app,
        Method::PUT,
        "/admin/integrations",
        Some(json!({ "smtp_host": "mail.example.com", "smtp_from": "rollcall@example.com" })),
    )
    .await;
    assert_eq!(i["smtp_password_set"], true, "left out keeps it");
    assert_eq!(i["mqtt_enabled"], false);
    let (status, _) = call(
        &app,
        Method::POST,
        "/notifications/channels",
        Some(json!({ "kind": "email", "name": "Mail", "target": "not an address" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

/// The events a channel picks one by one: a channel is told the ones it
/// lists, once each, and nothing from before it was there.
#[tokio::test]
async fn more_events_are_told_to_the_channels_that_want_them() {
    use rollcall::db::q;
    let pool = test_db().await;
    let st = state(pool.clone());
    let (app, me) = as_user_in(st.clone(), "alice").await;
    let me: uuid::Uuid = me.parse().unwrap();
    let (url, got) = webhook_receiver().await;
    let (quiet_url, quiet) = webhook_receiver().await;
    let titles = |got: &Arc<std::sync::Mutex<Vec<(HeaderMap, Value)>>>| -> Vec<String> {
        got.lock()
            .unwrap()
            .iter()
            .map(|g| g.1["title"].as_str().unwrap_or_default().to_string())
            .collect()
    };

    // A spool used up yesterday evening, before there was anywhere to tell it.
    let (_, old) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Grey", "#888888", 900.0)),
    )
    .await;
    pool.run(
        q("UPDATE spools SET status = 'empty', remaining_weight_g = 0, emptied_at = $1 WHERE id = $2")
            .bind(rollcall::db::now() - chrono::Duration::hours(2))
            .bind(old["id"].as_str().unwrap().parse::<uuid::Uuid>().unwrap()),
    )
    .await
    .unwrap();

    let (status, bad) = call(
        &app,
        Method::POST,
        "/notifications/channels",
        Some(
            json!({ "kind": "webhook", "name": "Hook", "url": url, "events": ["print_exploded"] }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}");
    let (status, channel) = call(
        &app,
        Method::POST,
        "/notifications/channels",
        Some(json!({
            "kind": "webhook", "name": "Hook", "url": url,
            "on_low_stock": false, "on_print_pending": false, "on_drying_due": false,
            "events": ["drying_finished", "print_finished", "print_failed", "spool_emptied",
                       "humidity_high", "print_finished"]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{channel}");
    assert_eq!(
        channel["events"],
        json!([
            "print_finished",
            "print_failed",
            "humidity_high",
            "spool_emptied",
            "drying_finished"
        ]),
        "each once, in the listed order"
    );
    let cid = channel["id"].as_str().unwrap().to_string();
    // Left out, a new channel is told what needs someone, not what only reports.
    let (_, other) = call(
        &app,
        Method::POST,
        "/notifications/channels",
        Some(json!({
            "kind": "webhook", "name": "Quiet", "url": quiet_url,
            "on_low_stock": false, "on_print_pending": false, "on_drying_due": false
        })),
    )
    .await;
    assert_eq!(
        other["events"],
        json!([
            "print_failed",
            "printer_offline",
            "printer_error",
            "humidity_high",
            "maintenance_due",
            "etsy_order",
            "quote_accepted",
            "order_due",
            "payment_late",
            "backup_failed"
        ])
    );
    // Saved again without them, it keeps its own.
    let (_, kept) = call(
        &app,
        Method::PUT,
        &format!("/notifications/channels/{cid}"),
        Some(json!({
            "kind": "webhook", "name": "Hook", "url": url,
            "on_low_stock": false, "on_print_pending": false, "on_drying_due": false
        })),
    )
    .await;
    assert_eq!(kept["events"], channel["events"]);

    st.notify.scan(me).await.unwrap();
    assert!(
        titles(&got).is_empty(),
        "nothing from before: {:?}",
        titles(&got)
    );

    // Two prints from a printer: one finished, one stopped.
    let (_, printer) = call(
        &app,
        Method::POST,
        "/printers",
        Some(json!({ "name": "Voron" })),
    )
    .await;
    let printer_id: uuid::Uuid = printer["id"].as_str().unwrap().parse().unwrap();
    let mut prints = Vec::new();
    for (name, outcome) in [("Benchy", "success"), ("Vase", "failed")] {
        let id = rollcall::db::new_id();
        pool.run(
            q("INSERT INTO prints (id, owner_id, name, fingerprint, printer_id, outcome, created_at) \
               VALUES ($1, $2, $3, $4, $5, $6, $7)")
            .bind(id)
            .bind(me)
            .bind(name)
            .bind(format!("printer:{printer_id}:{name}"))
            .bind(printer_id)
            .bind(outcome)
            .bind(rollcall::db::now()),
        )
        .await
        .unwrap();
        prints.push(id.to_string());
    }
    st.notify.scan(me).await.unwrap();
    st.notify.scan(me).await.unwrap();
    {
        let got = got.lock().unwrap();
        assert_eq!(
            got.len(),
            2,
            "{:?}",
            got.iter().map(|g| &g.1).collect::<Vec<_>>()
        );
        let done = got
            .iter()
            .find(|g| g.1["event"] == "print_finished")
            .unwrap();
        assert_eq!(done.1["title"], "A print finished");
        assert_eq!(done.1["message"], "Benchy: on Voron");
        assert_eq!(done.1["items"][0]["kind"], "print");
        assert_eq!(done.1["items"][0]["id"], prints[0].as_str());
        assert_eq!(done.1["url"], "http://rollcall.test/prints");
        assert_eq!(done.0["x-rollcall-event"], "print_finished");
        assert!(done.1["sent_at"].is_string());
        let failed = got.iter().find(|g| g.1["event"] == "print_failed").unwrap();
        assert_eq!(failed.1["title"], "A print failed or was stopped");
        assert_eq!(failed.1["items"][0]["id"], prints[1].as_str());
    }
    // The other channel hears of the one that failed only.
    assert_eq!(titles(&quiet), ["A print failed or was stopped"]);

    // A spool is used up.
    let (_, spool) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Green", "#00ff00", 900.0)),
    )
    .await;
    let sid = spool["id"].as_str().unwrap().to_string();
    let spool_id: uuid::Uuid = sid.parse().unwrap();
    pool.run(
        q("UPDATE spools SET status = 'empty', remaining_weight_g = 0, emptied_at = $1 WHERE id = $2")
            .bind(rollcall::db::now())
            .bind(spool_id),
    )
    .await
    .unwrap();
    st.notify.scan(me).await.unwrap();
    st.notify.scan(me).await.unwrap();
    {
        let got = got.lock().unwrap();
        assert_eq!(got.len(), 3);
        assert_eq!(got[2].1["event"], "spool_emptied");
        assert_eq!(got[2].1["title"], "A spool is used up");
        assert_eq!(
            got[2].1["url"],
            format!("http://rollcall.test/spools/{sid}")
        );
    }

    // Humidity over the account's limit, told once while it stays near it.
    let (_, wet) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Blue", "#0000ff", 900.0)),
    )
    .await;
    let wet_id = wet["id"].as_str().unwrap().to_string();
    let reading = |pct: f64| {
        let app = app.clone();
        let uri = format!("/spools/{wet_id}/humidity");
        async move {
            let (status, r) = call(
                &app,
                Method::POST,
                &uri,
                Some(json!({ "humidity_pct": pct })),
            )
            .await;
            assert_eq!(status, StatusCode::CREATED, "{r}");
            // Readings are told apart by their time.
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
    };
    reading(60.0).await;
    st.notify.scan(me).await.unwrap();
    assert_eq!(got.lock().unwrap().len(), 3, "no limit, nothing told");
    let (_, settings) = call(&app, Method::GET, "/settings", None).await;
    assert_eq!(settings["humidity_alert_pct"], Value::Null);
    let mut wanted = settings.clone();
    wanted["humidity_alert_pct"] = json!(101);
    let (status, _) = call(&app, Method::PUT, "/settings", Some(wanted.clone())).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    wanted["humidity_alert_pct"] = json!(45);
    let (status, saved) = call(&app, Method::PUT, "/settings", Some(wanted)).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["humidity_alert_pct"], 45.0);
    st.notify.scan(me).await.unwrap();
    {
        let got = got.lock().unwrap();
        assert_eq!(got.len(), 4);
        assert_eq!(got[3].1["event"], "humidity_high");
        assert_eq!(got[3].1["title"], "Humidity is high for a spool");
        assert!(
            got[3].1["message"].as_str().unwrap().ends_with(": 60%"),
            "{}",
            got[3].1
        );
    }
    assert_eq!(titles(&quiet).len(), 2, "the other channel wants it too");
    // Just under the limit is the same message still; well under clears it.
    reading(43.0).await;
    st.notify.scan(me).await.unwrap();
    reading(46.0).await;
    st.notify.scan(me).await.unwrap();
    assert_eq!(got.lock().unwrap().len(), 4);
    reading(30.0).await;
    st.notify.scan(me).await.unwrap();
    reading(50.0).await;
    st.notify.scan(me).await.unwrap();
    assert_eq!(got.lock().unwrap().len(), 5, "over it again is told again");

    // A spool set to Drying by hand dries for as long as its filament
    // takes: the timer ends its run, and that is told.
    let wet_uuid: uuid::Uuid = wet_id.parse().unwrap();
    pool.run(
        q("UPDATE filaments SET drying_time_min = 240 \
           WHERE id = (SELECT filament_id FROM spools WHERE id = $1)")
        .bind(wet_uuid),
    )
    .await
    .unwrap();
    let (_, mut update) = call(&app, Method::GET, &format!("/spools/{wet_id}"), None).await;
    update["status"] = json!("drying");
    let (status, changed) = call(
        &app,
        Method::PUT,
        &format!("/spools/{wet_id}"),
        Some(update),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{changed}");
    pool.run(
        q("UPDATE drying_sessions SET started_at = $1 WHERE spool_id = $2")
            .bind(rollcall::db::now() - chrono::Duration::hours(3))
            .bind(wet_uuid),
    )
    .await
    .unwrap();
    assert!(
        rollcall::repo::drying::finish_due(&pool)
            .await
            .unwrap()
            .is_empty()
    );
    st.notify.scan(me).await.unwrap();
    assert_eq!(got.lock().unwrap().len(), 5, "an hour to go");
    pool.run(
        q("UPDATE drying_sessions SET started_at = $1 WHERE spool_id = $2")
            // Up just now, after the channel was made.
            .bind(rollcall::db::now() - chrono::Duration::hours(4))
            .bind(wet_uuid),
    )
    .await
    .unwrap();
    assert_eq!(
        rollcall::repo::drying::finish_due(&pool)
            .await
            .unwrap()
            .len(),
        1
    );
    st.notify.scan(me).await.unwrap();
    st.notify.scan(me).await.unwrap();
    {
        let got = got.lock().unwrap();
        assert_eq!(
            got.len(),
            6,
            "{:?}",
            got.iter().map(|g| &g.1["title"]).collect::<Vec<_>>()
        );
        assert_eq!(got[5].1["event"], "drying_finished");
        assert_eq!(got[5].1["title"], "A spool has finished drying");
        assert!(
            got[5].1["message"]
                .as_str()
                .unwrap()
                .ends_with(": 4 h at 65°C are up"),
            "{}",
            got[5].1
        );
    }
    assert_eq!(
        titles(&quiet),
        [
            "A print failed or was stopped",
            "Humidity is high for a spool",
            "Humidity is high for a spool"
        ]
    );
}

/// A webhook can sign its body with the secret instead of sending it.
#[tokio::test]
async fn a_webhook_signs_its_body() {
    let pool = test_db().await;
    let st = state(pool.clone());
    let (app, _) = as_user_in(st.clone(), "alice").await;
    // A receiver that keeps the body as it came.
    let got: Arc<std::sync::Mutex<Vec<(HeaderMap, String)>>> = Default::default();
    let keep = got.clone();
    let receiver = Router::new().route(
        "/hook",
        axum::routing::post(move |headers: HeaderMap, body: String| {
            let keep = keep.clone();
            async move {
                keep.lock().unwrap().push((headers, body));
                StatusCode::NO_CONTENT
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/hook", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, receiver).await.unwrap() });

    let (status, bad) = call(
        &app,
        Method::POST,
        "/notifications/channels",
        Some(json!({ "kind": "webhook", "name": "Signed", "url": url, "target": "hmac" })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "signing needs a secret: {bad}"
    );
    let (status, bad) = call(
        &app,
        Method::POST,
        "/notifications/channels",
        Some(json!({ "kind": "webhook", "name": "Signed", "url": url, "token": "k", "target": "md5" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}");
    let (status, channel) = call(
        &app,
        Method::POST,
        "/notifications/channels",
        Some(json!({
            "kind": "webhook", "name": "Signed", "url": url, "token": "It's a Secret", "target": "hmac"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{channel}");
    let cid = channel["id"].as_str().unwrap();
    let (status, tested) = call(
        &app,
        Method::POST,
        &format!("/notifications/channels/{cid}/test"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{tested}");
    let got = got.lock().unwrap();
    let (headers, body) = &got[0];
    assert!(
        headers.get("authorization").is_none(),
        "the secret isn't sent"
    );
    assert_eq!(headers["content-type"], "application/json");
    assert_eq!(headers["x-rollcall-event"], "test");
    assert_eq!(
        headers["x-rollcall-signature"].to_str().unwrap(),
        rollcall::notify::signature("It's a Secret", body.as_bytes())
    );
    let v: Value = serde_json::from_str(body).unwrap();
    assert_eq!(v["event"], "test");
    // A known answer: HMAC-SHA256 as everyone computes it (RFC 4231, case 2).
    assert_eq!(
        rollcall::notify::signature("Jefe", b"what do ya want for nothing?"),
        "sha256=5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
    );
}

/// A printer out of reach is told after a while, and again when it's back;
/// one that reports an error is told too.
#[tokio::test]
async fn printers_that_go_away_are_told() {
    use rollcall::models::{LinkState, Live};
    let pool = test_db().await;
    let st = state(pool.clone());
    st.notify.watch_printers(st.printers.clone());
    let (app, me) = as_user_in(st.clone(), "alice").await;
    let me: uuid::Uuid = me.parse().unwrap();
    let (url, got) = webhook_receiver().await;
    let (status, channel) = call(
        &app,
        Method::POST,
        "/notifications/channels",
        Some(json!({ "kind": "webhook", "name": "Hook", "url": url })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{channel}");
    let (_, printer) = call(
        &app,
        Method::POST,
        "/printers",
        Some(json!({ "name": "Voron" })),
    )
    .await;
    let pid = printer["id"].as_str().unwrap().to_string();
    let printer_id: uuid::Uuid = pid.parse().unwrap();
    let (status, body) = call(
        &app,
        Method::PUT,
        &format!("/printers/{pid}/connection"),
        Some(
            json!({ "helper_id": null, "kind": "moonraker", "host": "192.0.2.1", "enabled": true }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let pretend = |state: LinkState, print_state: Option<&str>| {
        let printers = st.printers.clone();
        let live = Live {
            state,
            message: (state == LinkState::Offline)
                .then(|| "Can't reach the printer at 192.0.2.1.".to_string()),
            print_state: print_state.map(String::from),
            job: print_state.map(|_| "Benchy".to_string()),
            ..Default::default()
        };
        async move { printers.pretend(printer_id, live).await }
    };
    let events = |got: &Arc<std::sync::Mutex<Vec<(HeaderMap, Value)>>>| -> Vec<String> {
        got.lock()
            .unwrap()
            .iter()
            .map(|g| g.1["event"].as_str().unwrap_or_default().to_string())
            .collect()
    };

    // Away, but not for long enough yet.
    pretend(LinkState::Offline, None).await;
    st.notify.scan(me).await.unwrap();
    assert!(events(&got).is_empty(), "{:?}", events(&got));
    // Trying again is still away: the count doesn't start over.
    pretend(LinkState::Connecting, None).await;
    st.notify
        .set_offline_grace(std::time::Duration::from_millis(1));
    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    pretend(LinkState::Offline, None).await;
    st.notify.scan(me).await.unwrap();
    st.notify.scan(me).await.unwrap();
    assert_eq!(events(&got), ["printer_offline"]);
    {
        let got = got.lock().unwrap();
        assert_eq!(got[0].1["title"], "A printer is offline");
        assert_eq!(
            got[0].1["message"],
            "Voron: Can't reach the printer at 192.0.2.1."
        );
        assert_eq!(got[0].1["items"][0]["kind"], "printer");
        assert_eq!(got[0].1["items"][0]["id"], pid.as_str());
    }
    // Once told, a longer wait before telling changes nothing.
    st.notify
        .set_offline_grace(std::time::Duration::from_secs(3600));
    st.notify.scan(me).await.unwrap();
    assert_eq!(events(&got), ["printer_offline"]);

    // Back: told once, and that it was offline is forgotten.
    pretend(LinkState::Online, Some("printing")).await;
    st.notify.scan(me).await.unwrap();
    st.notify.scan(me).await.unwrap();
    assert_eq!(events(&got), ["printer_offline", "printer_online"]);
    assert_eq!(
        got.lock().unwrap()[1].1["title"],
        "A printer is back online"
    );

    // Klipper reports an error.
    pretend(LinkState::Online, Some("error")).await;
    st.notify.scan(me).await.unwrap();
    st.notify.scan(me).await.unwrap();
    assert_eq!(
        events(&got),
        ["printer_offline", "printer_online", "printer_error"]
    );
    {
        let got = got.lock().unwrap();
        assert_eq!(got[2].1["title"], "A printer needs attention");
        assert_eq!(got[2].1["message"], "Voron: It reports an error, on Benchy");
    }
    // Printing again clears it; the next error is told again.
    pretend(LinkState::Online, Some("printing")).await;
    st.notify.scan(me).await.unwrap();
    pretend(LinkState::Online, Some("error")).await;
    st.notify.scan(me).await.unwrap();
    assert_eq!(events(&got).len(), 4);

    // A short drop with the usual wait is never told.
    pretend(LinkState::Online, Some("printing")).await;
    st.notify.scan(me).await.unwrap();
    pretend(LinkState::Offline, None).await;
    st.notify.scan(me).await.unwrap();
    pretend(LinkState::Online, Some("printing")).await;
    st.notify.scan(me).await.unwrap();
    assert_eq!(events(&got).len(), 4, "{:?}", events(&got));
}

/// Admins are told when the automatic backup fails, once for as long as it
/// keeps failing, and when one is made if they ask for that.
#[tokio::test]
async fn admins_are_told_about_backups() {
    use rollcall::db::q;
    let pool = test_db().await;
    let st = state(pool.clone());
    let (admin, admin_id) = as_user_in(st.clone(), "alice").await;
    let (bob, bob_id) = as_user_in(st.clone(), "bob").await;
    let admin_id: uuid::Uuid = admin_id.parse().unwrap();
    let bob_id: uuid::Uuid = bob_id.parse().unwrap();
    let (url, got) = webhook_receiver().await;
    let (status, c) = call(
        &admin,
        Method::POST,
        "/notifications/channels",
        Some(json!({
            "kind": "webhook", "name": "Hook", "url": url,
            "events": ["backup_failed", "backup_ok"]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{c}");
    // Another account asks for the same; with no mail server, anything
    // sent to it would leave an error on it.
    let (status, c) = call(
        &bob,
        Method::POST,
        "/notifications/channels",
        Some(json!({
            "kind": "email", "name": "Mail", "target": "bob@example.com",
            "events": ["backup_failed", "backup_ok"]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{c}");
    let scan = || async {
        st.notify.scan(admin_id).await.unwrap();
        st.notify.scan(bob_id).await.unwrap();
    };
    scan().await;
    assert!(got.lock().unwrap().is_empty());

    // The schedule's backup fails, minute after minute.
    for minute in [3, 2, 1] {
        pool.run(
            q("UPDATE app_settings SET last_backup_error = $1, \
               last_backup_error_at = coalesce(last_backup_error_at, $2)")
            .bind("creating /app/data/backups: Permission denied (os error 13)")
            .bind(rollcall::db::now() - chrono::Duration::minutes(minute)),
        )
        .await
        .unwrap();
        scan().await;
    }
    {
        let got = got.lock().unwrap();
        assert_eq!(
            got.len(),
            1,
            "{:?}",
            got.iter().map(|g| &g.1).collect::<Vec<_>>()
        );
        assert_eq!(got[0].1["event"], "backup_failed");
        assert_eq!(got[0].1["title"], "The automatic backup failed");
        assert_eq!(
            got[0].1["message"],
            "Automatic backup: creating /app/data/backups: Permission denied (os error 13)"
        );
        assert_eq!(got[0].1["items"][0]["kind"], "backup");
        assert_eq!(got[0].1["items"][0]["id"], Value::Null);
        assert_eq!(got[0].1["url"], "http://rollcall.test/settings#backups");
    }
    let (_, overview) = call(&admin, Method::GET, "/admin/backups", None).await;
    assert!(
        overview["settings"]["last_error"]
            .as_str()
            .unwrap()
            .contains("Permission denied"),
        "{overview}"
    );

    // One that works clears it, and is told to who asked.
    let (status, made) = call(&admin, Method::POST, "/admin/backups", None).await;
    assert_eq!(status, StatusCode::CREATED, "{made}");
    scan().await;
    scan().await;
    {
        let got = got.lock().unwrap();
        assert_eq!(got.len(), 2);
        assert_eq!(got[1].1["event"], "backup_ok");
        assert_eq!(got[1].1["title"], "A backup was made");
    }
    let (_, overview) = call(&admin, Method::GET, "/admin/backups", None).await;
    assert_eq!(overview["settings"]["last_error"], Value::Null);
    let (_, theirs) = call(&bob, Method::GET, "/notifications/channels", None).await;
    assert_eq!(
        (&theirs[0]["last_error"], &theirs[0]["last_sent_at"]),
        (&Value::Null, &Value::Null),
        "the server's backups are the admins' to hear of"
    );
}

#[tokio::test]
async fn home_assistant_sensors() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let pool = test_db().await;
    let st = state(pool.clone());
    let (app, me) = as_user_in(st.clone(), "alice").await;
    let me = me.replace('-', "");
    let (_, spool) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Green", "#00ff00", 120.0)),
    )
    .await;
    let sid = spool["id"].as_str().unwrap().replace('-', "");
    // Open it, so it gets a sensor of its own.
    pool.run(
        rollcall::db::q("UPDATE spools SET status = 'active' WHERE id = $1")
            .bind(spool["id"].as_str().unwrap().parse::<uuid::Uuid>().unwrap()),
    )
    .await
    .unwrap();

    // A broker that says yes, then keeps what's published.
    let (ours, mut broker) = tokio::io::duplex(1 << 20);
    broker.write_all(&[0x20, 2, 0, 0]).await.unwrap();
    let mut client = rollcall::connect::mqtt::Client::connect(ours, "test", "", "", 60)
        .await
        .unwrap();
    rollcall::notify::homeassistant::publish_once(&st.notify, &mut client, "homeassistant")
        .await
        .unwrap();
    drop(client);
    let mut raw = Vec::new();
    broker.read_to_end(&mut raw).await.unwrap();

    // CONNECT first, then retained PUBLISHes: topic and payload.
    let mut published: Vec<(String, Value)> = Vec::new();
    let mut i = 0;
    while i < raw.len() {
        let kind = raw[i];
        let (mut len, mut mult, mut j) = (0usize, 1usize, i + 1);
        loop {
            let b = raw[j] as usize;
            len += (b & 127) * mult;
            mult *= 128;
            j += 1;
            if b & 128 == 0 {
                break;
            }
        }
        let body = &raw[j..j + len];
        if kind == 0x31 {
            let tlen = u16::from_be_bytes([body[0], body[1]]) as usize;
            let topic = String::from_utf8(body[2..2 + tlen].to_vec()).unwrap();
            let payload = serde_json::from_slice(&body[2 + tlen..]).unwrap_or(Value::Null);
            published.push((topic, payload));
        }
        i = j + len;
    }
    let find = |t: &str| published.iter().find(|p| p.0 == t).map(|p| p.1.clone());
    let low = find(&format!(
        "homeassistant/sensor/rollcall_{me}/low_stock/config"
    ))
    .unwrap();
    assert_eq!(low["state_topic"], format!("rollcall/{me}/state"));
    assert_eq!(low["device"]["name"], "Rollcall alice");
    let state = find(&format!("rollcall/{me}/state")).unwrap();
    assert_eq!(state["low_stock"], 1);
    assert_eq!(state["spools"], 1);
    let sensor = find(&format!(
        "homeassistant/sensor/rollcall_{me}/spool_{sid}/config"
    ))
    .unwrap();
    assert_eq!(sensor["unit_of_measurement"], "g");
    assert_eq!(sensor["name"], "Bambu Lab PETG HF Green");
    let spool_state = find(&format!("rollcall/{me}/spool/{sid}")).unwrap();
    assert_eq!(spool_state["remaining_g"], 120.0);
}

/// What one round of publishing sends, read off a stand-in broker: topic
/// and payload: Null when empty, which takes a retained message back, the
/// JSON when it parses, else the text.
async fn published_by(
    st: &AppState,
    publisher: &mut rollcall::notify::homeassistant::Publisher,
) -> Vec<(String, Value)> {
    round_by(st, publisher, false).await
}

/// The same for a round of the minute's tick (`tick`), or a full one.
async fn round_by(
    st: &AppState,
    publisher: &mut rollcall::notify::homeassistant::Publisher,
    tick: bool,
) -> Vec<(String, Value)> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let (ours, mut broker) = tokio::io::duplex(1 << 20);
    broker.write_all(&[0x20, 2, 0, 0]).await.unwrap();
    let mut client = rollcall::connect::mqtt::Client::connect(ours, "test", "", "", 60)
        .await
        .unwrap();
    if tick {
        publisher
            .publish_tick(&st.notify, &mut client)
            .await
            .unwrap();
    } else {
        publisher.publish(&st.notify, &mut client).await.unwrap();
    }
    drop(client);
    let mut raw = Vec::new();
    broker.read_to_end(&mut raw).await.unwrap();
    let mut published = Vec::new();
    let mut i = 0;
    while i < raw.len() {
        let kind = raw[i];
        let (mut len, mut mult, mut j) = (0usize, 1usize, i + 1);
        loop {
            let b = raw[j] as usize;
            len += (b & 127) * mult;
            mult *= 128;
            j += 1;
            if b & 128 == 0 {
                break;
            }
        }
        let body = &raw[j..j + len];
        if kind == 0x31 {
            let tlen = u16::from_be_bytes([body[0], body[1]]) as usize;
            let topic = String::from_utf8(body[2..2 + tlen].to_vec()).unwrap();
            let bytes = &body[2 + tlen..];
            let payload = if bytes.is_empty() {
                Value::Null
            } else {
                serde_json::from_slice(bytes)
                    .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(bytes).into_owned()))
            };
            published.push((topic, payload));
        }
        i = j + len;
    }
    published
}

/// Each dryer gets a binary sensor for whether it's drying, and sensors for
/// the spools in it, the temperature, when the dry started and ends, and
/// the minutes left, keyed by the dryer's id; they're taken back when the
/// dryer is deleted.
#[tokio::test]
async fn home_assistant_dryer_sensors() {
    let pool = test_db().await;
    let st = state(pool.clone());
    let (app, me) = as_user_in(st.clone(), "alice").await;
    let me = me.replace('-', "");
    let (status, busy) = call(
        &app,
        Method::POST,
        "/dryers",
        Some(json!({ "name": "Sunlu S4", "model": "S4", "slots": 4 })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{busy}");
    let busy_id = busy["id"].as_str().unwrap().to_string();
    let (_, idle) = call(
        &app,
        Method::POST,
        "/dryers",
        Some(json!({ "name": "Eibos", "slots": 2 })),
    )
    .await;
    let idle_id = idle["id"].as_str().unwrap().to_string();
    let mut spools = Vec::new();
    for color in ["Green", "Blue"] {
        let (_, spool) = call(
            &app,
            Method::POST,
            "/spools",
            Some(new_spool(color, "#00ff00", 800.0)),
        )
        .await;
        spools.push(spool["id"].as_str().unwrap().to_string());
    }
    let (status, sessions) = call(
        &app,
        Method::POST,
        "/spools/drying",
        Some(json!({
            "spool_ids": spools, "temperature_c": 55, "planned_min": 240,
            "dryer_id": busy_id,
            "slots": [{ "spool_id": spools[1], "slot": 3 }]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{sessions}");
    // A second batch later, hotter and shorter: the dryer shows the highest
    // temperature, the first start and the last end.
    let (_, third) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Red", "#ff0000", 800.0)),
    )
    .await;
    let third_id = third["id"].as_str().unwrap().to_string();
    let (status, later) = call(
        &app,
        Method::POST,
        "/spools/drying",
        Some(json!({
            "spool_ids": [third_id], "temperature_c": 65, "planned_min": 60,
            "dryer_id": busy_id
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{later}");
    pool.run(
        rollcall::db::q("UPDATE drying_sessions SET started_at = $1 WHERE id = $2")
            .bind(rollcall::db::now() + chrono::Duration::minutes(10))
            .bind(
                later[0]["id"]
                    .as_str()
                    .unwrap()
                    .parse::<uuid::Uuid>()
                    .unwrap(),
            ),
    )
    .await
    .unwrap();
    // Another account, with nothing of alice's.
    let (_, bob) = as_user_in(st.clone(), "bob").await;
    let bob = bob.replace('-', "");

    let mut publisher = rollcall::notify::homeassistant::Publisher::new("homeassistant");
    let published = published_by(&st, &mut publisher).await;
    let find = |t: &str| {
        published
            .iter()
            .rev()
            .find(|p| p.0 == t)
            .map(|p| p.1.clone())
            .unwrap_or_else(|| panic!("nothing on {t}"))
    };
    let busy_key = busy_id.replace('-', "");
    let idle_key = idle_id.replace('-', "");
    let config = |kind: &str, key: &str, what: &str| {
        find(&format!(
            "homeassistant/{kind}/rollcall_{me}/dryer_{key}_{what}/config"
        ))
    };

    // Discovery, on the account's device, reading the dryer's own topic.
    let topic = format!("rollcall/{me}/dryer/{busy_key}");
    let drying = config("binary_sensor", &busy_key, "drying");
    assert_eq!(drying["name"], "Sunlu S4 drying");
    assert_eq!(
        drying["unique_id"],
        format!("rollcall_{me}_dryer_{busy_key}_drying")
    );
    assert_eq!(drying["state_topic"], topic.as_str());
    assert_eq!(drying["device"]["name"], "Rollcall alice");
    assert_eq!(drying["availability_topic"], "rollcall/status");
    let in_it = config("sensor", &busy_key, "spools");
    assert_eq!(in_it["name"], "Sunlu S4 spools");
    assert_eq!(in_it["json_attributes_topic"], topic.as_str());
    let temperature = config("sensor", &busy_key, "temperature");
    assert_eq!(temperature["unit_of_measurement"], "°C");
    assert_eq!(temperature["device_class"], "temperature");
    for what in ["started_at", "ends_at"] {
        assert_eq!(
            config("sensor", &busy_key, what)["device_class"],
            "timestamp"
        );
    }
    let left = config("sensor", &busy_key, "time_left");
    assert_eq!(left["unit_of_measurement"], "min");
    assert_eq!(left["device_class"], "duration");

    // The values, as JSON on the dryer's topic.
    let state = find(&topic);
    assert_eq!(state["name"], "Sunlu S4");
    assert_eq!(state["model"], "S4");
    assert_eq!(state["slots"], 4);
    assert_eq!(state["drying"], true);
    assert_eq!(state["spool_count"], 3);
    let listed = state["spools"].as_array().unwrap();
    assert_eq!(listed.len(), 3);
    assert_eq!(listed[0]["slot"], 1);
    assert_eq!(listed[0]["spool_id"], spools[0].as_str());
    assert_eq!(listed[1]["slot"], 2);
    assert_eq!(listed[1]["spool_id"], third_id.as_str());
    assert_eq!(listed[1]["temperature_c"], 65);
    assert_eq!(listed[2]["slot"], 3);
    assert_eq!(listed[2]["spool_id"], spools[1].as_str());
    assert!(
        listed[2]["name"].as_str().unwrap().contains("Blue"),
        "{}",
        listed[2]
    );
    assert_eq!(state["temperature_c"], 65);
    assert_eq!(state["started_at"], sessions[0]["started_at"]);
    let ends = chrono::DateTime::parse_from_rfc3339(state["ends_at"].as_str().unwrap()).unwrap();
    let started =
        chrono::DateTime::parse_from_rfc3339(state["started_at"].as_str().unwrap()).unwrap();
    assert_eq!(ends - started, chrono::Duration::minutes(240));
    let left = state["time_left_min"].as_i64().unwrap();
    assert!((239..=240).contains(&left), "{left}");
    assert!(publisher.ticking(), "a timed dry is running");

    // Each entity's templates read fields that are on the topic.
    for (kind, what) in [
        ("binary_sensor", "drying"),
        ("sensor", "spools"),
        ("sensor", "temperature"),
        ("sensor", "started_at"),
        ("sensor", "ends_at"),
        ("sensor", "time_left"),
    ] {
        let cfg = config(kind, &busy_key, what);
        for template in ["value_template", "json_attributes_template"] {
            let Some(t) = cfg[template].as_str() else {
                continue;
            };
            let fields: Vec<&str> = t
                .split("value_json.")
                .skip(1)
                .map(|rest| {
                    rest.split(|c: char| !(c.is_alphanumeric() || c == '_'))
                        .next()
                        .unwrap()
                })
                .collect();
            assert!(!fields.is_empty(), "{what}: {t}");
            for field in fields {
                assert!(state.get(field).is_some(), "{what} reads {field}: {t}");
            }
        }
    }
    let drying_template = drying["value_template"].as_str().unwrap();
    assert!(drying_template.contains("'ON'") && drying_template.contains("'OFF'"));
    assert!(
        in_it["json_attributes_template"]
            .as_str()
            .unwrap()
            .contains("value_json.spools")
    );
    // Nothing of alice's on bob's device or topics.
    assert!(
        !published
            .iter()
            .any(|p| p.0.contains(&bob) && (p.0.contains(&busy_key) || p.0.contains(&idle_key))),
        "bob gets none of alice's dryers"
    );
    assert!(
        !published
            .iter()
            .any(|p| p.0.contains(&format!("rollcall_{bob}/dryer_"))),
        "bob has no dryers"
    );

    // A dry that runs until stopped: no end, nor time left. One whose time
    // is up but hasn't been ended: no time left.
    pool.run(
        rollcall::db::q("UPDATE drying_sessions SET planned_min = NULL WHERE id = $1").bind(
            later[0]["id"]
                .as_str()
                .unwrap()
                .parse::<uuid::Uuid>()
                .unwrap(),
        ),
    )
    .await
    .unwrap();
    let published = published_by(&st, &mut publisher).await;
    let again = |t: &str| {
        published
            .iter()
            .rev()
            .find(|p| p.0 == t)
            .map(|p| p.1.clone())
    };
    let state = again(&topic).unwrap();
    assert_eq!(state["ends_at"], Value::Null);
    assert_eq!(state["time_left_min"], Value::Null);
    assert!(publisher.ticking(), "the first batch is still timed");
    assert_eq!(
        again(&format!(
            "homeassistant/sensor/rollcall_{me}/dryer_{busy_key}_spools/config"
        )),
        None,
        "an unchanged dryer isn't announced again"
    );
    pool.run(
        rollcall::db::q(
            "UPDATE drying_sessions SET planned_min = 60, started_at = $1 WHERE dryer_id = $2",
        )
        .bind(rollcall::db::now() - chrono::Duration::hours(5))
        .bind(busy_id.parse::<uuid::Uuid>().unwrap()),
    )
    .await
    .unwrap();
    let published = published_by(&st, &mut publisher).await;
    let state = published
        .iter()
        .rev()
        .find(|p| p.0 == topic)
        .map(|p| p.1.clone())
        .unwrap();
    assert_eq!(state["time_left_min"], 0);
    assert!(state["ends_at"].is_string());

    // An idle dryer: off, empty, and nothing known about a dry.
    let state = find(&format!("rollcall/{me}/dryer/{idle_key}"));
    assert_eq!(state["drying"], false);
    assert_eq!(state["spool_count"], 0);
    assert_eq!(state["spools"], json!([]));
    for key in ["temperature_c", "started_at", "ends_at", "time_left_min"] {
        assert_eq!(state[key], Value::Null, "{key}");
    }
    assert_eq!(
        config("sensor", &idle_key, "temperature")["name"],
        "Eibos temperature"
    );

    // Renamed: announced again under the same id. Deleted: taken back.
    let (status, _) = call(
        &app,
        Method::PUT,
        &format!("/dryers/{busy_id}"),
        Some(json!({ "name": "Garage dryer", "slots": 4 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = call(&app, Method::DELETE, &format!("/dryers/{idle_id}"), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let published = published_by(&st, &mut publisher).await;
    let find = |t: &str| {
        published
            .iter()
            .rev()
            .find(|p| p.0 == t)
            .map(|p| p.1.clone())
    };
    let renamed = find(&format!(
        "homeassistant/binary_sensor/rollcall_{me}/dryer_{busy_key}_drying/config"
    ))
    .expect("announced again");
    assert_eq!(renamed["name"], "Garage dryer drying");
    assert_eq!(
        renamed["unique_id"],
        format!("rollcall_{me}_dryer_{busy_key}_drying")
    );
    for (kind, what) in [
        ("binary_sensor", "drying"),
        ("sensor", "spools"),
        ("sensor", "temperature"),
        ("sensor", "started_at"),
        ("sensor", "ends_at"),
        ("sensor", "time_left"),
    ] {
        let topic = format!("homeassistant/{kind}/rollcall_{me}/dryer_{idle_key}_{what}/config");
        assert_eq!(find(&topic), Some(Value::Null), "{topic} taken back");
    }
    assert_eq!(
        find(&format!("rollcall/{me}/dryer/{idle_key}")),
        Some(Value::Null)
    );
    assert!(publisher.ticking());
    // Once nothing timed is drying, the minute's tick stops.
    pool.run(
        rollcall::db::q("UPDATE drying_sessions SET planned_min = NULL WHERE dryer_id = $1")
            .bind(busy_id.parse::<uuid::Uuid>().unwrap()),
    )
    .await
    .unwrap();
    published_by(&st, &mut publisher).await;
    assert!(!publisher.ticking());
    // A rename announces each of its sensors again.
    assert_eq!(
        find(&format!(
            "homeassistant/sensor/rollcall_{me}/dryer_{busy_key}_spools/config"
        ))
        .map(|c| c["name"].clone()),
        Some(json!("Garage dryer spools")),
        "a rename announces all of its sensors"
    );
}

/// The minute's tick publishes the dryers of the accounts with a timed dry,
/// with the minutes left brought up to date, and nothing else; once no
/// timed dry runs, it publishes nothing.
#[tokio::test]
async fn home_assistant_dryer_minutes_left_each_minute() {
    let pool = test_db().await;
    let st = state(pool.clone());
    let (app, me) = as_user_in(st.clone(), "alice").await;
    let me = me.replace('-', "");
    let (bob_app, bob) = as_user_in(st.clone(), "bob").await;
    let bob = bob.replace('-', "");
    let (_, dryer) = call(
        &app,
        Method::POST,
        "/dryers",
        Some(json!({ "name": "Sunlu S4", "slots": 2 })),
    )
    .await;
    let dryer_id = dryer["id"].as_str().unwrap().to_string();
    let (status, _) = call(
        &bob_app,
        Method::POST,
        "/dryers",
        Some(json!({ "name": "Bob's dryer", "slots": 1 })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let (_, spool) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Green", "#00ff00", 800.0)),
    )
    .await;
    let (status, sessions) = call(
        &app,
        Method::POST,
        "/spools/drying",
        Some(json!({
            "spool_ids": [spool["id"]], "temperature_c": 55, "planned_min": 240,
            "dryer_id": dryer_id
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{sessions}");
    let session = sessions[0]["id"]
        .as_str()
        .unwrap()
        .parse::<uuid::Uuid>()
        .unwrap();

    let mut publisher = rollcall::notify::homeassistant::Publisher::new("homeassistant");
    published_by(&st, &mut publisher).await;
    assert!(publisher.ticking());

    // Half an hour on.
    pool.run(
        rollcall::db::q("UPDATE drying_sessions SET started_at = $1 WHERE id = $2")
            .bind(rollcall::db::now() - chrono::Duration::minutes(30))
            .bind(session),
    )
    .await
    .unwrap();
    let ticked = round_by(&st, &mut publisher, true).await;
    let topic = format!("rollcall/{me}/dryer/{}", dryer_id.replace('-', ""));
    let topics: Vec<&str> = ticked.iter().map(|p| p.0.as_str()).collect();
    assert_eq!(topics, [topic.as_str()], "only alice's timed dryer");
    let left = ticked[0].1["time_left_min"].as_i64().unwrap();
    assert!((209..=210).contains(&left), "{left}");
    assert_eq!(ticked[0].1["drying"], true);
    assert!(!topics.iter().any(|t| t.contains(&bob)));

    // Ended: the tick says so once, then stops.
    pool.run(
        rollcall::db::q("UPDATE drying_sessions SET ended_at = $1 WHERE id = $2")
            .bind(rollcall::db::now())
            .bind(session),
    )
    .await
    .unwrap();
    let ticked = round_by(&st, &mut publisher, true).await;
    assert_eq!(ticked.len(), 1);
    assert_eq!(ticked[0].1["drying"], false);
    assert!(!publisher.ticking());
    assert_eq!(round_by(&st, &mut publisher, true).await, []);
}

/// What a stand-in MQTT broker heard on one connection.
#[derive(Default)]
struct BrokerHeard {
    /// The CONNECT packet's body.
    connect: Vec<u8>,
    subscribed: Vec<String>,
    /// Topic and payload, in order.
    published: Vec<(String, String)>,
    /// The client said goodbye (DISCONNECT) instead of just going.
    goodbye: bool,
}

/// A stand-in MQTT broker for one connection: accepts whoever connects,
/// acknowledges subscriptions and pings, keeps what is published, and
/// sends the client whatever comes in on `say`.
async fn fake_broker<S>(
    mut stream: S,
    heard: Arc<std::sync::Mutex<BrokerHeard>>,
    mut say: tokio::sync::mpsc::UnboundedReceiver<(String, Vec<u8>)>,
) where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut buf: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        // Every whole packet in the buffer.
        loop {
            if buf.len() < 2 {
                break;
            }
            let (mut len, mut mult, mut i) = (0usize, 1usize, 1usize);
            let mut whole = false;
            while i < buf.len() {
                let b = buf[i] as usize;
                len += (b & 127) * mult;
                mult *= 128;
                i += 1;
                if b & 128 == 0 {
                    whole = true;
                    break;
                }
            }
            if !whole || buf.len() < i + len {
                break;
            }
            let kind = buf[0];
            let body = buf[i..i + len].to_vec();
            buf.drain(..i + len);
            match kind >> 4 {
                1 => {
                    heard.lock().unwrap().connect = body;
                    stream.write_all(&[0x20, 2, 0, 0]).await.unwrap();
                }
                3 => {
                    let n = u16::from_be_bytes([body[0], body[1]]) as usize;
                    let topic = String::from_utf8_lossy(&body[2..2 + n]).into_owned();
                    let payload = String::from_utf8_lossy(&body[2 + n..]).into_owned();
                    heard.lock().unwrap().published.push((topic, payload));
                }
                8 => {
                    let n = u16::from_be_bytes([body[2], body[3]]) as usize;
                    let topic = String::from_utf8_lossy(&body[4..4 + n]).into_owned();
                    heard.lock().unwrap().subscribed.push(topic);
                    stream
                        .write_all(&[0x90, 3, body[0], body[1], 0])
                        .await
                        .unwrap();
                }
                12 => stream.write_all(&[0xd0, 0]).await.unwrap(),
                14 => heard.lock().unwrap().goodbye = true,
                _ => {}
            }
        }
        tokio::select! {
            read = stream.read(&mut chunk) => match read {
                Ok(n) if n > 0 => buf.extend_from_slice(&chunk[..n]),
                _ => return,
            },
            Some((topic, payload)) = say.recv() => {
                let mut body = (topic.len() as u16).to_be_bytes().to_vec();
                body.extend_from_slice(topic.as_bytes());
                body.extend_from_slice(&payload);
                assert!(body.len() < 128, "one length byte is enough here");
                let mut packet = vec![0x30, body.len() as u8];
                packet.extend_from_slice(&body);
                if stream.write_all(&packet).await.is_err() {
                    return;
                }
            }
        }
    }
}

/// The Home Assistant link against a stand-in broker: Rollcall says it's
/// there and leaves a will for when it isn't, each sensor names that as its
/// availability, a sensor's topic becomes humidity readings and a scale's a
/// weigh-in, and the link works over TLS, checked or not.
#[tokio::test]
async fn the_mqtt_link_says_when_it_is_there_and_reads_sensors() {
    use rollcall::db::q;
    use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
    let pool = test_db().await;
    let st = state(pool.clone());
    let (app, me) = as_user_in(st.clone(), "alice").await;
    let me = me.replace('-', "");

    // An open spool by itself, and another in a dry box.
    let (_, alone) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Green", "#00ff00", 900.0)),
    )
    .await;
    let alone_id = alone["id"].as_str().unwrap().to_string();
    let (status, bx) = call(
        &app,
        Method::POST,
        "/locations",
        Some(json!({ "name": "Dry box" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{bx}");
    let box_id = bx["id"].as_str().unwrap().to_string();
    let (_, boxed) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Blue", "#0000ff", 900.0)),
    )
    .await;
    let boxed_id = boxed["id"].as_str().unwrap().to_string();
    for (id, location) in [(&alone_id, None), (&boxed_id, Some(&box_id))] {
        pool.run(
            q("UPDATE spools SET status = 'active', tare_weight_g = 200, location_id = $1 WHERE id = $2")
                .bind(location.map(|l| l.parse::<uuid::Uuid>().unwrap()))
                .bind(id.parse::<uuid::Uuid>().unwrap()),
        )
        .await
        .unwrap();
    }

    // The topics to listen to, checked.
    for bad in [
        json!({ "topic": "zigbee2mqtt/#", "kind": "humidity", "spool": alone_id }),
        json!({ "topic": "$SYS/broker/uptime", "kind": "humidity", "spool": alone_id }),
        json!({ "topic": "sensors/a", "kind": "humidity" }),
        json!({ "topic": "sensors/a", "kind": "humidity", "spool": alone_id, "location_id": box_id }),
        json!({ "topic": "sensors/a", "kind": "scale", "location_id": box_id }),
        json!({ "topic": "sensors/a", "kind": "pressure", "spool": alone_id }),
    ] {
        let (status, body) = call(&app, Method::POST, "/mqtt-inputs", Some(bad.clone())).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad} {body}");
    }
    let mut input_ids = Vec::new();
    for input in [
        json!({ "topic": "zigbee2mqtt/hygrometer", "kind": "humidity", "spool": alone_id }),
        json!({ "topic": "zigbee2mqtt/drybox", "kind": "humidity", "location_id": box_id }),
        json!({ "topic": "scale/shelf", "kind": "scale", "spool": alone_id }),
    ] {
        let (status, body) = call(&app, Method::POST, "/mqtt-inputs", Some(input)).await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
        input_ids.push(body["id"].as_str().unwrap().to_string());
    }
    let (_, listed) = call(&app, Method::GET, "/mqtt-inputs", None).await;
    assert_eq!(listed["broker"], false);
    assert_eq!(listed["inputs"].as_array().unwrap().len(), 3);
    assert_eq!(listed["inputs"][1]["target"], "Dry box");

    // A plain broker first. The link is running and idle, as on a server
    // whose admin now turns it on.
    st.notify.start(&st.events);
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    let plain = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = plain.local_addr().unwrap().port();
    let (status, i) = call(
        &app,
        Method::PUT,
        "/admin/integrations",
        Some(json!({
            "mqtt_enabled": true, "mqtt_host": "127.0.0.1", "mqtt_port": port,
            "mqtt_username": "rollcall", "mqtt_password": "pw"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{i}");
    assert_eq!(i["mqtt_tls"], "off");
    let heard: Arc<std::sync::Mutex<BrokerHeard>> = Default::default();
    let (say, said) = tokio::sync::mpsc::unbounded_channel();
    let (stream, _) = tokio::time::timeout(std::time::Duration::from_secs(10), plain.accept())
        .await
        .expect("Rollcall connects")
        .unwrap();
    tokio::spawn(fake_broker(stream, heard.clone(), said));
    let published = |heard: &Arc<std::sync::Mutex<BrokerHeard>>, topic: &str| -> Option<String> {
        let heard = heard.lock().unwrap();
        heard
            .published
            .iter()
            .rev()
            .find(|p| p.0 == topic)
            .map(|p| p.1.clone())
    };
    until("the sensors", || async {
        published(&heard, &format!("rollcall/{me}/state")).is_some()
    })
    .await;
    {
        let heard = heard.lock().unwrap();
        // Protocol name and level, then the flags: a retained will besides
        // the sign-in and a clean session.
        assert_eq!(heard.connect[7], 0x80 | 0x40 | 0x20 | 0x04 | 0x02);
        let text = String::from_utf8_lossy(&heard.connect);
        assert!(
            text.contains("rollcall/status") && text.contains("offline"),
            "{text}"
        );
        let mut topics = heard.subscribed.clone();
        topics.sort();
        assert_eq!(
            topics,
            [
                "scale/shelf",
                "zigbee2mqtt/drybox",
                "zigbee2mqtt/hygrometer"
            ]
        );
        // It says it's there before anything else.
        assert_eq!(
            heard.published[0],
            ("rollcall/status".into(), "online".into())
        );
    }
    let config: Value = serde_json::from_str(
        &published(
            &heard,
            &format!("homeassistant/sensor/rollcall_{me}/spools/config"),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(config["availability_topic"], "rollcall/status");
    let spool_config: Value = serde_json::from_str(
        &published(
            &heard,
            &format!(
                "homeassistant/sensor/rollcall_{me}/spool_{}/config",
                alone_id.replace('-', "")
            ),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(spool_config["availability_topic"], "rollcall/status");
    let (_, i) = call(&app, Method::GET, "/admin/integrations", None).await;
    assert_eq!(i["mqtt_status"], "connected");

    // A dryer added while connected is announced a few seconds later.
    let (status, dryer) = call(
        &app,
        Method::POST,
        "/dryers",
        Some(json!({ "name": "Sunlu S4", "slots": 2 })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{dryer}");
    let dryer_topic = format!(
        "homeassistant/binary_sensor/rollcall_{me}/dryer_{}_drying/config",
        dryer["id"].as_str().unwrap().replace('-', "")
    );
    until("the dryer's sensors", || async {
        published(&heard, &dryer_topic).is_some()
    })
    .await;

    // A hygrometer's message becomes a reading; the one in the box, a
    // reading for the spool there.
    let readings = |id: &str| {
        let app = app.clone();
        let uri = format!("/spools/{id}/humidity");
        async move { call(&app, Method::GET, &uri, None).await.1 }
    };
    say.send((
        "zigbee2mqtt/hygrometer".to_string(),
        br#"{"battery":97,"humidity":38.21,"temperature":22.4}"#.to_vec(),
    ))
    .unwrap();
    say.send(("zigbee2mqtt/drybox".to_string(), b"17".to_vec()))
        .unwrap();
    until("the readings", || async {
        readings(&alone_id).await.as_array().unwrap().len() == 1
            && readings(&boxed_id).await.as_array().unwrap().len() == 1
    })
    .await;
    let r = readings(&alone_id).await;
    assert_eq!(r[0]["humidity_pct"], 38.2);
    assert_eq!(r[0]["temperature_c"], 22.4);
    assert_eq!(r[0]["note"], "From MQTT");
    assert_eq!(readings(&boxed_id).await[0]["humidity_pct"], 17.0);
    // The same again a moment later isn't worth another line; nor is
    // something that isn't a reading.
    say.send(("zigbee2mqtt/hygrometer".to_string(), b"38.4".to_vec()))
        .unwrap();
    say.send(("zigbee2mqtt/drybox".to_string(), b"offline".to_vec()))
        .unwrap();
    // The scale: 1,012 g with the 200 g spool is 812 g of filament.
    say.send(("scale/shelf".to_string(), br#"{"weight":1012}"#.to_vec()))
        .unwrap();
    until("the weigh-in", || async {
        let (_, s) = call(&app, Method::GET, &format!("/spools/{alone_id}"), None).await;
        s["remaining_weight_g"] == 812.0
    })
    .await;
    assert_eq!(readings(&alone_id).await.as_array().unwrap().len(), 1);
    assert_eq!(readings(&boxed_id).await.as_array().unwrap().len(), 1);
    // What each message came to is written down after it is acted on, so
    // the weigh-in can show a moment before the scale's own line does.
    until("what the last message came to", || async {
        let (_, listed) = call(&app, Method::GET, "/mqtt-inputs", None).await;
        listed["inputs"][0]["last_result"] == "38.4%"
            && listed["inputs"][1]["last_result"] == "No number in that message."
            && listed["inputs"][2]["last_result"] == "1012 g on the scale"
    })
    .await;
    let (_, listed) = call(&app, Method::GET, "/mqtt-inputs", None).await;
    assert_eq!(listed["broker"], true);
    let result = |i: usize| {
        listed["inputs"][i]["last_result"]
            .as_str()
            .unwrap()
            .to_string()
    };
    assert_eq!(result(0), "38.4%");
    assert_eq!(result(1), "No number in that message.");
    assert_eq!(result(2), "1012 g on the scale");
    assert!(listed["inputs"][0]["last_seen_at"].is_string());

    // Over TLS, with the broker's own authority.
    let cert = rcgen::generate_simple_self_signed(vec!["localhost".into()]).unwrap();
    let acceptor = {
        let der = CertificateDer::from(cert.cert.der().to_vec());
        let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(cert.signing_key.serialize_der()));
        let config =
            rustls::ServerConfig::builder_with_provider(Arc::new(rollcall_link::tls::provider()))
                .with_safe_default_protocol_versions()
                .unwrap()
                .with_no_client_auth()
                .with_single_cert(vec![der], key)
                .unwrap();
        tokio_rustls::TlsAcceptor::from(Arc::new(config))
    };
    // The certificate as PEM, as an admin would paste it.
    let pem = {
        const ABC: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut b64 = String::new();
        for chunk in cert.cert.der().chunks(3) {
            let n =
                chunk.iter().fold(0u32, |n, b| (n << 8) | u32::from(*b)) << (8 * (3 - chunk.len()));
            for i in 0..4 {
                if i <= chunk.len() {
                    b64.push(ABC[(n >> (18 - 6 * i)) as usize & 63] as char);
                } else {
                    b64.push('=');
                }
            }
        }
        format!("-----BEGIN CERTIFICATE-----\n{b64}\n-----END CERTIFICATE-----\n")
    };
    let secure = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let secure_port = secure.local_addr().unwrap().port();
    let (status, bad) = call(
        &app,
        Method::PUT,
        "/admin/integrations",
        Some(json!({
            "mqtt_enabled": true, "mqtt_host": "localhost", "mqtt_port": secure_port,
            "mqtt_tls": "on", "mqtt_ca": "not a certificate"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}");
    let (status, bad) = call(
        &app,
        Method::PUT,
        "/admin/integrations",
        Some(json!({ "mqtt_enabled": true, "mqtt_host": "localhost", "mqtt_tls": "maybe" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}");
    let (status, i) = call(
        &app,
        Method::PUT,
        "/admin/integrations",
        Some(json!({
            "mqtt_enabled": true, "mqtt_host": "localhost", "mqtt_port": secure_port,
            "mqtt_username": "rollcall", "mqtt_tls": "on", "mqtt_ca": pem
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{i}");
    assert_eq!(i["mqtt_tls"], "on");
    assert_eq!(i["mqtt_password_set"], true, "left out keeps it");
    // The first broker is told Rollcall is leaving, in words, not by a will.
    until("the goodbye", || async { heard.lock().unwrap().goodbye }).await;
    assert_eq!(
        heard.lock().unwrap().published.last().unwrap(),
        &("rollcall/status".to_string(), "offline".to_string())
    );
    let secure_heard: Arc<std::sync::Mutex<BrokerHeard>> = Default::default();
    let (_say, said) = tokio::sync::mpsc::unbounded_channel();
    let (stream, _) = tokio::time::timeout(std::time::Duration::from_secs(10), secure.accept())
        .await
        .expect("Rollcall connects")
        .unwrap();
    let stream = acceptor.accept(stream).await.expect("the TLS handshake");
    tokio::spawn(fake_broker(stream, secure_heard.clone(), said));
    until("the sensors over TLS", || async {
        published(&secure_heard, &format!("rollcall/{me}/state")).is_some()
    })
    .await;
    assert_eq!(
        secure_heard.lock().unwrap().published[0],
        ("rollcall/status".into(), "online".into())
    );

    // Without its authority the certificate isn't trusted, and that's said.
    let (status, i) = call(
        &app,
        Method::PUT,
        "/admin/integrations",
        Some(json!({
            "mqtt_enabled": true, "mqtt_host": "localhost", "mqtt_port": secure_port,
            "mqtt_tls": "on", "mqtt_ca": ""
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{i}");
    assert_eq!(i["mqtt_ca"], Value::Null);
    let (stream, _) = tokio::time::timeout(std::time::Duration::from_secs(10), secure.accept())
        .await
        .expect("Rollcall connects")
        .unwrap();
    assert!(
        acceptor.accept(stream).await.is_err(),
        "it hangs up on a broker it can't check"
    );
    until("the reason", || async {
        let (_, i) = call(&app, Method::GET, "/admin/integrations", None).await;
        i["mqtt_status"]
            .as_str()
            .unwrap()
            .starts_with("error: TLS to the broker failed")
    })
    .await;

    // Told not to check, it encrypts and connects anyway.
    let (status, i) = call(
        &app,
        Method::PUT,
        "/admin/integrations",
        Some(json!({
            "mqtt_enabled": true, "mqtt_host": "localhost", "mqtt_port": secure_port,
            "mqtt_tls": "insecure"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{i}");
    let unchecked: Arc<std::sync::Mutex<BrokerHeard>> = Default::default();
    let (_say2, said) = tokio::sync::mpsc::unbounded_channel();
    let (stream, _) = tokio::time::timeout(std::time::Duration::from_secs(10), secure.accept())
        .await
        .expect("Rollcall connects")
        .unwrap();
    let stream = acceptor.accept(stream).await.expect("the TLS handshake");
    tokio::spawn(fake_broker(stream, unchecked.clone(), said));
    until("the sensors, unchecked", || async {
        published(&unchecked, "rollcall/status").is_some()
    })
    .await;

    // A topic taken away is no longer listened to.
    let (status, _) = call(
        &app,
        Method::DELETE,
        &format!("/mqtt-inputs/{}", input_ids[0]),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (bob, _) = as_user_in(st.clone(), "bob").await;
    let (status, _) = call(
        &bob,
        Method::DELETE,
        &format!("/mqtt-inputs/{}", input_ids[1]),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "another account's");
    st.events.close();
}

/// The notifier running as on a server: the sweep at start-up finds what's
/// already there, and a change is checked after it settles. The checks run
/// in their own task, apart from the one that hears about changes.
#[tokio::test]
async fn the_running_notifier_tells_what_it_finds_and_what_changes() {
    let pool = test_db().await;
    let st = state(pool.clone());
    let (app, _) = as_user_in(st.clone(), "alice").await;
    let (url, got) = webhook_receiver().await;
    let (status, channel) = call(
        &app,
        Method::POST,
        "/notifications/channels",
        Some(json!({ "kind": "webhook", "name": "Hook", "url": url })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{channel}");
    let low = |name: &str| {
        let body = new_spool(name, "#00ff00", 120.0);
        let app = app.clone();
        async move {
            let (status, spool) = call(&app, Method::POST, "/spools", Some(body)).await;
            assert_eq!(status, StatusCode::CREATED, "{spool}");
            spool["id"].as_str().unwrap().to_string()
        }
    };
    let told = |id: String| {
        let got = got.clone();
        move || {
            let got = got.clone();
            let id = id.clone();
            async move {
                got.lock().unwrap().iter().any(|g| {
                    g.1["event"] == "low_stock"
                        && g.1["items"]
                            .as_array()
                            .is_some_and(|items| items.iter().any(|i| i["id"] == id.as_str()))
                })
            }
        }
    };

    let first = low("Green").await;
    st.notify.start(&st.events);
    until("the sweep tells the spool that was low", told(first)).await;
    let second = low("Blue").await;
    until("the change is told", told(second)).await;
}

/// The Shop's orders: due and late, paid, moved on, from Etsy, and a payment
/// that's late, each told once, to everyone in the shop who asked.
#[tokio::test]
async fn orders_are_told_to_the_shops_people() {
    use rollcall::db::q;
    let pool = test_db().await;
    let st = state(pool.clone());
    let (alice, alice_id) = as_user_in(st.clone(), "alice").await;
    let (sam, sam_id) = as_user_in(st.clone(), "sam").await;
    let (bob, bob_id) = as_user_in(st.clone(), "bob").await;
    // Only an admin's channel may reach this machine, where the test listens.
    pool.run(q("UPDATE users SET role = 'admin', is_admin = $1").bind(true))
        .await
        .unwrap();
    let id = |s: &str| s.parse::<uuid::Uuid>().unwrap();
    let day = |n: i64| {
        (chrono::Utc::now() + chrono::Duration::days(n))
            .date_naive()
            .to_string()
    };
    let shop_on = |on: bool| {
        call(
            &alice,
            Method::PUT,
            "/orders/settings",
            Some(json!({ "enabled": on })),
        )
    };
    shop_on(true).await;
    let (status, e) = call(
        &alice,
        Method::POST,
        "/orders/invites",
        Some(json!({ "username": "sam", "role": "viewer" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{e}");
    let (status, e) = call(
        &sam,
        Method::POST,
        &format!("/orders/shop/invites/{alice_id}/accept"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{e}");

    let (url, got) = webhook_receiver().await;
    let (sam_url, sam_got) = webhook_receiver().await;
    let (bob_url, bob_got) = webhook_receiver().await;
    for (who, url) in [(&alice, &url), (&sam, &sam_url), (&bob, &bob_url)] {
        let (status, c) = call(
            who,
            Method::POST,
            "/notifications/channels",
            Some(json!({
                "kind": "webhook", "name": "Hook", "url": url,
                "on_low_stock": false, "on_print_pending": false, "on_drying_due": false,
                "events": ["order_status", "order_paid", "payment_late", "order_due", "etsy_order"]
            })),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{c}");
    }
    // What came since the last look, as (event, title, items, url).
    type Got = Arc<std::sync::Mutex<Vec<(HeaderMap, Value)>>>;
    let take = |got: &Got| -> Vec<Value> {
        std::mem::take(&mut *got.lock().unwrap())
            .into_iter()
            .map(|g| g.1)
            .collect()
    };
    let make = |body: Value| {
        let alice = alice.clone();
        async move {
            let mut b = json!({
                "status": "confirmed", "currency": "USD",
                "items": [{ "description": "Dragon", "quantity": 1, "unit_price": 35 }]
            });
            for (k, v) in body.as_object().unwrap() {
                b[k] = v.clone();
            }
            let (status, o) = call(&alice, Method::POST, "/orders", Some(b)).await;
            assert_eq!(status, StatusCode::CREATED, "{o}");
            o
        }
    };

    // Nothing due, late or paid: nothing to tell.
    let plain = make(json!({ "due_date": day(5), "payment_due_on": day(5) })).await;
    st.notify.scan(id(&alice_id)).await.unwrap();
    assert_eq!(take(&got), Vec::<Value>::new());

    // Due today, then late: told each time, once.
    let due = make(json!({ "due_date": day(0) })).await;
    let due_id = due["id"].as_str().unwrap().to_string();
    // A quote that's past its date isn't work.
    make(json!({ "status": "quote", "due_date": day(-9), "payment_due_on": day(-9) })).await;
    st.notify.scan(id(&alice_id)).await.unwrap();
    st.notify.scan(id(&alice_id)).await.unwrap();
    let told = take(&got);
    assert_eq!(told.len(), 1, "{told:?}");
    assert_eq!(told[0]["event"], "order_due");
    assert_eq!(told[0]["title"], "An order is due");
    assert_eq!(told[0]["items"][0]["kind"], "order");
    assert_eq!(told[0]["items"][0]["id"], due_id.as_str());
    assert_eq!(
        told[0]["items"][0]["detail"],
        format!("due {}", day(0)).as_str()
    );
    assert_eq!(
        told[0]["url"],
        format!("http://rollcall.test/shop/orders/{due_id}")
    );
    // Everyone in the shop is told, and nobody else.
    st.notify.scan(id(&sam_id)).await.unwrap();
    st.notify.scan(id(&bob_id)).await.unwrap();
    assert_eq!(take(&sam_got).len(), 1, "a viewer hears too");
    assert_eq!(take(&bob_got), Vec::<Value>::new());
    pool.run(
        q("UPDATE orders SET due_date = $1 WHERE id = $2")
            .bind((chrono::Utc::now() - chrono::Duration::days(3)).date_naive())
            .bind(id(&due_id)),
    )
    .await
    .unwrap();
    st.notify.scan(id(&alice_id)).await.unwrap();
    let told = take(&got);
    assert_eq!(told.len(), 1, "{told:?}");
    assert_eq!(
        told[0]["items"][0]["detail"],
        format!("was due {}", day(-3)).as_str()
    );

    // Moved on twice before a look: one thing to tell, the last move.
    let plain_id = plain["id"].as_str().unwrap().to_string();
    let path = format!("/orders/{plain_id}/status");
    for to in ["printing", "ready"] {
        let (status, o) = call(&alice, Method::POST, &path, Some(json!({ "status": to }))).await;
        assert_eq!(status, StatusCode::OK, "{o}");
    }
    st.notify.scan(id(&alice_id)).await.unwrap();
    st.notify.scan(id(&alice_id)).await.unwrap();
    let told = take(&got);
    assert_eq!(told.len(), 1, "{told:?}");
    assert_eq!(told[0]["event"], "order_status");
    assert_eq!(told[0]["items"][0]["detail"], "Printing → Ready, by alice");
    // And moved again: news again.
    call(
        &alice,
        Method::POST,
        &path,
        Some(json!({ "status": "pickup" })),
    )
    .await;
    st.notify.scan(id(&alice_id)).await.unwrap();
    assert_eq!(
        take(&got)[0]["items"][0]["detail"],
        "Ready → Pending pickup, by alice"
    );

    // A payment that's late, then paid.
    let owes = make(json!({ "payment_due_on": day(-3) })).await;
    let owes_id = owes["id"].as_str().unwrap().to_string();
    st.notify.scan(id(&alice_id)).await.unwrap();
    let told = take(&got);
    assert_eq!(told.len(), 1, "{told:?}");
    assert_eq!(told[0]["event"], "payment_late");
    assert_eq!(
        told[0]["items"][0]["detail"],
        format!("35.00 USD was to be paid by {}", day(-3)).as_str()
    );
    let pay = |amount: i32| {
        let (alice, owes_id) = (alice.clone(), owes_id.clone());
        async move {
            let (status, o) = call(
                &alice,
                Method::POST,
                &format!("/orders/{owes_id}/payments"),
                Some(json!({ "amount": amount })),
            )
            .await;
            assert!(status.is_success(), "{o}");
        }
    };
    pay(10).await;
    st.notify.scan(id(&alice_id)).await.unwrap();
    assert_eq!(take(&got), Vec::<Value>::new(), "part of it isn't paid");
    pay(25).await;
    st.notify.scan(id(&alice_id)).await.unwrap();
    st.notify.scan(id(&alice_id)).await.unwrap();
    let told = take(&got);
    assert_eq!(told.len(), 1, "{told:?}");
    assert_eq!(told[0]["event"], "order_paid");
    assert_eq!(told[0]["items"][0]["detail"], "35.00 USD");

    // From Etsy or WooCommerce, paid as it comes in: one thing to tell. One
    // from long ago, read as the shop is connected, isn't news.
    let mut came = Vec::new();
    for (from, ordered) in [("Etsy", 0), ("WooCommerce", 0), ("Etsy", -30)] {
        let o = make(json!({
            "source": from, "external_ref": ordered.to_string(),
            "ordered_on": day(ordered), "paid": true
        }))
        .await;
        pool.run(
            q("UPDATE shop_history SET via = $2, actor_id = NULL WHERE entity_id = $1")
                .bind(id(o["id"].as_str().unwrap()))
                .bind(from),
        )
        .await
        .unwrap();
        came.push(o["id"].as_str().unwrap().to_string());
    }
    st.notify.scan(id(&alice_id)).await.unwrap();
    let told = take(&got);
    assert_eq!(told.len(), 1, "{told:?}");
    assert_eq!(told[0]["event"], "etsy_order");
    assert_eq!(told[0]["title"], "2 new online orders came in");
    let mut items = told[0]["items"].as_array().unwrap().clone();
    items.sort_by_key(|i| i["detail"].to_string());
    assert_eq!(items.len(), 2);
    for (i, from) in ["Etsy", "WooCommerce"].into_iter().enumerate() {
        assert_eq!(items[i]["id"], came[i].as_str());
        let detail = items[i]["detail"].as_str().unwrap();
        assert!(detail.ends_with(&format!("from {from}")), "{detail}");
    }

    // With the Shop off, its orders are nobody's news.
    make(json!({ "due_date": day(0) })).await;
    shop_on(false).await;
    st.notify.scan(id(&alice_id)).await.unwrap();
    assert_eq!(take(&got), Vec::<Value>::new());

    // A change one of them makes reaches the others at once, not at the
    // next sweep.
    shop_on(true).await;
    st.notify.start(&st.events);
    let heard = |event: &'static str, detail: &'static str| {
        let got = sam_got.clone();
        move || {
            let got = got.clone();
            async move {
                got.lock().unwrap().iter().any(|g| {
                    g.1["event"] == event
                        && g.1["items"].as_array().is_some_and(|items| {
                            items
                                .iter()
                                .any(|i| i["detail"].as_str().is_some_and(|d| d.contains(detail)))
                        })
                })
            }
        }
    };
    until("the sweep", heard("order_status", "Pending pickup")).await;
    call(
        &alice,
        Method::POST,
        &path,
        Some(json!({ "status": "completed" })),
    )
    .await;
    until("sam hears of it", heard("order_status", "→ Completed")).await;
}
