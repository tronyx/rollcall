//! Printer connections other than Bambu Lab: Klipper (Moonraker over HTTP and its WebSocket), PrusaLink, OctoPrint, and a nozzle per tool.

use super::*;
use rollcall::net::Reach;

/// A Moonraker that serves a print history the test changes as it goes.
pub(crate) mod sim_moonraker {
    use axum::{
        Json, Router,
        extract::{Path, State},
        http::{HeaderMap, StatusCode},
        response::{IntoResponse, Response},
        routing::get,
    };
    use serde_json::{Value, json};
    use std::sync::{Arc, Mutex};

    #[derive(Clone, Default)]
    pub struct Printer {
        /// Newest first, as Moonraker sends them.
        pub jobs: Arc<Mutex<Vec<Value>>>,
        pub state: Arc<Mutex<String>>,
        pub gcode: Arc<Mutex<String>>,
        /// How many of the next downloads fail.
        pub down: Arc<Mutex<u32>>,
        /// Klipper's `exclude_object` status, when it has one.
        pub exclude: Arc<Mutex<Value>>,
        /// How many times the status was asked for.
        pub queries: Arc<Mutex<u32>>,
    }

    fn denied(h: &HeaderMap) -> Option<Response> {
        (h.get("x-api-key").and_then(|v| v.to_str().ok()) != Some("secret-key"))
            .then(|| StatusCode::UNAUTHORIZED.into_response())
    }

    pub async fn start(p: Printer) -> u16 {
        let app = Router::new()
            .route(
                "/printer/objects/list",
                get(|h: HeaderMap| async move {
                    denied(&h).unwrap_or_else(|| {
                        Json(json!({"result": {"objects":
                            ["webhooks", "extruder", "extruder1", "extruder_stepper x", "print_stats"]}}))
                        .into_response()
                    })
                }),
            )
            .route(
                "/printer/objects/query",
                get(|State(p): State<Printer>, h: HeaderMap| async move {
                    denied(&h).unwrap_or_else(|| {
                        let state = p.state.lock().unwrap().clone();
                        let mut status = json!({
                            "print_stats": {"state": state, "filename": "Gear.gcode"},
                            "virtual_sdcard": {"progress": 0.5}});
                        let exclude = p.exclude.lock().unwrap().clone();
                        *p.queries.lock().unwrap() += 1;
                        if !exclude.is_null() {
                            status["exclude_object"] = exclude;
                        }
                        Json(json!({"result": {"eventtime": 1.0, "status": status}}))
                            .into_response()
                    })
                }),
            )
            .route(
                "/server/history/list",
                get(|State(p): State<Printer>, h: HeaderMap| async move {
                    denied(&h).unwrap_or_else(|| {
                        let jobs = p.jobs.lock().unwrap().clone();
                        Json(json!({"result": {"count": jobs.len(), "jobs": jobs}}))
                            .into_response()
                    })
                }),
            )
            .route(
                "/server/files/gcodes/{*path}",
                get(
                    |State(p): State<Printer>, Path(path): Path<String>, h: HeaderMap| async move {
                        denied(&h).unwrap_or_else(|| {
                            if path == "parts/Clip 2.gcode" {
                                let mut down = p.down.lock().unwrap();
                                if *down > 0 {
                                    *down -= 1;
                                    return StatusCode::INTERNAL_SERVER_ERROR.into_response();
                                }
                                p.gcode.lock().unwrap().clone().into_response()
                            } else {
                                StatusCode::NOT_FOUND.into_response()
                            }
                        })
                    },
                ),
            )
            .with_state(p);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        port
    }
}

#[tokio::test]
async fn prints_from_a_klipper_printer() {
    use rollcall::connect::moonraker;
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    let owner = rollcall::repo::accounts::find_by_username(&pool, "tester")
        .await
        .unwrap()
        .unwrap()
        .id;
    let mut ids = Vec::new();
    for (name, hex) in [("Red", "#ff0000"), ("Blue", "#0000ff")] {
        let (_, s) = call(
            &app,
            Method::POST,
            "/spools",
            Some(new_spool(name, hex, 900.0)),
        )
        .await;
        ids.push(s["id"].as_str().unwrap().to_string());
    }
    let (_, printer) = call(
        &app,
        Method::POST,
        "/printers",
        Some(json!({"name": "Voron"})),
    )
    .await;
    let printer_id = printer["id"].as_str().unwrap().to_string();
    // No serial or key needed; saved off, the test runs it itself.
    let (status, body) = call(
        &app,
        Method::PUT,
        &format!("/printers/{printer_id}/connection"),
        Some(
            json!({"connector_id": null, "kind": "moonraker", "host": "127.0.0.1", "enabled": false}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["kind"], "moonraker");
    for (tool, id) in ids.iter().enumerate() {
        let (status, _) = call(
            &app,
            Method::PUT,
            &format!("/printers/{printer_id}/slots/{tool}"),
            Some(json!({"spool_id": id})),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
    }

    let sim = sim_moonraker::Printer::default();
    *sim.state.lock().unwrap() = "standby".into();
    // A print from before Rollcall was connected isn't logged.
    sim.jobs.lock().unwrap().push(json!({
        "job_id": "000001", "filename": "Old.gcode", "exists": true, "status": "completed",
        "filament_used": 100.0, "metadata": {"filament_weights": [50.0]}}));
    *sim.gcode.lock().unwrap() = "; generated by PrusaSlicer 2.8.1 on 2026-11-30\n\
        G1 X1\n; filament used [g] = 8.00\n; prusaslicer_config = begin\n\
        ; filament_type = PETG\n; prusaslicer_config = end\n"
        .into();
    let port = sim_moonraker::start(sim.clone()).await;
    let target = |key: &str| moonraker::Target {
        base: moonraker::base_url(&format!("127.0.0.1:{port}")),
        api_key: Some(key.into()),
        every: std::time::Duration::from_millis(50),
        dial: Reach::Anywhere.into(),
    };

    // A wrong key is turned away, in words the person can act on.
    let wrong = moonraker::Client::new(target("nope")).status().await;
    assert!(matches!(wrong, Err(moonraker::Error::Denied)));
    // An owner who may not reach the local network doesn't get through by
    // name: the address is checked as the client connects.
    let refused = moonraker::Client::new(moonraker::Target {
        base: moonraker::base_url(&format!("localhost:{port}")),
        dial: Reach::Public.into(),
        ..target("nope")
    })
    .status()
    .await;
    assert!(
        matches!(
            refused,
            Err(moonraker::Error::Unreachable(_) | moonraker::Error::Other(_))
        ),
        "{refused:?}"
    );

    let live = Arc::new(tokio::sync::RwLock::new(rollcall::models::Live::default()));
    let task = tokio::spawn(rollcall::connect::follow_moonraker(
        pool.clone(),
        Default::default(),
        printer_id.parse().unwrap(),
        owner,
        target("secret-key"),
        live.clone(),
    ));
    let prints = || {
        let app = app.clone();
        async move { call(&app, Method::GET, "/prints", None).await.1 }
    };
    for _ in 0..100 {
        if live.read().await.state == rollcall::models::LinkState::Online {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    {
        let l = live.read().await;
        assert_eq!(
            l.state,
            rollcall::models::LinkState::Online,
            "{:?}",
            l.message
        );
        assert_eq!(l.trays.len(), 2);
        assert_eq!(l.trays[1].label, "Tool T1");
    }
    assert_eq!(prints().await, json!([]));

    // A two-color print runs and finishes.
    *sim.state.lock().unwrap() = "printing".into();
    let gear = json!({
        "job_id": "000002", "filename": "Gear.gcode", "exists": true, "status": "in_progress",
        "filament_used": 0.0, "metadata": {"slicer": "OrcaSlicer", "slicer_version": "2.3.1",
            "filament_weights": [10.0, 2.5], "filament_type": "PLA;PETG",
            "filament_colors": ["#FF0000", "#0000FF"], "filament_total": 5000.0,
            "estimated_time": 1108}});
    sim.jobs.lock().unwrap().insert(0, gear.clone());
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    assert_eq!(live.read().await.progress, Some(50));
    // Half of the slicer's time is left.
    assert_eq!(live.read().await.telemetry.remaining_s, Some(554));
    assert_eq!(prints().await, json!([]));
    {
        let mut jobs = sim.jobs.lock().unwrap();
        jobs[0]["status"] = json!("completed");
        jobs[0]["filament_used"] = json!(5000.0);
    }
    *sim.state.lock().unwrap() = "complete".into();
    // A print cancelled a quarter of the way, with no weights in the
    // metadata: the G-code itself says 8 g.
    sim.jobs.lock().unwrap().insert(
        0,
        json!({"job_id": "000003", "filename": "parts/Clip 2.gcode", "exists": true,
            "status": "cancelled", "filament_used": 250.0,
            "metadata": {"filament_total": 1000.0}}),
    );
    let mut list = json!([]);
    for _ in 0..100 {
        list = prints().await;
        if list.as_array().unwrap().len() >= 2 && list[0]["slots"][0]["status"] == "logged" {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    let list = prints().await;
    assert_eq!(list.as_array().unwrap().len(), 2, "{list}");
    let clip = &list[0];
    assert_eq!(clip["name"], "Clip 2 (stopped at 25%)");
    assert_eq!(clip["slicer"], "PrusaSlicer 2.8.1");
    assert_eq!(clip["slots"][0]["grams"].as_f64(), Some(2.0));
    assert_eq!(clip["slots"][0]["spool_id"], ids[0].as_str());
    let gear = &list[1];
    assert_eq!(gear["name"], "Gear");
    assert_eq!(gear["printer_name"], "Voron");
    assert_eq!(gear["slicer"], "OrcaSlicer 2.3.1");
    assert_eq!(gear["slots"][1]["spool_id"], ids[1].as_str());
    assert_eq!(gear["slots"][1]["status"], "logged");
    let (_, blue) = call(&app, Method::GET, &format!("/spools/{}", ids[1]), None).await;
    assert_eq!(blue["remaining_weight_g"].as_f64(), Some(897.5));
    let (_, red) = call(&app, Method::GET, &format!("/spools/{}", ids[0]), None).await;
    assert_eq!(red["remaining_weight_g"].as_f64(), Some(888.0));
    assert!(live.read().await.message.is_none());

    // Its file can't be read for a moment: the print isn't given up on, and
    // is logged, once, when the download works.
    let clip = |id: &str| {
        json!({"job_id": id, "filename": "parts/Clip 2.gcode", "exists": true,
            "status": "completed", "filament_used": 1000.0,
            "metadata": {"filament_total": 1000.0}})
    };
    *sim.down.lock().unwrap() = 2;
    sim.jobs.lock().unwrap().insert(0, clip("000004"));
    // Waits for it to be logged, not only listed: the slot is pending until
    // the file is read, which takes a moment longer on a slow database.
    for _ in 0..200 {
        let list = prints().await;
        if list.as_array().unwrap().len() >= 3 && list[0]["slots"][0]["status"] == "logged" {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    let list = prints().await;
    assert_eq!(list.as_array().unwrap().len(), 3, "{list}");
    assert_eq!(list[0]["name"], "Clip 2");
    assert_eq!(list[0]["slots"][0]["status"], "logged");
    assert_eq!(*sim.down.lock().unwrap(), 0);
    let (_, red) = call(&app, Method::GET, &format!("/spools/{}", ids[0]), None).await;
    assert_eq!(red["remaining_weight_g"].as_f64(), Some(880.0));
    assert!(live.read().await.message.is_none());
    // It never works: after three tries the card says why, the print is
    // left, and the one after it is logged all the same.
    *sim.down.lock().unwrap() = 50;
    sim.jobs.lock().unwrap().insert(0, clip("000005"));
    for _ in 0..100 {
        if live.read().await.message.is_some() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    assert_eq!(*sim.down.lock().unwrap(), 47, "three tries, no more");
    let message = live.read().await.message.clone().unwrap_or_default();
    assert!(message.contains("Couldn't download"), "{message}");
    assert_eq!(prints().await.as_array().unwrap().len(), 3);
    *sim.down.lock().unwrap() = 0;
    // The file Klipper has loaded has three objects, one excluded.
    *sim.exclude.lock().unwrap() = json!({
        "objects": [{"name": "GEAR_1"}, {"name": "GEAR_2"}, {"name": "GEAR_3"}],
        "excluded_objects": ["GEAR_3"]});
    // Rollcall asks for the status, then the history: wait for a status
    // asked after this one, so the look that finds the job has the objects.
    let asked = *sim.queries.lock().unwrap();
    for _ in 0..200 {
        if *sim.queries.lock().unwrap() >= asked + 2 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    sim.jobs.lock().unwrap().insert(
        0,
        json!({"job_id": "000006", "filename": "Gear.gcode", "exists": true,
            "status": "completed", "filament_used": 900.0,
            "metadata": {"filament_weights": [3.0], "filament_total": 900.0}}),
    );
    // Waits for it to be logged, not only listed, as above, and for the
    // card's note to clear, which happens once the whole pass is done.
    for _ in 0..200 {
        let list = prints().await;
        if list.as_array().unwrap().len() >= 4
            && list[0]["slots"][0]["status"] == "logged"
            && live.read().await.message.is_none()
        {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    let list = prints().await;
    assert_eq!(list.as_array().unwrap().len(), 4, "{list}");
    assert_eq!(list[0]["name"], "Gear");
    // Asked over HTTP, the objects come too: two left, one skipped.
    assert_eq!(list[0]["objects"], 2, "{list}");
    assert_eq!(list[0]["pieces"], Value::Null, "{list}");
    assert_eq!(list[0]["objects_skipped"], 1, "{list}");
    // The slicer's total went through, so no grams less to tell.
    assert_eq!(list[0]["skipped_grams"], Value::Null, "{list}");
    let (_, red) = call(&app, Method::GET, &format!("/spools/{}", ids[0]), None).await;
    assert_eq!(red["remaining_weight_g"].as_f64(), Some(877.0));
    assert!(live.read().await.message.is_none());
    task.abort();

    // An API key is kept when it's left out, but never carried over to
    // another kind of printer.
    let save = |body: Value| {
        let (app, path) = (app.clone(), format!("/printers/{printer_id}/connection"));
        async move { call(&app, Method::PUT, &path, Some(body)).await }
    };
    let (_, body) = save(
        json!({"connector_id": null, "kind": "moonraker", "host": "voron.local", "secret": "k",
        "enabled": false}),
    )
    .await;
    assert_eq!(body["has_secret"], true);
    let (_, body) = save(
        json!({"connector_id": null, "kind": "moonraker", "host": "voron.local", "enabled": false}),
    )
    .await;
    assert_eq!(body["has_secret"], true);
    let (status, _) = save(
        json!({"connector_id": null, "kind": "bambu", "host": "10.0.0.2", "serial": "01S",
        "enabled": false}),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (_, body) = save(
        json!({"connector_id": null, "kind": "bambu", "host": "10.0.0.2", "serial": "01S",
        "secret": "12345678", "enabled": false}),
    )
    .await;
    assert_eq!(body["kind"], "bambu");
    let (_, body) = save(
        json!({"connector_id": null, "kind": "moonraker", "host": "voron.local", "enabled": false}),
    )
    .await;
    assert_eq!(body["has_secret"], false);

    // Nor is it sent to a new address: changing the address drops the key
    // unless it is entered again with it.
    let (_, body) = save(
        json!({"connector_id": null, "kind": "moonraker", "host": "voron.local", "secret": "k",
        "enabled": false}),
    )
    .await;
    assert_eq!(body["has_secret"], true);
    let (_, body) = save(
        json!({"connector_id": null, "kind": "moonraker", "host": " VORON.local ", "enabled": false}),
    )
    .await;
    assert_eq!(
        body["has_secret"], true,
        "the same address, written differently"
    );
    let (_, body) =
        save(json!({"connector_id": null, "kind": "moonraker", "host": "elsewhere.example", "enabled": false})).await;
    assert_eq!(body["host"], "elsewhere.example");
    assert_eq!(body["has_secret"], false, "{body}");
    let (_, body) = save(
        json!({"connector_id": null, "kind": "moonraker", "host": "voron.local:7125", "secret": "k2",
        "enabled": false}),
    )
    .await;
    assert_eq!(body["has_secret"], true);
    // A printer that needs its secret says so when the address changes.
    let (_, body) = save(
        json!({"connector_id": null, "kind": "prusalink", "host": "mk4.local", "secret": "pw",
        "enabled": false}),
    )
    .await;
    assert_eq!(body["has_secret"], true);
    let (status, body) = save(
        json!({"connector_id": null, "kind": "prusalink", "host": "10.0.0.9", "enabled": false}),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    let (_, body) = save(
        json!({"connector_id": null, "kind": "prusalink", "host": "mk4.local", "enabled": false}),
    )
    .await;
    assert_eq!(body["has_secret"], true, "refused, so nothing changed");
}

/// A Prusa printer's PrusaLink, behind HTTP Digest sign-in.
pub(crate) mod sim_prusalink {
    use axum::{
        Json, Router,
        extract::State,
        http::{HeaderMap, StatusCode, header},
        response::{IntoResponse, Response},
        routing::get,
    };
    use md5::{Digest, Md5};
    use serde_json::{Value, json};
    use std::sync::{Arc, Mutex};

    #[derive(Clone, Default)]
    pub struct Printer {
        pub state: Arc<Mutex<String>>,
        /// The job, with `progress`; `null` between jobs.
        pub job: Arc<Mutex<Value>>,
        pub file: Arc<Mutex<Vec<u8>>>,
    }

    fn md5(s: &str) -> String {
        Md5::digest(s.as_bytes())
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    }

    /// Checks the Digest answer for `maker` / `pw`.
    fn denied(h: &HeaderMap, method: &str) -> Option<Response> {
        let auth = h
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default();
        let field = |k: &str| {
            auth.split(", ").find_map(|p| {
                p.trim_start_matches("Digest ")
                    .strip_prefix(&format!("{k}="))
                    .map(|v| v.trim_matches('"').to_string())
            })
        };
        let ok = (|| {
            let (uri, nc, cnonce) = (field("uri")?, field("nc")?, field("cnonce")?);
            let ha1 = md5("maker:Printer API:pw");
            let ha2 = md5(&format!("{method}:{uri}"));
            let want = md5(&format!("{ha1}:4f5e:{nc}:{cnonce}:auth:{ha2}"));
            Some(field("username")? == "maker" && field("response")? == want)
        })()
        .unwrap_or(false);
        (!ok).then(|| {
            (
                StatusCode::UNAUTHORIZED,
                [(
                    header::WWW_AUTHENTICATE,
                    r#"Digest realm="Printer API", nonce="4f5e", qop="auth", algorithm=MD5"#,
                )],
                // A page about signing in, far longer than Rollcall reads:
                // it is still coming when the signed-in request is made.
                "Unauthorized\n".repeat(96 * 1024),
            )
                .into_response()
        })
    }

    /// A binary G-code file with its metadata stored plainly.
    pub fn bgcode(grams: &str) -> Vec<u8> {
        let mut f = b"GCDE".to_vec();
        f.extend(1u32.to_le_bytes());
        f.extend(0u16.to_le_bytes());
        for (kind, data) in [
            (0u16, "Producer=PrusaSlicer 2.9.0\n".to_string()),
            (4, format!("filament used [g]={grams}\n")),
            (
                2,
                "filament_type=PETG\nfilament_settings_id=\"Prusament PETG\"\n".into(),
            ),
            (1, "G1 X1\n".into()),
        ] {
            f.extend(kind.to_le_bytes());
            f.extend(0u16.to_le_bytes());
            f.extend((data.len() as u32).to_le_bytes());
            f.extend(0u16.to_le_bytes());
            f.extend(data.as_bytes());
        }
        f
    }

    pub async fn start(p: Printer) -> u16 {
        let app = Router::new()
            .route(
                "/api/v1/status",
                get(|State(p): State<Printer>, h: HeaderMap| async move {
                    denied(&h, "GET").unwrap_or_else(|| {
                        let job = p.job.lock().unwrap().clone();
                        let state = p.state.lock().unwrap().clone();
                        let mut v = json!({"printer": {"state": state, "temp_nozzle": 215.0}});
                        if !job.is_null() {
                            v["job"] = json!({"id": job["id"], "progress": job["progress"]});
                        }
                        Json(v).into_response()
                    })
                }),
            )
            .route(
                "/api/v1/job",
                get(|State(p): State<Printer>, h: HeaderMap| async move {
                    denied(&h, "GET").unwrap_or_else(|| {
                        let job = p.job.lock().unwrap().clone();
                        if job.is_null() {
                            StatusCode::NO_CONTENT.into_response()
                        } else {
                            Json(job).into_response()
                        }
                    })
                }),
            )
            .route(
                "/api/v1/info",
                get(|h: HeaderMap| async move {
                    denied(&h, "GET").unwrap_or_else(|| Json(json!({"mmu": false})).into_response())
                }),
            )
            .route(
                "/usb/HOOK~1.BGC",
                get(|State(p): State<Printer>, h: HeaderMap| async move {
                    denied(&h, "GET")
                        .unwrap_or_else(|| p.file.lock().unwrap().clone().into_response())
                }),
            )
            .with_state(p);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        port
    }
}

#[tokio::test]
async fn prints_from_a_prusa_printer() {
    use rollcall::connect::{http, prusalink};
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    let owner = rollcall::repo::accounts::find_by_username(&pool, "tester")
        .await
        .unwrap()
        .unwrap()
        .id;
    let (_, orange) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Orange", "#ff8000", 1000.0)),
    )
    .await;
    let orange_id = orange["id"].as_str().unwrap().to_string();
    let (_, printer) = call(
        &app,
        Method::POST,
        "/printers",
        Some(json!({"name": "MK4S"})),
    )
    .await;
    let printer_id = printer["id"].as_str().unwrap().to_string();
    // A password is needed.
    let path = format!("/printers/{printer_id}/connection");
    let (status, _) = call(
        &app,
        Method::PUT,
        &path,
        Some(json!({"connector_id": null, "kind": "prusalink", "host": "127.0.0.1", "username": "maker"})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, body) = call(
        &app,
        Method::PUT,
        &path,
        Some(
            json!({"connector_id": null, "kind": "prusalink", "host": "127.0.0.1", "username": "maker",
            "secret": "pw", "enabled": false}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["username"], "maker");
    call(
        &app,
        Method::PUT,
        &format!("/printers/{printer_id}/slots/0"),
        Some(json!({"spool_id": orange_id})),
    )
    .await;

    let sim = sim_prusalink::Printer::default();
    *sim.state.lock().unwrap() = "IDLE".into();
    *sim.file.lock().unwrap() = sim_prusalink::bgcode("9.50");
    let port = sim_prusalink::start(sim.clone()).await;
    let target = |pass: &str| prusalink::Target {
        base: http::base_url(&format!("127.0.0.1:{port}"), None),
        username: Some("maker".into()),
        secret: Some(pass.into()),
        every: std::time::Duration::from_millis(50),
        dial: Reach::Anywhere.into(),
    };
    let wrong = prusalink::Client::new(target("nope")).status().await;
    assert!(matches!(wrong, Err(http::Error::Denied)), "{wrong:?}");

    let live = Arc::new(tokio::sync::RwLock::new(rollcall::models::Live::default()));
    let task = tokio::spawn(rollcall::connect::follow_prusalink(
        pool.clone(),
        Default::default(),
        printer_id.parse().unwrap(),
        owner,
        target("pw"),
        live.clone(),
    ));
    let prints = || {
        let app = app.clone();
        async move { call(&app, Method::GET, "/prints", None).await.1 }
    };
    let wait_for = |n: usize| async move {
        // Listed a moment before its slots come off the spools.
        for _ in 0..100 {
            let p = prints().await;
            if p.as_array().unwrap().len() >= n && p[0]["slots"][0]["status"] == "logged" {
                return p;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        panic!("no print logged");
    };
    let pause = || tokio::time::sleep(std::time::Duration::from_millis(250));
    // Waits up to 5 seconds for the printer's live state to match, since a
    // busy CI runner can take longer than one poll.
    macro_rules! settle {
        ($cond:expr) => {{
            for _ in 0..100 {
                let l = live.read().await;
                if $cond(&*l) {
                    break;
                }
                drop(l);
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            }
        }};
    }
    settle!(|l: &rollcall::models::Live| l.state == rollcall::models::LinkState::Online);
    assert_eq!(
        live.read().await.state,
        rollcall::models::LinkState::Online,
        "{:?}",
        live.read().await.message
    );

    // A print whose metadata PrusaLink doesn't have: the grams come from
    // the binary G-code file.
    *sim.job.lock().unwrap() = json!({"id": 7, "state": "PRINTING", "progress": 10.0,
        "time_printing": 60, "file": {"name": "HOOK~1.BGC", "display_name": "Hook.bgcode",
        "path": "/usb", "m_timestamp": 1, "refs": {"download": "/usb/HOOK~1.BGC"}}});
    *sim.state.lock().unwrap() = "PRINTING".into();
    settle!(
        |l: &rollcall::models::Live| l.job.as_deref() == Some("Hook") && l.progress == Some(10)
    );
    {
        let l = live.read().await;
        assert_eq!(l.job.as_deref(), Some("Hook"));
        assert_eq!(l.progress, Some(10));
        assert_eq!(l.trays.len(), 1);
        assert_eq!(l.trays[0].label, "Extruder");
    }
    {
        let mut job = sim.job.lock().unwrap();
        job["state"] = json!("FINISHED");
        job["progress"] = json!(100.0);
    }
    *sim.state.lock().unwrap() = "FINISHED".into();
    let list = wait_for(1).await;
    assert_eq!(list[0]["name"], "Hook");
    assert_eq!(list[0]["slicer"], "PrusaSlicer 2.9.0");
    assert_eq!(list[0]["printer_name"], "MK4S");
    assert_eq!(list[0]["slots"][0]["spool_id"], orange_id.as_str());
    assert_eq!(list[0]["slots"][0]["status"], "logged");

    // One stopped halfway, with the grams in PrusaLink's metadata.
    *sim.job.lock().unwrap() = json!({"id": 8, "state": "PRINTING", "progress": 20.0,
        "time_printing": 60, "file": {"name": "CUBE~1.BGC", "display_name": "Cube.bgcode",
        "path": "/usb", "m_timestamp": 2, "refs": {"download": "/usb/CUBE~1.BGC"},
        "meta": {"filament used [g]": 3.0, "filament_type": "PETG"}}});
    *sim.state.lock().unwrap() = "PRINTING".into();
    settle!(|l: &rollcall::models::Live| l.progress == Some(20));
    {
        let mut job = sim.job.lock().unwrap();
        job["progress"] = json!(50.0);
    }
    // The 50% has to be seen before it stops, for the share it took.
    settle!(|l: &rollcall::models::Live| l.progress == Some(50));
    {
        let mut job = sim.job.lock().unwrap();
        job["state"] = json!("STOPPED");
    }
    *sim.state.lock().unwrap() = "STOPPED".into();
    let list = wait_for(2).await;
    assert_eq!(list[0]["name"], "Cube (stopped at 50%)");
    assert_eq!(list[0]["slots"][0]["grams"].as_f64(), Some(1.5));
    // Staying stopped, or going idle, logs nothing more.
    *sim.job.lock().unwrap() = Value::Null;
    *sim.state.lock().unwrap() = "IDLE".into();
    pause().await;
    assert_eq!(prints().await.as_array().unwrap().len(), 2);
    let (_, spool) = call(&app, Method::GET, &format!("/spools/{orange_id}"), None).await;
    assert_eq!(spool["remaining_weight_g"].as_f64(), Some(989.0));
    assert!(live.read().await.message.is_none());
    task.abort();
}

pub(crate) mod sim_octoprint {
    use axum::{
        Json, Router,
        extract::State,
        http::{HeaderMap, StatusCode},
        response::{IntoResponse, Response},
        routing::get,
    };
    use serde_json::{Value, json};
    use std::sync::{Arc, Mutex};

    #[derive(Clone, Default)]
    pub struct Printer {
        /// What `/api/job` answers.
        pub job: Arc<Mutex<Value>>,
        /// False while OctoPrint has no printer on its serial port.
        pub connected: Arc<Mutex<bool>>,
    }

    fn denied(h: &HeaderMap) -> Option<Response> {
        (h.get("x-api-key").and_then(|v| v.to_str().ok()) != Some("octo-key"))
            .then(|| StatusCode::FORBIDDEN.into_response())
    }

    /// The job as OctoPrint reports it: its state, the file, how far it
    /// got, and the filament its analysis found for each tool.
    pub fn job(state: &str, path: Option<&str>, completion: Option<f64>, filament: Value) -> Value {
        json!({
            "job": {
                "file": {"name": path.map(|p| p.rsplit('/').next().unwrap()), "path": path,
                         "origin": path.map(|_| "local"), "size": 1468987, "date": 1378847754},
                "estimatedPrintTime": 8811,
                "filament": filament,
                "user": "tester"
            },
            "progress": {"completion": completion, "filepos": 337942, "printTime": 276,
                         "printTimeLeft": 912},
            "state": state
        })
    }

    pub async fn start(p: Printer) -> u16 {
        let app = Router::new()
            .route(
                "/api/job",
                get(|State(p): State<Printer>, h: HeaderMap| async move {
                    denied(&h)
                        .unwrap_or_else(|| Json(p.job.lock().unwrap().clone()).into_response())
                }),
            )
            .route(
                "/api/printer",
                get(|State(p): State<Printer>, h: HeaderMap| async move {
                    denied(&h).unwrap_or_else(|| {
                        if !*p.connected.lock().unwrap() {
                            return (StatusCode::CONFLICT, "Printer is not operational")
                                .into_response();
                        }
                        let state = p.job.lock().unwrap()["state"].clone();
                        Json(json!({"state": {"text": state, "flags": {"operational": true}}}))
                            .into_response()
                    })
                }),
            )
            .route(
                "/api/printerprofiles",
                get(|h: HeaderMap| async move {
                    denied(&h).unwrap_or_else(|| {
                        Json(json!({"profiles": {
                            "_default": {"id": "_default", "name": "Default", "current": false,
                                         "default": true, "extruder": {"count": 1}},
                            "idex": {"id": "idex", "name": "IDEX", "current": true,
                                     "default": false, "extruder": {"count": 2}}}}))
                        .into_response()
                    })
                }),
            )
            .with_state(p);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        port
    }
}

/// A printer followed through OctoPrint: its prints are logged with grams
/// worked out from OctoPrint's analysis and the filament on the tool, and
/// wait for their grams where that can't be done.
#[tokio::test]
async fn prints_from_octoprint() {
    use rollcall::connect::{http, octoprint};
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    let owner = rollcall::repo::accounts::find_by_username(&pool, "tester")
        .await
        .unwrap()
        .unwrap()
        .id;
    // A filament whose density Rollcall knows.
    let mut red = new_spool("Red", "#ff0000", 900.0);
    red["filament"]["density_g_cm3"] = json!(1.25);
    let (status, red) = call(&app, Method::POST, "/spools", Some(red)).await;
    assert_eq!(status, StatusCode::CREATED, "{red}");
    let red_id = red["id"].as_str().unwrap().to_string();
    let (_, printer) = call(
        &app,
        Method::POST,
        "/printers",
        Some(json!({"name": "Ender"})),
    )
    .await;
    let printer_id = printer["id"].as_str().unwrap().to_string();
    let connection = format!("/printers/{printer_id}/connection");
    // OctoPrint needs its API key.
    let (status, body) = call(
        &app,
        Method::PUT,
        &connection,
        Some(
            json!({"connector_id": null, "kind": "octoprint", "host": "127.0.0.1", "enabled": false}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert!(
        body["error"]["message"]
            .as_str()
            .unwrap()
            .contains("API key"),
        "{body}"
    );
    let (status, body) = call(
        &app,
        Method::PUT,
        &connection,
        Some(
            json!({"connector_id": null, "kind": "octoprint", "host": "127.0.0.1", "secret": "octo-key",
                    "enabled": false}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["kind"], "octoprint");
    assert_eq!(body["has_secret"], true);
    assert!(body.get("secret").is_none());
    // The red spool is on the first tool.
    let (status, _) = call(
        &app,
        Method::PUT,
        &format!("/printers/{printer_id}/slots/0"),
        Some(json!({"spool_id": red_id})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let sim = sim_octoprint::Printer::default();
    *sim.connected.lock().unwrap() = true;
    let set = |job: Value| *sim.job.lock().unwrap() = job;
    set(sim_octoprint::job("Operational", None, None, Value::Null));
    let port = sim_octoprint::start(sim.clone()).await;
    let target = |key: &str| octoprint::Target {
        base: http::base_url(&format!("127.0.0.1:{port}"), None),
        api_key: key.into(),
        every: std::time::Duration::from_millis(40),
        dial: Reach::Anywhere.into(),
    };
    // A wrong key is turned away, and an owner who may not reach the local
    // network doesn't get through by name.
    let wrong = octoprint::Client::new(target("nope")).job().await;
    assert!(matches!(wrong, Err(http::Error::Denied)), "{wrong:?}");
    let refused = octoprint::Client::new(octoprint::Target {
        base: http::base_url(&format!("localhost:{port}"), None),
        dial: Reach::Public.into(),
        ..target("octo-key")
    })
    .job()
    .await;
    assert!(
        matches!(
            refused,
            Err(http::Error::Unreachable(_) | http::Error::Other(_))
        ),
        "{refused:?}"
    );
    assert_eq!(
        octoprint::Client::new(target("octo-key"))
            .tools()
            .await
            .unwrap(),
        2
    );

    let live = Arc::new(tokio::sync::RwLock::new(rollcall::models::Live::default()));
    let task = tokio::spawn(rollcall::connect::follow_octoprint(
        pool.clone(),
        Default::default(),
        printer_id.parse().unwrap(),
        owner,
        target("octo-key"),
        live.clone(),
    ));
    let prints = || {
        let app = app.clone();
        async move { call(&app, Method::GET, "/prints", None).await.1 }
    };
    let settled = |list: Value| {
        let app = app.clone();
        async move { newest_print_has_settled(&app, &list).await }
    };
    let wait_for = |n: usize| async move {
        let mut list = Value::Null;
        for _ in 0..100 {
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            list = prints().await;
            if list.as_array().is_some_and(|l| l.len() == n) && settled(list.clone()).await {
                list = prints().await;
                break;
            }
        }
        assert_eq!(list.as_array().map(Vec::len), Some(n), "{list}");
        list
    };
    for _ in 0..100 {
        if live.read().await.state == rollcall::models::LinkState::Online {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    {
        let l = live.read().await;
        assert_eq!(l.state, rollcall::models::LinkState::Online);
        assert_eq!(l.print_state.as_deref(), Some("Operational"));
        let labels: Vec<&str> = l.trays.iter().map(|t| t.label.as_str()).collect();
        assert_eq!(labels, ["Tool T0", "Tool T1"]);
    }

    // A print on the first tool: 8 cm³ of a filament of 1.25 g/cm³.
    let one_tool = json!({"tool0": {"length": 3326.0, "volume": 8.0}});
    set(sim_octoprint::job(
        "Printing",
        Some("parts/Gear.gcode"),
        Some(35.2),
        one_tool.clone(),
    ));
    for _ in 0..100 {
        if live.read().await.progress == Some(35) {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    {
        let l = live.read().await;
        assert_eq!(l.progress, Some(35));
        assert_eq!(l.job.as_deref(), Some("Gear"));
    }
    set(sim_octoprint::job(
        "Operational",
        Some("parts/Gear.gcode"),
        Some(100.0),
        one_tool,
    ));
    let list = wait_for(1).await;
    assert_eq!(list[0]["name"], "Gear");
    assert_eq!(list[0]["outcome"], "success");
    assert_eq!(list[0]["printer_id"], printer_id.as_str());
    assert_eq!(list[0]["slots"][0]["grams"].as_f64(), Some(10.0));
    assert_eq!(list[0]["slots"][0]["status"], "logged");
    assert_eq!(list[0]["slots"][0]["spool_id"], red_id.as_str());
    let (_, spool) = call(&app, Method::GET, &format!("/spools/{red_id}"), None).await;
    assert_eq!(spool["remaining_weight_g"].as_f64(), Some(890.0));
    // Still done a few looks later: it's logged once.
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    assert_eq!(prints().await.as_array().unwrap().len(), 1);

    // Only a length, cancelled at 40%: 2 m of 1.75 mm filament is 4.81 cm³,
    // 6.01 g, of which 40% were used.
    let length = json!({"tool0": {"length": 2000.0}});
    set(sim_octoprint::job(
        "Printing",
        Some("Clip.gcode"),
        Some(40.0),
        length.clone(),
    ));
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    set(sim_octoprint::job(
        "Cancelling",
        Some("Clip.gcode"),
        Some(40.0),
        length.clone(),
    ));
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    set(sim_octoprint::job(
        "Operational",
        Some("Clip.gcode"),
        Some(40.0),
        length,
    ));
    let list = wait_for(2).await;
    assert_eq!(list[0]["name"], "Clip (stopped at 40%)");
    assert_eq!(list[0]["outcome"], "failed");
    assert_eq!(list[0]["slots"][0]["grams"].as_f64(), Some(2.4), "{list}");

    // A second tool with no spool on it: its density isn't known, so the
    // print waits for its grams, with the first tool's worked out as a
    // suggestion and nothing taken off the spool.
    let (_, before) = call(&app, Method::GET, &format!("/spools/{red_id}"), None).await;
    let two_tools = json!({"tool0": {"length": 3326.0, "volume": 8.0},
                           "tool1": {"length": 1000.0, "volume": 2.4}});
    set(sim_octoprint::job(
        "Printing",
        Some("Duo.gcode"),
        Some(10.0),
        two_tools.clone(),
    ));
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    set(sim_octoprint::job(
        "Operational",
        Some("Duo.gcode"),
        Some(100.0),
        two_tools,
    ));
    let list = wait_for(3).await;
    let duo = &list[0];
    assert_eq!(duo["name"], "Duo", "{list}");
    assert_eq!(duo["slots"].as_array().unwrap().len(), 2);
    assert!(duo["slots"][0]["grams"].is_null());
    assert_eq!(duo["slots"][0]["estimated_grams"].as_f64(), Some(10.0));
    assert_eq!(duo["slots"][0]["printer_slot_label"], "Tool T0");
    assert_eq!(duo["slots"][0]["spool_id"], red_id.as_str());
    assert!(duo["slots"][1]["estimated_grams"].is_null());
    assert_eq!(duo["slots"][1]["printer_slot"], 1);
    assert!(duo["slots"][1]["spool_id"].is_null());
    let (_, after) = call(&app, Method::GET, &format!("/spools/{red_id}"), None).await;
    assert_eq!(before["remaining_weight_g"], after["remaining_weight_g"]);

    // A file OctoPrint hasn't analysed waits for its grams too.
    set(sim_octoprint::job(
        "Printing",
        Some("Raw.gcode"),
        Some(50.0),
        Value::Null,
    ));
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    set(sim_octoprint::job(
        "Operational",
        Some("Raw.gcode"),
        Some(100.0),
        Value::Null,
    ));
    let list = wait_for(4).await;
    assert_eq!(list[0]["name"], "Raw");
    assert!(list[0]["slots"][0]["grams"].is_null());
    assert_eq!(list[0]["slots"][0]["spool_id"], red_id.as_str());

    // OctoPrint running with no printer attached is still a connection.
    *sim.connected.lock().unwrap() = false;
    set(sim_octoprint::job("Offline", None, None, Value::Null));
    for _ in 0..100 {
        if live.read().await.print_state.as_deref() == Some("Offline") {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    {
        let l = live.read().await;
        assert_eq!(l.print_state.as_deref(), Some("Offline"));
        assert_eq!(l.state, rollcall::models::LinkState::Online);
    }
    task.abort();

    // With the wrong key the card says what to do about it.
    let live = Arc::new(tokio::sync::RwLock::new(rollcall::models::Live::default()));
    let task = tokio::spawn(rollcall::connect::follow_octoprint(
        pool.clone(),
        Default::default(),
        printer_id.parse().unwrap(),
        owner,
        target("nope"),
        live.clone(),
    ));
    for _ in 0..100 {
        if live.read().await.state == rollcall::models::LinkState::Offline {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    let message = live.read().await.message.clone().unwrap_or_default();
    assert!(message.contains("Application Keys"), "{message}");
    task.abort();
}

/// A Moonraker with a WebSocket, written by hand: the HTTP API Rollcall
/// reads the history from, and `/websocket` with the JSON-RPC calls it
/// makes there.
pub(crate) mod sim_moonraker_ws {
    use serde_json::{Value, json};
    use std::sync::{
        Arc, Mutex,
        atomic::{AtomicU32, Ordering},
    };
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::{TcpListener, TcpStream},
        sync::broadcast,
    };

    #[derive(Clone)]
    pub struct Printer {
        /// Newest first, as Moonraker sends them.
        pub jobs: Arc<Mutex<Vec<Value>>>,
        /// The requests made on the socket, by method.
        pub calls: Arc<Mutex<Vec<(String, Value)>>>,
        /// How often the state was asked for over HTTP.
        pub status_queries: Arc<AtomicU32>,
        pub sockets: Arc<AtomicU32>,
        /// Whether the socket opens at all.
        pub socket_works: Arc<Mutex<bool>>,
        /// What the simulator sends on every open socket.
        pub notify: broadcast::Sender<Value>,
    }

    impl Default for Printer {
        fn default() -> Self {
            Self {
                jobs: Default::default(),
                calls: Default::default(),
                status_queries: Default::default(),
                sockets: Default::default(),
                socket_works: Arc::new(Mutex::new(true)),
                notify: broadcast::channel(64).0,
            }
        }
    }

    impl Printer {
        pub fn methods(&self) -> Vec<String> {
            self.calls
                .lock()
                .unwrap()
                .iter()
                .map(|c| c.0.clone())
                .collect()
        }
    }

    fn text_frame(text: &str) -> Vec<u8> {
        let mut out = vec![0x81];
        match text.len() {
            n if n < 126 => out.push(n as u8),
            n => {
                out.push(126);
                out.extend_from_slice(&(n as u16).to_be_bytes());
            }
        }
        out.extend_from_slice(text.as_bytes());
        out
    }

    /// One frame from the client: its opcode and unmasked payload.
    async fn read_frame(s: &mut tokio::net::tcp::OwnedReadHalf) -> Option<(u8, Vec<u8>)> {
        let mut h = [0u8; 2];
        s.read_exact(&mut h).await.ok()?;
        let len = match h[1] & 0x7F {
            126 => {
                let mut n = [0u8; 2];
                s.read_exact(&mut n).await.ok()?;
                u16::from_be_bytes(n) as usize
            }
            n => n as usize,
        };
        let mut mask = [0u8; 4];
        s.read_exact(&mut mask).await.ok()?;
        let mut payload = vec![0u8; len];
        s.read_exact(&mut payload).await.ok()?;
        for (i, b) in payload.iter_mut().enumerate() {
            *b ^= mask[i % 4];
        }
        Some((h[0] & 0x0F, payload))
    }

    async fn socket(p: Printer, stream: TcpStream) {
        p.sockets.fetch_add(1, Ordering::SeqCst);
        let (mut reader, mut writer) = stream.into_split();
        let (out, mut outgoing) = tokio::sync::mpsc::unbounded_channel::<Vec<u8>>();
        let mut notify = p.notify.subscribe();
        let pushes = out.clone();
        tokio::spawn(async move {
            while let Ok(v) = notify.recv().await {
                if pushes.send(text_frame(&v.to_string())).is_err() {
                    break;
                }
            }
        });
        tokio::spawn(async move {
            while let Some(frame) = outgoing.recv().await {
                if writer.write_all(&frame).await.is_err() {
                    break;
                }
            }
        });
        while let Some((opcode, payload)) = read_frame(&mut reader).await {
            match opcode {
                0x9 => {
                    let mut pong = vec![0x8A, payload.len() as u8];
                    pong.extend_from_slice(&payload);
                    let _ = out.send(pong);
                }
                0x1 => {
                    let v: Value = serde_json::from_slice(&payload).unwrap();
                    let method = v["method"].as_str().unwrap().to_string();
                    p.calls
                        .lock()
                        .unwrap()
                        .push((method.clone(), v["params"].clone()));
                    let result = match method.as_str() {
                        "server.connection.identify" => json!({"connection_id": 1730367696}),
                        "connection.register_remote_method" => json!("ok"),
                        "printer.objects.subscribe" => json!({"eventtime": 1.0, "status": {
                            "print_stats": {"state": "standby", "filename": ""},
                            "virtual_sdcard": {"progress": 0.0}}}),
                        _ => Value::Null,
                    };
                    let answer = json!({"jsonrpc": "2.0", "result": result, "id": v["id"]});
                    let _ = out.send(text_frame(&answer.to_string()));
                }
                _ => {}
            }
        }
    }

    async fn serve(p: Printer, mut stream: TcpStream) {
        let mut head = Vec::new();
        while !head.ends_with(b"\r\n\r\n") {
            let mut b = [0u8; 1];
            if stream.read_exact(&mut b).await.is_err() || head.len() > 16_384 {
                return;
            }
            head.push(b[0]);
        }
        let head = String::from_utf8_lossy(&head).into_owned();
        let target = head.split(' ').nth(1).unwrap_or_default().to_string();
        let header = |name: &str| {
            head.lines().find_map(|l| {
                let (k, v) = l.split_once(':')?;
                k.eq_ignore_ascii_case(name).then(|| v.trim().to_string())
            })
        };
        let keyed = header("x-api-key").as_deref() == Some("secret-key");
        let path = target.split('?').next().unwrap_or_default();
        if path == "/websocket" {
            // The key can't go on a WebSocket request: a oneshot token does.
            if !*p.socket_works.lock().unwrap() || !target.ends_with("?token=one-shot-token") {
                let _ = stream
                    .write_all(b"HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                    .await;
                return;
            }
            let accept = rollcall::connect::ws::accept_for(&header("sec-websocket-key").unwrap());
            let answer = format!(
                "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
                 Sec-WebSocket-Accept: {accept}\r\n\r\n"
            );
            stream.write_all(answer.as_bytes()).await.unwrap();
            return socket(p, stream).await;
        }
        let body = if !keyed {
            None
        } else {
            match path {
                "/printer/objects/list" => {
                    Some(json!({"result": {"objects": ["extruder", "print_stats"]}}))
                }
                "/printer/objects/query" => {
                    p.status_queries.fetch_add(1, Ordering::SeqCst);
                    Some(json!({"result": {"status": {
                        "print_stats": {"state": "standby", "filename": ""},
                        "virtual_sdcard": {"progress": 0.0}}}}))
                }
                "/server/history/list" => {
                    let jobs = p.jobs.lock().unwrap().clone();
                    Some(json!({"result": {"count": jobs.len(), "jobs": jobs}}))
                }
                "/access/oneshot_token" => Some(json!({"result": "one-shot-token"})),
                _ => Some(Value::Null),
            }
        };
        let answer = match body {
            None => "HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                .to_string(),
            Some(Value::Null) => {
                "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                    .to_string()
            }
            Some(v) => {
                let body = v.to_string();
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\
                     Connection: close\r\n\r\n{body}",
                    body.len()
                )
            }
        };
        let _ = stream.write_all(answer.as_bytes()).await;
        let _ = stream.shutdown().await;
    }

    pub async fn start(p: Printer) -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                tokio::spawn(serve(p.clone(), stream));
            }
        });
        port
    }
}

/// A Klipper printer followed over Moonraker's WebSocket: the state comes
/// as it changes, the history is read when Moonraker says it changed, and
/// a Klipper macro can say which spool is on a tool. When the socket can't
/// be opened, Rollcall asks over HTTP as before.
#[tokio::test]
async fn klipper_over_the_websocket() {
    use rollcall::connect::moonraker;
    use std::sync::atomic::Ordering;
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    let owner = rollcall::repo::accounts::find_by_username(&pool, "tester")
        .await
        .unwrap()
        .unwrap()
        .id;
    let mut red = new_spool("Red", "#ff0000", 900.0);
    red["label_code"] = json!("A-12");
    let (_, red) = call(&app, Method::POST, "/spools", Some(red)).await;
    let red_id = red["id"].as_str().unwrap().to_string();
    let (_, printer) = call(
        &app,
        Method::POST,
        "/printers",
        Some(json!({"name": "Voron"})),
    )
    .await;
    let printer_id = printer["id"].as_str().unwrap().to_string();
    let connection = format!("/printers/{printer_id}/connection");
    let (status, body) = call(
        &app,
        Method::PUT,
        &connection,
        Some(
            json!({"connector_id": null, "kind": "moonraker", "host": "127.0.0.1", "secret": "secret-key",
                    "enabled": false}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let sim = sim_moonraker_ws::Printer::default();
    let port = sim_moonraker_ws::start(sim.clone()).await;
    let target = moonraker::Target {
        base: moonraker::base_url(&format!("127.0.0.1:{port}")),
        api_key: Some("secret-key".into()),
        every: std::time::Duration::from_millis(50),
        dial: Reach::Anywhere.into(),
    };
    let live = Arc::new(tokio::sync::RwLock::new(rollcall::models::Live::default()));
    let task = tokio::spawn(rollcall::connect::follow_moonraker(
        pool.clone(),
        Default::default(),
        printer_id.parse().unwrap(),
        owner,
        target.clone(),
        live.clone(),
    ));
    let subscribed = |sim: &sim_moonraker_ws::Printer| {
        sim.methods()
            .iter()
            .any(|m| m == "printer.objects.subscribe")
    };
    for _ in 0..100 {
        if subscribed(&sim) && live.read().await.state == rollcall::models::LinkState::Online {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert_eq!(live.read().await.state, rollcall::models::LinkState::Online);
    // It said who it is, as an agent, and registered the method macros call.
    {
        let calls = sim.calls.lock().unwrap();
        assert_eq!(calls[0].0, "server.connection.identify");
        assert_eq!(calls[0].1["client_name"], "Rollcall");
        assert_eq!(calls[0].1["type"], "agent");
        assert_eq!(calls[1].0, "connection.register_remote_method");
        assert_eq!(calls[1].1["method_name"], "rollcall_set_spool");
        assert_eq!(calls[2].1["objects"]["print_stats"], Value::Null);
    }
    let notify = |method: &str, params: Value| {
        sim.notify
            .send(json!({"jsonrpc": "2.0", "method": method, "params": params}))
            .unwrap();
    };

    // A Klipper macro says the red spool is on the tool, by its label code.
    let code = red["label_code"]
        .as_str()
        .expect("a label code")
        .to_string();
    notify("rollcall_set_spool", json!({"tool": 0, "spool": code}));
    let slots = || {
        let app = app.clone();
        async move {
            call(&app, Method::GET, "/printer-connections", None)
                .await
                .1[0]["slots"]
                .clone()
        }
    };
    let mut loaded = Value::Null;
    for _ in 0..100 {
        loaded = slots().await;
        if loaded.as_array().is_some_and(|s| !s.is_empty()) {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert_eq!(loaded, json!([{"slot": 0, "spool_id": red_id}]));
    // One it doesn't know changes nothing, and the card says so.
    notify("rollcall_set_spool", json!({"tool": 0, "spool": "NO-SUCH"}));
    for _ in 0..100 {
        if live.read().await.message.is_some() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    let message = live.read().await.message.clone().unwrap_or_default();
    assert!(message.contains("NO-SUCH"), "{message}");
    assert_eq!(slots().await, json!([{"slot": 0, "spool_id": red_id}]));

    // A print starts: the state and the progress come over the socket.
    sim.jobs.lock().unwrap().insert(
        0,
        json!({"job_id": "000002", "filename": "Gear.gcode", "exists": true,
               "status": "in_progress", "filament_used": 0.0,
               "metadata": {"filament_weights": [12.5], "filament_total": 4000.0}}),
    );
    notify(
        "notify_history_changed",
        json!([{"action": "added", "job": {"job_id": "000002"}}]),
    );
    notify(
        "notify_status_update",
        json!([{"print_stats": {"state": "printing", "filename": "Gear.gcode"}}, 100.5]),
    );
    notify(
        "notify_status_update",
        json!([{"virtual_sdcard": {"progress": 0.42}}, 101.5]),
    );
    for _ in 0..100 {
        if live.read().await.progress == Some(42) {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    {
        let l = live.read().await;
        assert_eq!(l.progress, Some(42));
        assert_eq!(l.print_state.as_deref(), Some("printing"));
        assert_eq!(l.job.as_deref(), Some("Gear.gcode"));
    }
    // Its file has four objects; one is excluded part way.
    notify(
        "notify_status_update",
        json!([{"exclude_object": {"objects": [{"name": "GEAR_1"}, {"name": "GEAR_2"},
            {"name": "GEAR_3"}, {"name": "GEAR_4"}], "excluded_objects": []}}, 102.0]),
    );
    notify(
        "notify_status_update",
        json!([{"exclude_object": {"excluded_objects": ["GEAR_2"]}}, 103.0]),
    );
    // It ends: Moonraker says the history changed, and the print is logged.
    sim.jobs.lock().unwrap()[0]["status"] = json!("completed");
    notify(
        "notify_status_update",
        json!([{"print_stats": {"state": "complete"}}, 200.0]),
    );
    notify(
        "notify_history_changed",
        json!([{"action": "finished", "job": {"job_id": "000002"}}]),
    );
    let mut list = Value::Null;
    for _ in 0..100 {
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        list = call(&app, Method::GET, "/prints", None).await.1;
        if list.as_array().is_some_and(|l| l.len() == 1)
            && newest_print_has_settled(&app, &list).await
        {
            list = call(&app, Method::GET, "/prints", None).await.1;
            break;
        }
    }
    assert_eq!(list[0]["name"], "Gear", "{list}");
    // Three objects left. Moonraker counted nothing pushed through, so the
    // grams stay the slicer's and what the excluded one saved isn't known.
    assert_eq!(list[0]["objects"], 3, "{list}");
    assert_eq!(list[0]["pieces"], Value::Null, "{list}");
    assert_eq!(list[0]["objects_skipped"], 1, "{list}");
    assert_eq!(list[0]["skipped_grams"], Value::Null, "{list}");
    assert_eq!(list[0]["slots"][0]["grams"].as_f64(), Some(12.5));
    assert_eq!(list[0]["slots"][0]["status"], "logged");
    assert_eq!(list[0]["slots"][0]["spool_id"], red_id.as_str());
    let (_, spool) = call(&app, Method::GET, &format!("/spools/{red_id}"), None).await;
    assert_eq!(spool["remaining_weight_g"].as_f64(), Some(887.5));
    assert_eq!(live.read().await.progress, None);
    // All that without asking for the state over HTTP once.
    assert_eq!(sim.status_queries.load(Ordering::SeqCst), 0);
    assert_eq!(sim.sockets.load(Ordering::SeqCst), 1);

    // Klipper restarts: what was subscribed to is asked for again.
    let before = sim.methods().len();
    notify("notify_klippy_shutdown", Value::Null);
    for _ in 0..100 {
        if live.read().await.print_state.as_deref() == Some("shutdown") {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert_eq!(live.read().await.print_state.as_deref(), Some("shutdown"));
    notify("notify_klippy_ready", Value::Null);
    for _ in 0..100 {
        if sim.methods().len() > before {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert_eq!(sim.methods().last().unwrap(), "printer.objects.subscribe");
    task.abort();

    // A Moonraker whose socket can't be opened (a proxy that doesn't pass
    // it on) is followed by asking over HTTP, as before.
    let sim = sim_moonraker_ws::Printer::default();
    *sim.socket_works.lock().unwrap() = false;
    sim.jobs.lock().unwrap().push(
        json!({"job_id": "000002", "filename": "Gear.gcode", "exists": true,
               "status": "completed", "filament_used": 4000.0,
               "metadata": {"filament_weights": [12.5], "filament_total": 4000.0}}),
    );
    let port = sim_moonraker_ws::start(sim.clone()).await;
    let live = Arc::new(tokio::sync::RwLock::new(rollcall::models::Live::default()));
    let task = tokio::spawn(rollcall::connect::follow_moonraker(
        pool.clone(),
        Default::default(),
        printer_id.parse().unwrap(),
        owner,
        moonraker::Target {
            base: moonraker::base_url(&format!("127.0.0.1:{port}")),
            ..target
        },
        live.clone(),
    ));
    sim.jobs.lock().unwrap().insert(
        0,
        json!({"job_id": "000003", "filename": "Knob.gcode", "exists": true,
               "status": "completed", "filament_used": 900.0,
               "metadata": {"filament_weights": [3.0], "filament_total": 900.0}}),
    );
    let mut list = Value::Null;
    for _ in 0..100 {
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        list = call(&app, Method::GET, "/prints", None).await.1;
        if list.as_array().is_some_and(|l| l.len() == 2) {
            break;
        }
    }
    assert_eq!(list[0]["name"], "Knob", "{list}");
    assert_eq!(live.read().await.state, rollcall::models::LinkState::Online);
    // It keeps asking, every poll. A slow runner (MariaDB in CI) can take
    // longer than one short sleep to get there, so wait for it.
    for _ in 0..100 {
        if sim.status_queries.load(Ordering::SeqCst) > 1 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert!(sim.status_queries.load(Ordering::SeqCst) > 1);
    assert_eq!(sim.sockets.load(Ordering::SeqCst), 0);
    task.abort();
}

/// A printer with more than one tool has a nozzle for each: the first is
/// the printer's own, the others are listed beside it.
#[tokio::test]
async fn a_nozzle_for_each_tool() {
    let pool = test_db().await;
    let app = app(pool).await;
    let (status, idex) = call(
        &app,
        Method::POST,
        "/printers",
        Some(json!({"name": "IDEX", "nozzle_diameter_mm": 0.4,
                    "extra_nozzles": [{"tool": 1, "diameter_mm": 0.6}]})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{idex}");
    assert_eq!(idex["nozzle_diameter_mm"].as_f64(), Some(0.4));
    assert_eq!(idex["extra_nozzles"][0]["tool"], 1);
    assert_eq!(idex["extra_nozzles"][0]["diameter_mm"].as_f64(), Some(0.6));
    let id = idex["id"].as_str().unwrap();
    // A printer saved the way it always was has none.
    let (_, plain) = call(
        &app,
        Method::POST,
        "/printers",
        Some(json!({"name": "Plain"})),
    )
    .await;
    assert_eq!(plain["extra_nozzles"], json!([]));

    // Left out, they stay; a list replaces them.
    let (status, same) = call(
        &app,
        Method::PUT,
        &format!("/printers/{id}"),
        Some(json!({"name": "IDEX", "nozzle_diameter_mm": 0.6})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{same}");
    assert_eq!(same["extra_nozzles"].as_array().unwrap().len(), 1);
    let (_, changer) = call(
        &app,
        Method::PUT,
        &format!("/printers/{id}"),
        Some(json!({"name": "IDEX", "extra_nozzles": [
            {"tool": 3, "diameter_mm": 0.8}, {"tool": 1, "diameter_mm": 0.25}]})),
    )
    .await;
    let tools: Vec<(i64, f64)> = changer["extra_nozzles"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| {
            (
                n["tool"].as_i64().unwrap(),
                n["diameter_mm"].as_f64().unwrap(),
            )
        })
        .collect();
    assert_eq!(tools, [(1, 0.25), (3, 0.8)]);
    let (_, list) = call(&app, Method::GET, "/printers", None).await;
    let listed = list
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == id)
        .unwrap();
    assert_eq!(listed["extra_nozzles"].as_array().unwrap().len(), 2);

    // Tool 0 is the printer's own nozzle, a tool has one nozzle, and a
    // nozzle has a size.
    for bad in [
        json!([{"tool": 0, "diameter_mm": 0.4}]),
        json!([{"tool": 1, "diameter_mm": 0.4}, {"tool": 1, "diameter_mm": 0.6}]),
        json!([{"tool": 1, "diameter_mm": 0}]),
    ] {
        let (status, body) = call(
            &app,
            Method::PUT,
            &format!("/printers/{id}"),
            Some(json!({"name": "IDEX", "extra_nozzles": bad})),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    }
    let (_, emptied) = call(
        &app,
        Method::PUT,
        &format!("/printers/{id}"),
        Some(json!({"name": "IDEX", "extra_nozzles": []})),
    )
    .await;
    assert_eq!(emptied["extra_nozzles"], json!([]));
}

/// A printer's print is added first, takes its filament a moment later,
/// and is written to the activity log last. True once the newest print is
/// in that log, so a test doesn't read it in between.
async fn newest_print_has_settled(app: &Router, list: &Value) -> bool {
    let Some(id) = list[0]["id"].as_str() else {
        return false;
    };
    let (_, log) = call(app, Method::GET, "/activity?limit=200", None).await;
    log.as_array()
        .is_some_and(|entries| entries.iter().any(|e| e["print_id"] == id))
}

/// A printer behind OctoPrint that reports an error is told once, whatever
/// OctoPrint calls the state while it lasts, and again for the next error.
#[tokio::test]
async fn an_octoprint_error_is_told_once() {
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
        Some(json!({ "name": "Ender" })),
    )
    .await;
    let pid = printer["id"].as_str().unwrap().to_string();
    let printer_id: uuid::Uuid = pid.parse().unwrap();
    let (status, body) = call(
        &app,
        Method::PUT,
        &format!("/printers/{pid}/connection"),
        Some(
            json!({ "connector_id": null, "kind": "octoprint", "host": "192.0.2.1", "secret": "octo-key",
                     "enabled": true }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    // OctoPrint itself answers all along; the state is its printer's.
    let says = |print_state: &str| {
        let printers = st.printers.clone();
        let live = Live {
            state: LinkState::Online,
            print_state: Some(print_state.to_string()),
            job: Some("Benchy".to_string()),
            ..Default::default()
        };
        async move { printers.pretend(printer_id, live).await }
    };
    let errors = |got: &Arc<std::sync::Mutex<Vec<(HeaderMap, Value)>>>| -> Vec<String> {
        got.lock()
            .unwrap()
            .iter()
            .filter(|g| g.1["event"] == "printer_error")
            .map(|g| g.1["message"].as_str().unwrap_or_default().to_string())
            .collect()
    };

    says("Printing").await;
    st.notify.scan(me).await.unwrap();
    assert!(errors(&got).is_empty(), "{:?}", errors(&got));

    // The printer reports an error, and OctoPrint then drops it: one error.
    for state in [
        "Error",
        "Error: Too many consecutive timeouts",
        "Offline after error",
    ] {
        says(state).await;
        st.notify.scan(me).await.unwrap();
        st.notify.scan(me).await.unwrap();
        assert_eq!(
            errors(&got),
            ["Ender: It reports an error, on Benchy"],
            "{state}"
        );
    }

    // Plainly offline (someone disconnected it) isn't an error, and clears it.
    says("Offline").await;
    st.notify.scan(me).await.unwrap();
    says("Operational").await;
    st.notify.scan(me).await.unwrap();
    assert_eq!(errors(&got).len(), 1);

    // The next error is told again, also when the first thing Rollcall
    // sees of it is that OctoPrint dropped the printer.
    says("Offline after error").await;
    st.notify.scan(me).await.unwrap();
    st.notify.scan(me).await.unwrap();
    assert_eq!(errors(&got).len(), 2);
}

/// A Snapmaker U1: Klipper with `print_task_config` and `filament_detect`.
#[tokio::test]
async fn prints_from_a_snapmaker_u1() {
    use axum::{Json, Router, extract::State, http::Uri, routing::get};
    use rollcall::connect::moonraker;
    use std::sync::Mutex;

    #[derive(Clone, Default)]
    struct U1 {
        jobs: Arc<Mutex<Vec<Value>>>,
        /// Which toolhead holds the tagged spool.
        tagged: Arc<Mutex<usize>>,
    }
    let u1 = U1::default();
    let app_u1 = Router::new()
        .route(
            "/printer/objects/list",
            get(|| async {
                Json(json!({"result": {"objects": ["extruder", "extruder1", "extruder2",
                    "extruder3", "print_stats", "print_task_config", "filament_detect"]}}))
            }),
        )
        .route(
            "/printer/objects/query",
            get(|State(p): State<U1>, uri: Uri| async move {
                if !uri.query().unwrap_or_default().contains("print_task_config") {
                    return Json(json!({"result": {"status": {
                        "print_stats": {"state": "standby", "filename": ""},
                        "virtual_sdcard": {"progress": 0.0}}}}));
                }
                let t = *p.tagged.lock().unwrap();
                let mut uids = vec![json!([0, 0, 0, 0]); 4];
                uids[t] = json!([4, 161, 178, 10]);
                let mut exist = vec![false, false, true, false];
                exist[t] = true;
                Json(json!({"result": {"status": {
                    "print_task_config": {
                        "filament_vendor": ["Snapmaker", "Snapmaker", "Elegoo", "NONE"],
                        "filament_type": ["PLA", "PLA", "PETG", "NONE"],
                        "filament_sub_type": ["Matte", "Matte", "NONE", "NONE"],
                        "filament_color_rgba": ["1E1E1EFF", "1E1E1EFF", "00FF00FF", "FFFFFFFF"],
                        "filament_exist": exist,
                        "extruder_map_table": [2, t, 3, 1]
                    },
                    "filament_detect": {"info": uids.iter().map(|u| json!({"CARD_UID": u})).collect::<Vec<_>>()}
                }}}))
            }),
        )
        .route(
            "/server/history/list",
            get(|State(p): State<U1>| async move {
                let jobs = p.jobs.lock().unwrap().clone();
                Json(json!({"result": {"count": jobs.len(), "jobs": jobs}}))
            }),
        )
        .with_state(u1.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move { axum::serve(listener, app_u1).await.unwrap() });

    let pool = test_db().await;
    let app = app(pool.clone()).await;
    let owner = rollcall::repo::accounts::find_by_username(&pool, "tester")
        .await
        .unwrap()
        .unwrap()
        .id;
    let mut ids = Vec::new();
    for (name, hex) in [("Black", "#1e1e1e"), ("Green", "#00ff00")] {
        let (_, s) = call(
            &app,
            Method::POST,
            "/spools",
            Some(new_spool(name, hex, 900.0)),
        )
        .await;
        ids.push(s["id"].as_str().unwrap().to_string());
    }
    let (_, printer) = call(&app, Method::POST, "/printers", Some(json!({"name": "U1"}))).await;
    let printer_id = printer["id"].as_str().unwrap().to_string();
    let (status, _) = call(
        &app,
        Method::PUT,
        &format!("/printers/{printer_id}/connection"),
        Some(
            json!({"connector_id": null, "kind": "moonraker", "host": "127.0.0.1", "enabled": false}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    // The green spool on T2 by hand; the tagged black one on T0.
    for (slot, id) in [(2, &ids[1]), (0, &ids[0])] {
        let (status, _) = call(
            &app,
            Method::PUT,
            &format!("/printers/{printer_id}/slots/{slot}"),
            Some(json!({"spool_id": id})),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
    }

    let live = Arc::new(tokio::sync::RwLock::new(rollcall::models::Live::default()));
    let _task = tokio::spawn(rollcall::connect::follow_moonraker(
        pool.clone(),
        Default::default(),
        printer_id.parse().unwrap(),
        owner,
        moonraker::Target {
            base: moonraker::base_url(&format!("127.0.0.1:{port}")),
            api_key: None,
            every: std::time::Duration::from_millis(50),
            dial: Reach::Anywhere.into(),
        },
        live.clone(),
    ));
    for _ in 0..100 {
        if live.read().await.trays.len() == 4 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    {
        let l = live.read().await;
        assert_eq!(l.trays.len(), 4, "{:?}", l.message);
        assert_eq!(l.trays[0].name.as_deref(), Some("Snapmaker PLA Matte"));
        assert_eq!(l.trays[0].tag.as_deref(), Some("04A1B20A"));
        assert_eq!(l.trays[2].filament_type.as_deref(), Some("PETG"));
        assert!(l.trays[3].filament_type.is_none());
    }
    let slots = || {
        let app = app.clone();
        let printer_id = printer_id.clone();
        async move {
            let (_, c) = call(&app, Method::GET, "/printer-connections", None).await;
            c.as_array()
                .unwrap()
                .iter()
                .find(|c| c["printer_id"] == printer_id.as_str())
                .unwrap()["slots"]
                .clone()
        }
    };
    // The tagged spool moves to T1: its spool follows the tag.
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    *u1.tagged.lock().unwrap() = 1;
    let mut s = json!([]);
    for _ in 0..100 {
        s = slots().await;
        if s.as_array()
            .unwrap()
            .iter()
            .any(|x| x["slot"] == 1 && x["spool_id"] == ids[0].as_str())
        {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert!(
        s.as_array()
            .unwrap()
            .iter()
            .any(|x| x["slot"] == 1 && x["spool_id"] == ids[0].as_str()),
        "{s}"
    );

    // A print: filament 1 runs on T2 (green), filament 2 on T1 (black).
    u1.jobs.lock().unwrap().insert(
        0,
        json!({"job_id": "000001", "filename": "Duo.gcode", "exists": true,
            "status": "completed", "filament_used": 100.0,
            "metadata": {"filament_total": 100.0, "filament_weight": [12.0, 3.0],
                "filament_colour": "#00FF00;#1E1E1E", "filament_type": "PETG;PLA"}}),
    );
    let mut list = json!([]);
    for _ in 0..100 {
        list = call(&app, Method::GET, "/prints", None).await.1;
        if list.as_array().unwrap().len() == 1
            && list[0]["slots"]
                .as_array()
                .unwrap()
                .iter()
                .all(|s| s["status"] == "logged")
        {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert_eq!(list.as_array().unwrap().len(), 1, "{list}");
    let (_, green) = call(&app, Method::GET, &format!("/spools/{}", ids[1]), None).await;
    assert_eq!(green["remaining_weight_g"].as_f64(), Some(888.0), "{list}");
    let (_, black) = call(&app, Method::GET, &format!("/spools/{}", ids[0]), None).await;
    assert_eq!(black["remaining_weight_g"].as_f64(), Some(897.0), "{list}");
}
