//! Bambu Lab printers: prints, RFID tags, print files, AMS telemetry and faults.

use super::*;

#[tokio::test]
async fn prints_from_a_bambu_printer() {
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    let owner = rollcall::repo::accounts::find_by_username(&pool, "tester")
        .await
        .unwrap()
        .unwrap()
        .id;
    let (_, red) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Red", "#ff0000", 900.0)),
    )
    .await;
    let red_id = red["id"].as_str().unwrap().to_string();
    let (_, printer) = call(
        &app,
        Method::POST,
        "/printers",
        Some(json!({"name": "X1C"})),
    )
    .await;
    let printer_id = printer["id"].as_str().unwrap().to_string();

    // The connection needs a serial number and an access code.
    let (status, body) = call(
        &app,
        Method::PUT,
        &format!("/printers/{printer_id}/connection"),
        Some(
            json!({"connector_id": null, "kind": "bambu", "host": "127.0.0.1", "serial": "01S00A"}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    // Saved turned off here: the test runs the connection itself, on the
    // simulated printer's ports.
    let (status, body) = call(
        &app,
        Method::PUT,
        &format!("/printers/{printer_id}/connection"),
        Some(
            json!({"connector_id": null, "kind": "bambu", "host": "127.0.0.1", "serial": "01S00A",
                    "secret": "12345678", "enabled": false}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["has_secret"], true);
    assert!(body.get("secret").is_none());
    // The red PETG spool is in AMS 1 slot 3.
    let (status, slots) = call(
        &app,
        Method::PUT,
        &format!("/printers/{printer_id}/slots/2"),
        Some(json!({"spool_id": red_id})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(slots, json!([{"slot": 2, "spool_id": red_id}]));

    let mut files = std::collections::HashMap::new();
    files.insert(
        "/cache/Benchy.gcode.3mf".to_string(),
        sim_bambu::three_mf("PETG", "#FF0000", "Bambu PETG HF @BBL X1C", "12.5"),
    );
    files.insert(
        "/Cube.3mf".to_string(),
        sim_bambu::three_mf("PLA", "#FFFFFF", "Bambu PLA Basic @BBL X1C", "10"),
    );
    let sim = sim_bambu::start("01S00A", "12345678", files).await;
    let live = Arc::new(tokio::sync::RwLock::new(rollcall::models::Live::default()));
    let task = tokio::spawn(rollcall::connect::follow_bambu(
        pool.clone(),
        Default::default(),
        printer_id.parse().unwrap(),
        owner,
        rollcall::connect::bambu::Target {
            host: "127.0.0.1".into(),
            serial: "01S00A".into(),
            access_code: "12345678".into(),
            mqtt_port: sim.mqtt_port,
            ftps_port: sim.ftps_port,
            dial: rollcall::net::Reach::Anywhere.into(),
        },
        live.clone(),
    ));
    let send = |v: Value| sim.reports.send(v).unwrap();
    let prints = || {
        let app = app.clone();
        async move { call(&app, Method::GET, "/prints", None).await.1 }
    };
    // A print shows before its slots are logged, so wait for those too.
    let wait_for = |n: usize, status: &'static str| async move {
        for _ in 0..100 {
            let p = prints().await;
            if p.as_array().unwrap().len() >= n && p[0]["slots"][0]["status"] == status {
                return p;
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
        panic!("no print logged");
    };

    send(
        json!({"print": {"command": "push_status", "gcode_state": "IDLE", "mc_percent": 0,
        "ams": {"ams": [{"id": "0", "tray": [
            {"id": "0", "tray_type": "PLA", "tray_color": "FFFFFFFF"},
            {"id": "2", "tray_type": "PETG", "tray_color": "FF0000FF"}]}], "tray_now": "255"}}}),
    );
    send(
        json!({"print": {"gcode_state": "PREPARE", "subtask_name": "Benchy", "task_id": "0",
        "gcode_file": "/data/Metadata/plate_1.gcode", "gcode_start_time": "1764500000"}}),
    );
    send(json!({"print": {"gcode_state": "RUNNING", "mc_percent": 50, "ams": {"tray_now": "2"}}}));
    send(json!({"print": {"gcode_state": "FINISH", "mc_percent": 100}}));
    let list = wait_for(1, "logged").await;
    let p = &list[0];
    assert_eq!(p["name"], "Benchy");
    assert_eq!(p["printer_name"], "X1C");
    // Timed from when Rollcall saw it start.
    assert!(p["duration_s"].as_i64().is_some_and(|s| s < 60), "{p}");
    assert_eq!(p["slicer"], "BambuStudio 02.04.00.70");
    assert_eq!(p["slots"][0]["status"], "logged");
    assert_eq!(p["slots"][0]["spool_id"], red_id.as_str());
    let (_, spool) = call(&app, Method::GET, &format!("/spools/{red_id}"), None).await;
    assert_eq!(spool["remaining_weight_g"].as_f64(), Some(887.5));
    {
        let l = live.read().await;
        assert_eq!(l.state, rollcall::models::LinkState::Online);
        assert_eq!(l.trays.len(), 2);
    }

    // The same end reported again isn't a second print.
    send(json!({"print": {"gcode_state": "FINISH"}}));

    // A print cancelled at 40% takes 40% of its filament. Nothing says
    // which spool the white PLA is, so it waits for one.
    send(
        json!({"print": {"gcode_state": "PREPARE", "subtask_name": "Cube", "task_id": "0",
        "gcode_file": "/data/Metadata/plate_1.gcode", "gcode_start_time": "1764503600"}}),
    );
    send(json!({"print": {"gcode_state": "RUNNING", "mc_percent": 40, "ams": {"tray_now": "0"}}}));
    send(json!({"print": {"gcode_state": "FAILED", "mc_percent": 0}}));
    let list = wait_for(2, "pending").await;
    assert_eq!(list.as_array().unwrap().len(), 2);
    let cube = &list[0];
    assert_eq!(cube["name"], "Cube (stopped at 40%)");
    assert_eq!(cube["slots"][0]["grams"].as_f64(), Some(4.0));
    assert_eq!(cube["slots"][0]["status"], "pending");
    assert_eq!(cube["objects"], Value::Null, "its 3MF lists no objects");
    assert_eq!(cube["pieces"], Value::Null);

    task.abort();

    // A printer that shares no files, like one with internal storage only:
    // its print waits for its grams, with the spool in the tray it fed from.
    let sim = sim_bambu::start("01S00A", "12345678", Default::default()).await;
    let task = tokio::spawn(rollcall::connect::follow_bambu(
        pool.clone(),
        Default::default(),
        printer_id.parse().unwrap(),
        owner,
        rollcall::connect::bambu::Target {
            host: "127.0.0.1".into(),
            serial: "01S00A".into(),
            access_code: "12345678".into(),
            mqtt_port: sim.mqtt_port,
            ftps_port: sim.ftps_port,
            dial: rollcall::net::Reach::Anywhere.into(),
        },
        live.clone(),
    ));
    let send = |v: Value| sim.reports.send(v).unwrap();
    send(
        json!({"print": {"command": "push_status", "gcode_state": "IDLE", "mc_percent": 0,
        "ams": {"ams": [{"id": "0", "tray": [
            {"id": "0", "tray_type": "PLA", "tray_color": "FFFFFFFF"},
            {"id": "2", "tray_type": "PETG", "tray_color": "FF0000FF"}]}], "tray_now": "255"}}}),
    );
    send(
        json!({"print": {"gcode_state": "PREPARE", "subtask_name": "Max_plate_2", "task_id": "0",
        "gcode_file": "/data/Metadata/plate_2.gcode", "gcode_start_time": "1764507200"}}),
    );
    send(json!({"print": {"gcode_state": "RUNNING", "mc_percent": 30, "ams": {"tray_now": "2"}}}));
    send(json!({"print": {"gcode_state": "FINISH", "mc_percent": 100}}));
    let list = wait_for(3, "pending").await;
    let max = &list[0];
    assert_eq!(max["name"], "Max_plate_2", "{list}");
    assert_eq!(max["slots"].as_array().unwrap().len(), 1);
    assert!(max["slots"][0]["grams"].is_null());
    assert_eq!(max["slots"][0]["spool_id"], red_id.as_str());
    assert_eq!(max["slots"][0]["filament_type"], "PETG");
    let max_id = max["id"].as_str().unwrap().to_string();
    // It can't be taken from the spool until the grams are in.
    let (status, _) = call(
        &app,
        Method::PUT,
        &format!("/prints/{max_id}/slots/1"),
        Some(json!({"spool_id": red_id})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, done) = call(
        &app,
        Method::PUT,
        &format!("/prints/{max_id}/slots/1"),
        Some(json!({"spool_id": red_id, "grams": 20.25})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{done}");
    assert_eq!(done["slots"][0]["status"], "logged");
    assert_eq!(done["slots"][0]["grams"].as_f64(), Some(20.25));
    let (_, spool) = call(&app, Method::GET, &format!("/spools/{red_id}"), None).await;
    assert_eq!(spool["remaining_weight_g"].as_f64(), Some(867.25));
    // It waits on the Prints page, which says why; the printer's card
    // doesn't keep a message about it.
    assert_eq!(live.read().await.message, None);

    // One the slicer script already logged isn't logged again.
    let (status, _) = post_gcode(&app, "Ornament", &orca_gcode(&[("Bambu PETG HF", "5")])).await;
    assert_eq!(status, StatusCode::CREATED);
    send(
        json!({"print": {"gcode_state": "PREPARE", "subtask_name": "Ornament_plate_1", "task_id": "0",
        "gcode_file": "/data/Metadata/plate_1.gcode", "gcode_start_time": "1764510800"}}),
    );
    send(json!({"print": {"gcode_state": "RUNNING", "mc_percent": 50, "ams": {"tray_now": "2"}}}));
    send(json!({"print": {"gcode_state": "FINISH", "mc_percent": 100}}));
    tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
    let list = prints().await;
    assert_eq!(list.as_array().unwrap().len(), 4, "{list}");
    assert_eq!(list[0]["name"], "Ornament");

    // A slice waiting to be printed is printed when the printer reports it:
    // its grams come off the spool in the tray it fed from.
    let (_, before) = call(&app, Method::GET, &format!("/spools/{red_id}"), None).await;
    let (status, slice) =
        post_slice(&app, "Snowflake", &orca_gcode(&[("Generic PETG", "7")])).await;
    assert_eq!(status, StatusCode::CREATED, "{slice}");
    assert_eq!(slice["awaiting_print"], true);
    send(
        json!({"print": {"gcode_state": "PREPARE", "subtask_name": "Snowflake_plate_1", "task_id": "0",
        "gcode_file": "/data/Metadata/plate_1.gcode", "gcode_start_time": "1764514400"}}),
    );
    send(json!({"print": {"gcode_state": "RUNNING", "mc_percent": 50, "ams": {"tray_now": "2"}}}));
    send(json!({"print": {"gcode_state": "FINISH", "mc_percent": 100}}));
    let mut done = Value::Null;
    for _ in 0..200 {
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        let (_, p) = call(
            &app,
            Method::GET,
            &format!("/prints/{}", slice["id"].as_str().unwrap()),
            None,
        )
        .await;
        // Printed, and its grams taken off the spool.
        if p["awaiting_print"] == false && p["slots"][0]["status"] != "pending" {
            done = p;
            break;
        }
    }
    assert_eq!(done["awaiting_print"], false, "the slice wasn't printed");
    assert_eq!(done["printer_id"], printer_id.as_str());
    assert_eq!(done["slots"][0]["status"], "logged", "{done}");
    assert_eq!(done["slots"][0]["spool_id"], red_id.as_str());
    let (_, after) = call(&app, Method::GET, &format!("/spools/{red_id}"), None).await;
    assert_eq!(
        before["remaining_weight_g"].as_f64().unwrap()
            - after["remaining_weight_g"].as_f64().unwrap(),
        7.0
    );
    let list = prints().await;
    assert_eq!(list.as_array().unwrap().len(), 5, "{list}");

    // A slice under the slicer's temporary file name (".46884.0") can't be
    // matched by name: the next print the printer reports is taken as the
    // newest run's, under the printer's name. One from another run of the
    // slicer isn't replaced by it: it waits until it's printed, or a day.
    let (_, first) = post_slice(&app, ".111.0", &orca_gcode(&[("Generic PETG", "3")])).await;
    let (status, slice) = post_slice(&app, ".222.0", &orca_gcode(&[("Generic PETG", "4")])).await;
    assert_eq!(status, StatusCode::CREATED, "{slice}");
    let (_, older) = call(
        &app,
        Method::GET,
        &format!("/prints/{}", first["id"].as_str().unwrap()),
        None,
    )
    .await;
    assert_eq!(older["awaiting_print"], true, "{older}");
    send(
        json!({"print": {"gcode_state": "PREPARE", "subtask_name": "Star Ornament_plate_1", "task_id": "0",
        "gcode_file": "/data/Metadata/plate_1.gcode", "gcode_start_time": "1764518000"}}),
    );
    send(json!({"print": {"gcode_state": "RUNNING", "mc_percent": 50, "ams": {"tray_now": "2"}}}));
    send(json!({"print": {"gcode_state": "FINISH", "mc_percent": 100}}));
    let mut done = Value::Null;
    for _ in 0..200 {
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        let (_, p) = call(
            &app,
            Method::GET,
            &format!("/prints/{}", slice["id"].as_str().unwrap()),
            None,
        )
        .await;
        if p["awaiting_print"] == false && p["slots"][0]["status"] != "pending" {
            done = p;
            break;
        }
    }
    assert_eq!(
        done["awaiting_print"], false,
        "the temp slice wasn't printed"
    );
    assert_eq!(done["name"], "Star Ornament_plate_1", "{done}");
    assert_eq!(done["slots"][0]["status"], "logged", "{done}");
    // No second "needs grams" print for the same job (the 6th is the
    // other run's slice, still waiting).
    let list = prints().await;
    assert_eq!(list.as_array().unwrap().len(), 7, "{list}");

    // Two slicer windows sending to two printers: both slices have temp
    // names. The second doesn't replace the first, and this printer takes
    // the slice made for it, not the newest one, which is for the P3C.
    call(
        &app,
        Method::POST,
        "/printers",
        Some(json!({"name": "P3C"})),
    )
    .await;
    let (_, mine) = post_slice(&app, ".333.0", &orca_gcode(&[("Generic PETG", "6")])).await;
    let p3c_gcode =
        orca_gcode(&[("Generic PETG", "9")]).replace("\"X1C 0.4\"", "\"Bambu Lab P3C 0.4 nozzle\"");
    let (status, theirs) = post_slice(&app, ".444.0", &p3c_gcode).await;
    assert_eq!(status, StatusCode::CREATED, "{theirs}");
    let (status, _) = call(
        &app,
        Method::GET,
        &format!("/prints/{}", mine["id"].as_str().unwrap()),
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "the other printer's slice replaced this one"
    );
    send(
        json!({"print": {"gcode_state": "PREPARE", "subtask_name": "Santa Puzzle_Face", "task_id": "0",
        "gcode_file": "/data/Metadata/plate_1.gcode", "gcode_start_time": "1764521600"}}),
    );
    send(json!({"print": {"gcode_state": "RUNNING", "mc_percent": 50, "ams": {"tray_now": "2"}}}));
    send(json!({"print": {"gcode_state": "FINISH", "mc_percent": 100}}));
    let mut done = Value::Null;
    for _ in 0..200 {
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        let (_, p) = call(
            &app,
            Method::GET,
            &format!("/prints/{}", mine["id"].as_str().unwrap()),
            None,
        )
        .await;
        if p["awaiting_print"] == false && p["slots"][0]["status"] != "pending" {
            done = p;
            break;
        }
    }
    assert_eq!(done["name"], "Santa Puzzle_Face", "{done}");
    assert_eq!(done["slots"][0]["grams"].as_f64(), Some(6.0), "{done}");
    let (_, waiting) = call(
        &app,
        Method::GET,
        &format!("/prints/{}", theirs["id"].as_str().unwrap()),
        None,
    )
    .await;
    assert_eq!(waiting["awaiting_print"], true, "{waiting}");
    assert_eq!(waiting["name"], ".444.0");

    // "Slice all" on a project of three plates: each plate comes under a
    // temporary name of its own from the same slicer (".555.0", ".555.1",
    // ".555.2"), and all three wait. Slicing a plate again replaces only
    // that plate. With nothing in the printer's reports to tell the plates
    // apart, it takes them in plate order.
    let mut plates = Vec::new();
    for (n, grams) in [("0", "3"), ("1", "4"), ("2", "5")] {
        let (status, p) = post_slice(
            &app,
            &format!(".555.{n}"),
            &orca_gcode(&[("Generic PETG", grams)]),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{p}");
        plates.push(p);
    }
    let (_, again) = post_slice(&app, ".555.1", &orca_gcode(&[("Generic PETG", "4.5")])).await;
    for p in &plates[..2] {
        let id = p["id"].as_str().unwrap();
        let (status, _) = call(&app, Method::GET, &format!("/prints/{id}"), None).await;
        let expect = if p["name"] == ".555.1" {
            StatusCode::NOT_FOUND
        } else {
            StatusCode::OK
        };
        assert_eq!(status, expect, "{p}");
    }
    plates[1] = again;
    for (i, grams) in [3.0, 4.5, 5.0].into_iter().enumerate() {
        let job = format!("Gift Box_plate_{}", i + 1);
        send(
            json!({"print": {"gcode_state": "PREPARE", "subtask_name": job, "task_id": "0",
            "gcode_file": format!("/data/Metadata/plate_{}.gcode", i + 1),
            "gcode_start_time": (1764530000 + i * 100).to_string()}}),
        );
        send(
            json!({"print": {"gcode_state": "RUNNING", "mc_percent": 50, "ams": {"tray_now": "2"}}}),
        );
        send(json!({"print": {"gcode_state": "FINISH", "mc_percent": 100}}));
        let id = plates[i]["id"].as_str().unwrap();
        let mut done = Value::Null;
        for _ in 0..200 {
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            let (_, p) = call(&app, Method::GET, &format!("/prints/{id}"), None).await;
            if p["awaiting_print"] == false && p["slots"][0]["status"] != "pending" {
                done = p;
                break;
            }
        }
        assert_eq!(done["name"], job.as_str(), "plate {i}: {done}");
        assert_eq!(done["slots"][0]["grams"].as_f64(), Some(grams), "{done}");
    }

    // "Print again" on the printer: the same task and name, which ends
    // again, is a print of its own, and takes what the last run took.
    let (_, before) = call(&app, Method::GET, &format!("/spools/{red_id}"), None).await;
    for _ in 0..2 {
        send(
            json!({"print": {"gcode_state": "PREPARE", "subtask_name": "Santa Puzzle_Face", "task_id": "0"}}),
        );
        send(
            json!({"print": {"gcode_state": "RUNNING", "mc_percent": 50, "ams": {"tray_now": "2"}}}),
        );
        send(json!({"print": {"gcode_state": "FINISH", "mc_percent": 100}}));
        tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
    }
    // Sent again from the slicer or started from the printer's list, it's
    // a new job to the printer (here a new start time, with no task); the
    // same name still finds its grams.
    send(
        json!({"print": {"gcode_state": "PREPARE", "subtask_name": "Santa Puzzle_Face", "task_id": "0",
        "gcode_start_time": "1764600000"}}),
    );
    send(json!({"print": {"gcode_state": "RUNNING", "mc_percent": 50, "ams": {"tray_now": "2"}}}));
    send(json!({"print": {"gcode_state": "FINISH", "mc_percent": 100}}));
    tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
    let list = prints().await;
    let again: Vec<&Value> = list
        .as_array()
        .unwrap()
        .iter()
        .filter(|p| p["name"] == "Santa Puzzle_Face")
        .collect();
    assert_eq!(again.len(), 4, "{list}");
    for p in &again {
        assert_eq!(p["slots"][0]["grams"].as_f64(), Some(6.0), "{p}");
        assert_eq!(p["slots"][0]["status"], "logged", "{p}");
    }
    let (_, after) = call(&app, Method::GET, &format!("/spools/{red_id}"), None).await;
    assert_eq!(
        before["remaining_weight_g"].as_f64().unwrap()
            - after["remaining_weight_g"].as_f64().unwrap(),
        18.0
    );
    task.abort();

    // The connection list shows it without its secret.
    let (_, conns) = call(&app, Method::GET, "/printer-connections", None).await;
    assert_eq!(conns[0]["serial"], "01S00A");
    assert_eq!(conns[0]["slots"][0]["slot"], 2);
    // Deleting the spool empties its slot.
    call(&app, Method::DELETE, &format!("/spools/{red_id}"), None).await;
    let (_, conns) = call(&app, Method::GET, "/printer-connections", None).await;
    assert_eq!(conns[0]["slots"], json!([]));
    let (status, _) = call(
        &app,
        Method::DELETE,
        &format!("/printers/{printer_id}/connection"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
}

/// A plate of 14 objects with one skipped part way: its pieces come from
/// the 3MF and go down by one, and the grams by an estimate.
#[tokio::test]
async fn a_bambu_print_with_a_skipped_object() {
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    let owner = rollcall::repo::accounts::find_by_username(&pool, "tester")
        .await
        .unwrap()
        .unwrap()
        .id;
    let (_, red) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Red", "#ff0000", 900.0)),
    )
    .await;
    let red_id = red["id"].as_str().unwrap().to_string();
    let (_, printer) = call(
        &app,
        Method::POST,
        "/printers",
        Some(json!({"name": "X1C"})),
    )
    .await;
    let printer_id = printer["id"].as_str().unwrap().to_string();
    let (status, body) = call(
        &app,
        Method::PUT,
        &format!("/printers/{printer_id}/connection"),
        Some(
            json!({"connector_id": null, "kind": "bambu", "host": "127.0.0.1", "serial": "01S00A",
                    "secret": "12345678", "enabled": false}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    call(
        &app,
        Method::PUT,
        &format!("/printers/{printer_id}/slots/2"),
        Some(json!({"spool_id": red_id})),
    )
    .await;
    let mut files = std::collections::HashMap::new();
    files.insert(
        "/cache/Earrings.gcode.3mf".to_string(),
        sim_bambu::three_mf_of("PETG", "#FF0000", "Bambu PETG HF @BBL X1C", "28", 14),
    );
    let sim = sim_bambu::start("01S00A", "12345678", files).await;
    let live = Arc::new(tokio::sync::RwLock::new(rollcall::models::Live::default()));
    let task = tokio::spawn(rollcall::connect::follow_bambu(
        pool.clone(),
        Default::default(),
        printer_id.parse().unwrap(),
        owner,
        rollcall::connect::bambu::Target {
            host: "127.0.0.1".into(),
            serial: "01S00A".into(),
            access_code: "12345678".into(),
            mqtt_port: sim.mqtt_port,
            ftps_port: sim.ftps_port,
            dial: rollcall::net::Reach::Anywhere.into(),
        },
        live,
    ));
    let send = |v: Value| sim.reports.send(v).unwrap();
    let wait_for = |n: usize, status: &'static str| {
        let app = app.clone();
        async move {
            for _ in 0..100 {
                let p = call(&app, Method::GET, "/prints", None).await.1;
                if p.as_array().unwrap().len() >= n && p[0]["slots"][0]["status"] == status {
                    return p;
                }
                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            }
            panic!("no print logged");
        }
    };
    send(
        json!({"print": {"command": "push_status", "gcode_state": "IDLE", "mc_percent": 0,
        "ams": {"ams": [{"id": "0", "tray": [
            {"id": "2", "tray_type": "PETG", "tray_color": "FF0000FF"}]}], "tray_now": "255"}}}),
    );
    // A plate of 14 objects, one skipped at 25%: 13 pieces, and the
    // skipped one's 2 g less the quarter it printed.
    send(
        json!({"print": {"gcode_state": "PREPARE", "subtask_name": "Earrings", "task_id": "5",
        "gcode_file": "/data/Metadata/plate_1.gcode", "gcode_start_time": "1764507200"}}),
    );
    send(json!({"print": {"gcode_state": "RUNNING", "mc_percent": 10, "ams": {"tray_now": "2"}}}));
    send(json!({"print": {"mc_percent": 25, "s_obj": [3]}}));
    send(json!({"print": {"gcode_state": "FINISH", "mc_percent": 100, "s_obj": [3]}}));
    let list = wait_for(1, "logged").await;
    let e = &list[0];
    assert_eq!(e["name"], "Earrings", "{e}");
    assert_eq!(e["slots"][0]["grams"].as_f64(), Some(26.5), "{e}");
    // Found, less the skipped one: a suggestion; the pieces are yours.
    assert_eq!(e["objects"], 13, "{e}");
    assert_eq!(e["pieces"], Value::Null, "{e}");
    assert_eq!(e["objects_skipped"], 1, "{e}");
    assert_eq!(e["skipped_grams"].as_f64(), Some(1.5), "{e}");
    assert_eq!(e["skipped_at"], 25, "{e}");
    task.abort();

    // A printer that shares no file: the slice the slicer script sent is
    // printed, with what was skipped taken off it.
    let sim = sim_bambu::start("01S00A", "12345678", Default::default()).await;
    let task = tokio::spawn(rollcall::connect::follow_bambu(
        pool.clone(),
        Default::default(),
        printer_id.parse().unwrap(),
        owner,
        rollcall::connect::bambu::Target {
            host: "127.0.0.1".into(),
            serial: "01S00A".into(),
            access_code: "12345678".into(),
            mqtt_port: sim.mqtt_port,
            ftps_port: sim.ftps_port,
            dial: rollcall::net::Reach::Anywhere.into(),
        },
        Arc::new(tokio::sync::RwLock::new(rollcall::models::Live::default())),
    ));
    let send = |v: Value| sim.reports.send(v).unwrap();
    send(
        json!({"print": {"command": "push_status", "gcode_state": "IDLE", "mc_percent": 0,
        "ams": {"ams": [{"id": "0", "tray": [
            {"id": "2", "tray_type": "PETG", "tray_color": "FF0000FF"}]}], "tray_now": "255"}}}),
    );
    let printed = |id: String| {
        let app = app.clone();
        async move {
            for _ in 0..100 {
                let (_, p) = call(&app, Method::GET, &format!("/prints/{id}"), None).await;
                if p["awaiting_print"] == false && p["slots"][0]["status"] == "logged" {
                    return p;
                }
                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            }
            panic!("the slice wasn't printed");
        }
    };
    let run = |name: &'static str, task: &'static str, start: &'static str| {
        send(
            json!({"print": {"gcode_state": "PREPARE", "subtask_name": name, "task_id": task,
            "gcode_file": "/data/Metadata/plate_1.gcode", "gcode_start_time": start}}),
        );
        send(json!({"print": {"gcode_state": "RUNNING", "mc_percent": 10,
            "ams": {"tray_now": "2"}}}));
        send(json!({"print": {"mc_percent": 25, "s_obj": [3]}}));
        send(json!({"print": {"gcode_state": "FINISH", "mc_percent": 100}}));
    };

    // 14 objects on the slice's plate (as a library model with one plate
    // gives it), and 7 pieces (pairs) set by hand; one skipped at 25%.
    let (status, slice) = post_slice(
        &app,
        "Studs",
        &orca_gcode(&[("Bambu PETG HF @BBL X1C", "28")]),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{slice}");
    let id = slice["id"].as_str().unwrap().to_string();
    let (status, _) = call(
        &app,
        Method::PUT,
        &format!("/prints/{id}"),
        Some(json!({ "project_id": null, "outcome": "success", "pieces": 7 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    pool.run(
        rollcall::db::q("UPDATE prints SET objects = 14 WHERE id = $1")
            .bind(uuid::Uuid::parse_str(&id).unwrap()),
    )
    .await
    .unwrap();
    run("Studs", "6", "1764510800");
    let p = printed(id.clone()).await;
    assert_eq!(p["slots"][0]["grams"].as_f64(), Some(26.5), "{p}");
    assert_eq!(p["objects"], 13, "{p}");
    // The pieces you set stay: the print's line says what was skipped.
    assert_eq!(p["pieces"], 7, "{p}");
    assert_eq!(p["objects_skipped"], 1, "{p}");
    assert_eq!(p["skipped_grams"].as_f64(), Some(1.5), "{p}");
    assert_eq!(p["skipped_at"], 25, "{p}");
    // The skip comes off as the slice is confirmed printed, so the same
    // report tried again doesn't take it off twice.
    let again = rollcall::repo::prints::printed(
        &pool,
        owner,
        uuid::Uuid::parse_str(&id).unwrap(),
        None,
        &Default::default(),
        true,
        (&[25], 100),
        &Default::default(),
    )
    .await;
    assert!(again.is_err(), "{again:?}");
    let (_, p) = call(&app, Method::GET, &format!("/prints/{id}"), None).await;
    assert_eq!(p["slots"][0]["grams"].as_f64(), Some(26.5), "{p}");
    assert_eq!(p["objects"], 13, "{p}");

    // Without a count, the skip is noted and the grams stay.
    let (_, slice) = post_slice(
        &app,
        "Hooks",
        &orca_gcode(&[("Bambu PETG HF @BBL X1C", "10")]),
    )
    .await;
    let id = slice["id"].as_str().unwrap().to_string();
    run("Hooks", "7", "1764514400");
    let p = printed(id).await;
    assert_eq!(p["slots"][0]["grams"].as_f64(), Some(10.0), "{p}");
    assert_eq!(p["objects"], Value::Null, "{p}");
    assert_eq!(p["pieces"], Value::Null, "{p}");
    assert_eq!(p["objects_skipped"], 1, "{p}");
    assert_eq!(p["skipped_grams"], Value::Null, "{p}");
    assert_eq!(p["skipped_at"], 25, "{p}");
    task.abort();
}

/// What the log holds, for a test that reads it.
#[derive(Clone, Default)]
struct Captured(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);

impl std::io::Write for Captured {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[tokio::test]
async fn bambu_rfid_tags_pick_the_spool() {
    use rollcall::repo::connections::{TagSeen, match_tags};
    use std::collections::BTreeMap;
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    let owner = rollcall::repo::accounts::find_by_username(&pool, "tester")
        .await
        .unwrap()
        .unwrap()
        .id;
    let mut ids = Vec::new();
    for (name, hex) in [
        ("Red", "#ff0000"),
        ("Blue", "#0000ff"),
        ("Green", "#00ff00"),
    ] {
        let (_, s) = call(
            &app,
            Method::POST,
            "/spools",
            Some(new_spool(name, hex, 900.0)),
        )
        .await;
        ids.push(s["id"].as_str().unwrap().to_string());
    }
    let (red, blue, green) = (ids[0].clone(), ids[1].clone(), ids[2].clone());
    let (_, printer) = call(
        &app,
        Method::POST,
        "/printers",
        Some(json!({"name": "P1S"})),
    )
    .await;
    let printer_id = printer["id"].as_str().unwrap().to_string();
    call(
        &app,
        Method::PUT,
        &format!("/printers/{printer_id}/connection"),
        Some(
            json!({"connector_id": null, "kind": "bambu", "host": "127.0.0.1", "serial": "01P00A",
                    "secret": "12345678", "enabled": false}),
        ),
    )
    .await;
    // Red is picked for AMS 1 slot 1 by hand.
    call(
        &app,
        Method::PUT,
        &format!("/printers/{printer_id}/slots/0"),
        Some(json!({"spool_id": red})),
    )
    .await;

    let sim = sim_bambu::start("01P00A", "12345678", Default::default()).await;
    let live = Arc::new(tokio::sync::RwLock::new(rollcall::models::Live::default()));
    let task = tokio::spawn(rollcall::connect::follow_bambu(
        pool.clone(),
        Default::default(),
        printer_id.parse().unwrap(),
        owner,
        rollcall::connect::bambu::Target {
            host: "127.0.0.1".into(),
            serial: "01P00A".into(),
            access_code: "12345678".into(),
            mqtt_port: sim.mqtt_port,
            ftps_port: sim.ftps_port,
            dial: rollcall::net::Reach::Anywhere.into(),
        },
        live.clone(),
    ));
    let tray = |uuid: &str| {
        json!({"id": "0", "tray_type": "PLA", "tray_color": "FF0000FF",
               "tray_uuid": uuid, "tag_uid": "04A1B2C3D4E5F6A7"})
    };
    let report = |trays: Vec<Value>| {
        json!({"print": {"gcode_state": "IDLE",
        "ams": {"ams": [{"id": "0", "tray": trays}], "tray_now": "255"}}})
    };
    let tag_of = |id: String| {
        let app = app.clone();
        async move {
            call(&app, Method::GET, &format!("/spools/{id}"), None)
                .await
                .1["printer_tag"]
                .clone()
        }
    };
    let slots = || {
        let app = app.clone();
        async move {
            call(&app, Method::GET, "/printer-connections", None)
                .await
                .1[0]["slots"]
                .clone()
        }
    };
    macro_rules! until {
        ($what:expr, $cond:expr) => {{
            let mut ok = false;
            for _ in 0..100 {
                if $cond {
                    ok = true;
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            }
            assert!(ok, $what);
        }};
    }

    // The tag in Red's slot gets linked to Red.
    let uuid_red = "A1B2C3D4E5F60718293A4B5C6D7E8F90";
    sim.reports.send(report(vec![tray(uuid_red)])).unwrap();
    until!("red linked", tag_of(red.clone()).await == uuid_red);
    assert_eq!(live.read().await.trays[0].tag.as_deref(), Some(uuid_red));

    // Another spool loaded in its place: the slot waits for a pick.
    let uuid_blue = "0BADC0FFEE0BADC0FFEE0BADC0FFEE00";
    sim.reports.send(report(vec![tray(uuid_blue)])).unwrap();
    until!("slot emptied", slots().await == json!([]));
    // Red back in slot 2 goes there by itself.
    let mut red_back = tray(uuid_red);
    red_back["id"] = json!("1");
    sim.reports
        .send(report(vec![tray(uuid_blue), red_back]))
        .unwrap();
    until!(
        "red placed",
        slots().await == json!([{"slot": 1, "spool_id": red}])
    );
    task.abort();

    // Matching straight away, as the half-minute check does.
    let pid: uuid::Uuid = printer_id.parse().unwrap();
    let tags = vec![(0, uuid_blue.to_string()), (1, uuid_red.to_string())];
    let (seen, _) = match_tags(&pool, owner, pid, &tags, &BTreeMap::new())
        .await
        .unwrap();
    // Blue picked by hand for the slot it sits in: its tag gets linked.
    call(
        &app,
        Method::PUT,
        &format!("/printers/{printer_id}/slots/0"),
        Some(json!({"spool_id": blue})),
    )
    .await;
    let (seen, changed) = match_tags(&pool, owner, pid, &tags, &seen).await.unwrap();
    assert!(changed);
    assert_eq!(tag_of(blue.clone()).await, uuid_blue);
    // Picking Green instead while the same spool stays loaded moves the tag.
    call(
        &app,
        Method::PUT,
        &format!("/printers/{printer_id}/slots/0"),
        Some(json!({"spool_id": green})),
    )
    .await;
    let (seen, _) = match_tags(&pool, owner, pid, &tags, &seen).await.unwrap();
    assert_eq!(tag_of(green.clone()).await, uuid_blue);
    assert_eq!(tag_of(blue.clone()).await, Value::Null);
    // Emptying a slot by hand sticks while the same spool stays loaded.
    call(
        &app,
        Method::PUT,
        &format!("/printers/{printer_id}/slots/1"),
        Some(json!({"spool_id": null})),
    )
    .await;
    // Said once in the log at Debug, not on every report after.
    let logged = Captured::default();
    let writer = logged.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::DEBUG)
        .with_ansi(false)
        .with_writer(move || writer.clone())
        .finish();
    let quiet = tracing::subscriber::set_default(subscriber);
    let (seen, _) = match_tags(&pool, owner, pid, &tags, &seen).await.unwrap();
    let (_, changed) = match_tags(&pool, owner, pid, &tags, &seen).await.unwrap();
    let (_, _) = match_tags(&pool, owner, pid, &tags, &seen).await.unwrap();
    drop(quiet);
    let text = String::from_utf8(logged.0.lock().unwrap().clone()).unwrap();
    assert_eq!(text.matches("emptied by hand").count(), 1, "{text}");
    assert!(!changed);
    assert_eq!(
        seen.get(&1),
        Some(&TagSeen {
            tag: uuid_red.into(),
            spool_id: Some(red.parse().unwrap()),
            emptied: true,
        })
    );
    assert_eq!(slots().await, json!([{"slot": 0, "spool_id": green}]));

    // The spool page can forget a tag.
    let (status, g) = call(
        &app,
        Method::DELETE,
        &format!("/spools/{green}/printer-tag"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{g}");
    assert_eq!(g["printer_tag"], Value::Null);
}

#[tokio::test]
async fn finds_a_bambu_print_file_under_another_name() {
    use rollcall::connect::bambu::{Target, fetch_print};
    let mut files = std::collections::HashMap::new();
    // Sent from MakerWorld: the job adds the plate's name to the file's.
    files.insert(
        "/cache/Spinning Tree.3mf".to_string(),
        sim_bambu::three_mf("PLA", "#00AA00", "Bambu PLA Basic @BBL X1C", "42.5"),
    );
    files.insert(
        "/cache/Older.3mf".to_string(),
        sim_bambu::three_mf("PETG", "#FF0000", "Bambu PETG HF @BBL X1C", "3"),
    );
    files.insert(
        "/cache/Zz newest.gcode.3mf".to_string(),
        sim_bambu::three_mf("ABS", "#000000", "Bambu ABS @BBL X1C", "7.25"),
    );
    let sim = sim_bambu::start("01S00F", "12345678", files).await;
    let target = Target {
        host: "127.0.0.1".into(),
        serial: "01S00F".into(),
        access_code: "12345678".into(),
        mqtt_port: sim.mqtt_port,
        ftps_port: sim.ftps_port,
        dial: rollcall::net::Reach::Anywhere.into(),
    };
    let config = rollcall::connect::tls::printer_config();
    let grams = |p: Option<rollcall::gcode::SlicedPrint>| {
        p.map(|p| {
            p.slots
                .iter()
                .map(|s| s.grams.to_string())
                .collect::<Vec<_>>()
        })
    };

    let close = fetch_print(
        config.clone(),
        &target,
        "Spinning_Tree_Tree Parts",
        Some("/data/Metadata/plate_1.gcode"),
    )
    .await
    .unwrap();
    assert_eq!(grams(close), Some(vec!["42.5".to_string()]));
    // Nothing like its name: the newest print file in cache/.
    let newest = fetch_print(config.clone(), &target, "Something%20else", None)
        .await
        .unwrap();
    assert_eq!(grams(newest), Some(vec!["7.25".to_string()]));
    // The path the printer reports comes first.
    let reported = fetch_print(
        config,
        &target,
        "Spinning Tree",
        Some("ftp://cache/Older.3mf"),
    )
    .await
    .unwrap();
    assert_eq!(grams(reported), Some(vec!["3".to_string()]));
}

#[tokio::test]
async fn finds_a_bambu_print_file_in_internal_storage() {
    use rollcall::connect::bambu::{Target, fetch_print};
    // A printer with internal storage, printing again from its screen: the
    // file is in a folder of its own, without the `*`s of the job's name.
    let mut files = std::collections::HashMap::new();
    files.insert(
        "/model_store/Spinning_Snowman_NoAMS_(3MF_A1_Mini)_Snowman 1,3 and Head 1,2.gcode.3mf"
            .to_string(),
        sim_bambu::three_mf("PLA", "#FFFFFF", "Bambu PLA Basic @BBL X2D", "18.4"),
    );
    files.insert(
        "/model_store/Zz newer.gcode.3mf".to_string(),
        sim_bambu::three_mf("PETG", "#FF0000", "Bambu PETG HF @BBL X2D", "3"),
    );
    files.insert("/timelapse/video.mp4".to_string(), b"not a print".to_vec());
    let sim = sim_bambu::start("01S00F", "12345678", files).await;
    let target = Target {
        host: "127.0.0.1".into(),
        serial: "01S00F".into(),
        access_code: "12345678".into(),
        mqtt_port: sim.mqtt_port,
        ftps_port: sim.ftps_port,
        dial: rollcall::net::Reach::Anywhere.into(),
    };
    let print = fetch_print(
        rollcall::connect::tls::printer_config(),
        &target,
        "Spinning_Snowman*NoAMS*(3MF_A1_Mini)_Snowman 1,3 and Head 1,2",
        Some("/data/Metadata/plate_5.gcode"),
    )
    .await
    .unwrap()
    .expect("found the print file");
    assert_eq!(print.slots.len(), 1);
    assert_eq!(print.slots[0].grams.to_string(), "18.4");
}

/// A Bambu Lab printer that shares no print file: the AMS's count of what
/// its spools lost over the print is offered as an estimate of the grams,
/// which the person still confirms, and the AMS's humidity is noted for the
/// spools in it.
#[tokio::test]
async fn bambu_ams_estimates_grams_and_notes_humidity() {
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    let owner = rollcall::repo::accounts::find_by_username(&pool, "tester")
        .await
        .unwrap()
        .unwrap()
        .id;
    let (_, red) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Red", "#ff0000", 900.0)),
    )
    .await;
    let red_id = red["id"].as_str().unwrap().to_string();
    let (_, printer) = call(
        &app,
        Method::POST,
        "/printers",
        Some(json!({"name": "P3C"})),
    )
    .await;
    let printer_id = printer["id"].as_str().unwrap().to_string();
    let (status, body) = call(
        &app,
        Method::PUT,
        &format!("/printers/{printer_id}/connection"),
        Some(
            json!({"connector_id": null, "kind": "bambu", "host": "127.0.0.1", "serial": "01P00C",
                    "secret": "12345678", "enabled": false}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    // The red spool is in the second AMS, slot 2: unit 1, tray 1, slot 5.
    let (status, _) = call(
        &app,
        Method::PUT,
        &format!("/printers/{printer_id}/slots/5"),
        Some(json!({"spool_id": red_id})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let sim = sim_bambu::start("01P00C", "12345678", Default::default()).await;
    let live = Arc::new(tokio::sync::RwLock::new(rollcall::models::Live::default()));
    let task = tokio::spawn(rollcall::connect::follow_bambu(
        pool.clone(),
        Default::default(),
        printer_id.parse().unwrap(),
        owner,
        rollcall::connect::bambu::Target {
            host: "127.0.0.1".into(),
            serial: "01P00C".into(),
            access_code: "12345678".into(),
            mqtt_port: sim.mqtt_port,
            ftps_port: sim.ftps_port,
            dial: rollcall::net::Reach::Anywhere.into(),
        },
        live.clone(),
    ));
    let send = |v: Value| sim.reports.send(v).unwrap();
    // What the AMS units hold, as the printer reports it: `remain` is the
    // percent left of `tray_weight` grams, `humidity_raw` the percent of
    // humidity, `humidity` its level (5 is dry).
    let ams = |remain: i64, tray_now: &str| {
        json!({"ams": [
            {"id": "0", "humidity": "5", "temp": "24.0", "tray": [
                {"id": "0", "remain": 60, "tray_type": "PLA", "tray_color": "FFFFFFFF",
                 "tray_weight": "1000"}]},
            {"id": "1", "humidity": "2", "humidity_raw": "41", "temp": "25.5", "tray": [
                {"id": "1", "remain": remain, "tray_type": "PETG", "tray_color": "FF0000FF",
                 "tray_weight": "1000"}]}
        ], "tray_now": tray_now})
    };
    send(
        json!({"print": {"command": "push_status", "gcode_state": "IDLE", "mc_percent": 0,
        "print_error": 0, "hms": [], "ams": ams(85, "255")}}),
    );
    send(
        json!({"print": {"gcode_state": "PREPARE", "subtask_name": "Bracket", "task_id": "0",
        "gcode_file": "/data/Metadata/plate_1.gcode", "gcode_start_time": "1764600000"}}),
    );
    send(json!({"print": {"gcode_state": "RUNNING", "mc_percent": 40, "ams": ams(84, "5")}}));
    send(json!({"print": {"gcode_state": "FINISH", "mc_percent": 100, "ams": ams(82, "5")}}));
    let prints = || {
        let app = app.clone();
        async move { call(&app, Method::GET, "/prints", None).await.1 }
    };
    let mut list = Value::Null;
    for _ in 0..150 {
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        list = prints().await;
        if list.as_array().is_some_and(|l| l.len() == 1) {
            break;
        }
    }
    let bracket = &list[0];
    assert_eq!(bracket["name"], "Bracket", "{list}");
    let slot = &bracket["slots"][0];
    assert!(slot["grams"].is_null());
    assert_eq!(slot["status"], "pending");
    assert_eq!(slot["spool_id"], red_id.as_str());
    assert_eq!(slot["printer_slot"], 5);
    assert_eq!(slot["printer_slot_label"], "AMS 2 · slot 2");
    // 3% of a 1 kg spool. Nothing was taken off the spool for it.
    assert_eq!(slot["estimated_grams"].as_f64(), Some(30.0), "{slot}");
    let (_, spool) = call(&app, Method::GET, &format!("/spools/{red_id}"), None).await;
    assert_eq!(spool["remaining_weight_g"].as_f64(), Some(900.0));

    // The count settles a moment after the print: the estimate follows.
    send(json!({"print": {"ams": ams(81, "255")}}));
    let mut settled = Value::Null;
    for _ in 0..50 {
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        settled = prints().await[0]["slots"][0].clone();
        if settled["estimated_grams"].as_f64() == Some(40.0) {
            break;
        }
    }
    assert_eq!(settled["estimated_grams"].as_f64(), Some(40.0), "{settled}");
    // The person confirms it (here, with another number): only then is the
    // spool lighter.
    let id = bracket["id"].as_str().unwrap();
    let (status, done) = call(
        &app,
        Method::PUT,
        &format!("/prints/{id}/slots/1"),
        Some(json!({"spool_id": red_id, "grams": 37.5})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{done}");
    assert_eq!(done["slots"][0]["status"], "logged");
    let (_, spool) = call(&app, Method::GET, &format!("/spools/{red_id}"), None).await;
    assert_eq!(spool["remaining_weight_g"].as_f64(), Some(862.5));

    // The AMS the spool sits in reported its humidity in percent: noted
    // once for the spool, however many reports came.
    let (_, readings) = call(
        &app,
        Method::GET,
        &format!("/spools/{red_id}/humidity"),
        None,
    )
    .await;
    assert_eq!(readings.as_array().unwrap().len(), 1, "{readings}");
    assert_eq!(readings[0]["humidity_pct"].as_f64(), Some(41.0));
    assert_eq!(readings[0]["temperature_c"].as_f64(), Some(25.5));
    assert_eq!(readings[0]["note"], "From AMS 2");

    // The printer's card: the trays by unit, the units' air, and a fault
    // while the printer reports one.
    send(json!({"print": {"print_error": 117473286,
        "hms": [{"attr": 117448704, "code": 131073}]}}));
    let mut faults = Vec::new();
    for _ in 0..50 {
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        faults = live.read().await.faults.clone();
        if faults.len() == 2 {
            break;
        }
    }
    let codes: Vec<&str> = faults.iter().map(|f| f.code.as_str()).collect();
    assert_eq!(codes, ["0700_8006", "HMS_0700_2000_0002_0001"]);
    {
        let l = live.read().await;
        let tray = l.trays.iter().find(|t| t.slot == 5).unwrap();
        assert_eq!((tray.unit, tray.position), (Some(1), Some(1)));
        assert_eq!(tray.remain_pct, Some(81));
        assert_eq!(l.ams.len(), 2);
        assert_eq!(l.ams[0].humidity_level, Some(1));
        assert_eq!(l.ams[1].humidity_pct, Some(41));
        assert_eq!(l.ams[1].label, "AMS 2");
    }
    task.abort();
}

/// What a printer itself says is wrong (HMS messages, print errors) goes
/// out through the `printer_error` event, once for each.
#[tokio::test]
async fn printer_faults_are_told_once_each() {
    use rollcall::models::{Fault, LinkState, Live};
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
        Some(json!({ "name": "X2D" })),
    )
    .await;
    let pid = printer["id"].as_str().unwrap().to_string();
    let printer_id: uuid::Uuid = pid.parse().unwrap();
    let (status, body) = call(
        &app,
        Method::PUT,
        &format!("/printers/{pid}/connection"),
        Some(
            json!({ "connector_id": null, "kind": "bambu", "host": "192.0.2.1", "serial": "01X", "secret": "12345678" }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let fault = |code: &str| Fault {
        code: code.into(),
        text: format!("The printer stopped with error {code}."),
    };
    let pretend = |faults: Vec<Fault>| {
        let printers = st.printers.clone();
        let live = Live {
            state: LinkState::Online,
            print_state: Some("PAUSE".into()),
            job: Some("Benchy".into()),
            faults,
            ..Default::default()
        };
        async move { printers.pretend(printer_id, live).await }
    };
    let messages = |got: &Arc<std::sync::Mutex<Vec<(HeaderMap, Value)>>>| -> Vec<(String, String)> {
        got.lock()
            .unwrap()
            .iter()
            .map(|g| {
                (
                    g.1["event"].as_str().unwrap_or_default().to_string(),
                    g.1["message"].as_str().unwrap_or_default().to_string(),
                )
            })
            .collect()
    };
    pretend(vec![]).await;
    st.notify.scan(me).await.unwrap();
    assert!(messages(&got).is_empty());

    pretend(vec![fault("0700_8006")]).await;
    st.notify.scan(me).await.unwrap();
    st.notify.scan(me).await.unwrap();
    assert_eq!(
        messages(&got),
        [(
            "printer_error".to_string(),
            "X2D: The printer stopped with error 0700_8006. (on Benchy)".to_string()
        )]
    );
    // A second fault is told by itself; the first isn't told again.
    pretend(vec![fault("0700_8006"), fault("HMS_0300_0100_0001_0007")]).await;
    st.notify.scan(me).await.unwrap();
    st.notify.scan(me).await.unwrap();
    let told = messages(&got);
    assert_eq!(told.len(), 2, "{told:?}");
    assert!(told[1].1.contains("HMS_0300_0100_0001_0007"), "{told:?}");
    // Cleared, then back: that's a new fault.
    pretend(vec![]).await;
    st.notify.scan(me).await.unwrap();
    pretend(vec![fault("0700_8006")]).await;
    st.notify.scan(me).await.unwrap();
    assert_eq!(messages(&got).len(), 3);
}

/// "Slice all" sends each plate under a temporary name of its own. Printed
/// out of order, each print takes the plate whose grams it matches; with
/// nothing to match, the first plate waiting.
#[tokio::test]
async fn plates_printed_out_of_order_find_their_own_slice() {
    use rollcall::{
        gcode::{SlicedPrint, SlotUsage},
        repo::prints::{UsedTray, create_from_printer, create_needing_grams},
    };
    use rust_decimal::Decimal;
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    let owner = rollcall::repo::accounts::find_by_username(&pool, "tester")
        .await
        .unwrap()
        .unwrap()
        .id;
    let (_, printer) = call(
        &app,
        Method::POST,
        "/printers",
        Some(json!({"name": "X1C"})),
    )
    .await;
    let printer_id = uuid::Uuid::parse_str(printer["id"].as_str().unwrap()).unwrap();
    let mut plates = Vec::new();
    for (n, grams) in [("0", "3"), ("1", "40"), ("2", "80")] {
        let (status, p) = post_slice(
            &app,
            &format!(".777.{n}"),
            &orca_gcode(&[("Generic PETG", grams)]),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{p}");
        plates.push(uuid::Uuid::parse_str(p["id"].as_str().unwrap()).unwrap());
    }
    let waiting = |id: uuid::Uuid| {
        let app = app.clone();
        async move {
            let (status, p) = call(&app, Method::GET, &format!("/prints/{id}"), None).await;
            status == StatusCode::OK && p["awaiting_print"] == true
        }
    };

    // The second plate first, from a printer whose AMS counted about 38 g
    // gone: the 40 g plate, not the first. A rough count drops nothing.
    let tray = UsedTray {
        printer_slot: Some(0),
        estimated_grams: Some(Decimal::from(38)),
        ..Default::default()
    };
    let print = create_needing_grams(
        &pool,
        owner,
        printer_id,
        "job-2",
        "Gift Box_plate_2",
        &[tray],
        true,
        (&[], 100),
        &|_| Default::default(),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(print.id, plates[1], "{print:?}");
    assert_eq!(print.name, "Gift Box_plate_2");
    assert!(waiting(plates[0]).await);
    assert!(waiting(plates[2]).await);

    // Then the third, from a printer that read its own file: its record
    // wins and the third plate's slice goes. The first plate, still
    // waiting before it, was only sliced to look at: it goes too.
    let file = SlicedPrint {
        slots: vec![SlotUsage {
            slot: 1,
            grams: Decimal::from(80),
            profile: None,
            filament_type: None,
            color_hex: None,
        }],
        ..Default::default()
    };
    let (_, created) = create_from_printer(
        &pool,
        owner,
        printer_id,
        "job-3",
        "Gift Box_plate_3",
        &file,
        &file,
        &Default::default(),
        true,
        &Default::default(),
    )
    .await
    .unwrap();
    assert!(created);
    assert!(!waiting(plates[2]).await, "the third plate's slice stayed");
    assert!(!waiting(plates[0]).await, "the skipped plate stayed");

    // The same plate sliced again replaces only itself.
    let (_, unprinted) = post_slice(&app, ".777.3", &orca_gcode(&[("Generic PETG", "9")])).await;
    let unprinted = uuid::Uuid::parse_str(unprinted["id"].as_str().unwrap()).unwrap();
    let (_, again) = post_slice(&app, ".777.3", &orca_gcode(&[("Generic PETG", "9.5")])).await;
    assert!(waiting(uuid::Uuid::parse_str(again["id"].as_str().unwrap()).unwrap()).await);
    assert!(
        !waiting(unprinted).await,
        "the plate sliced again stayed twice"
    );

    // A temporary name nothing took in a day goes: nothing takes it now.
    let stale = uuid::Uuid::parse_str(again["id"].as_str().unwrap()).unwrap();
    pool.run(
        rollcall::db::q("UPDATE prints SET created_at = $1 WHERE id = $2")
            .bind(chrono::Utc::now() - chrono::Duration::hours(25))
            .bind(stale),
    )
    .await
    .unwrap();
    post_slice(&app, "Benchy", &orca_gcode(&[("Generic PETG", "12")])).await;
    assert!(!waiting(stale).await, "a day-old temp slice stayed");
}

/// "Slice all", one plate printed, and a while later something else is
/// sliced (or one plate sliced again) before the next plate prints: the
/// plates still waiting stay, and each print finds its own plate by what it
/// used. A printer's own file that matches no slice takes none.
#[tokio::test]
async fn plates_of_a_slice_all_outlast_a_later_slice() {
    use rollcall::{
        gcode::{SlicedPrint, SlotUsage},
        repo::prints::{UsedTray, create_from_printer, create_needing_grams},
    };
    use rust_decimal::Decimal;
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    let owner = rollcall::repo::accounts::find_by_username(&pool, "tester")
        .await
        .unwrap()
        .unwrap()
        .id;
    let (_, printer) = call(
        &app,
        Method::POST,
        "/printers",
        Some(json!({"name": "X1C"})),
    )
    .await;
    let printer_id = uuid::Uuid::parse_str(printer["id"].as_str().unwrap()).unwrap();
    let mut plates = Vec::new();
    for (n, grams) in [("0", "10"), ("1", "40"), ("2", "80"), ("3", "150")] {
        let (_, p) = post_slice(
            &app,
            &format!(".999.{n}"),
            &orca_gcode(&[("Generic PETG", grams)]),
        )
        .await;
        plates.push(uuid::Uuid::parse_str(p["id"].as_str().unwrap()).unwrap());
    }
    // Sliced half an hour ago.
    pool.run(
        rollcall::db::q("UPDATE prints SET created_at = $1 WHERE owner_id = $2")
            .bind(chrono::Utc::now() - chrono::Duration::minutes(30))
            .bind(owner),
    )
    .await
    .unwrap();
    let waiting = |id: uuid::Uuid| {
        let app = app.clone();
        async move {
            let (status, p) = call(&app, Method::GET, &format!("/prints/{id}"), None).await;
            status == StatusCode::OK && p["awaiting_print"] == true
        }
    };
    let tray = |grams: i64| UsedTray {
        printer_slot: Some(0),
        estimated_grams: Some(Decimal::from(grams)),
        ..Default::default()
    };

    // The first plate prints.
    let print = create_needing_grams(
        &pool,
        owner,
        printer_id,
        "job-1",
        "Gift Box_plate_1",
        &[tray(11)],
        true,
        (&[], 100),
        &|_| Default::default(),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(print.id, plates[0], "{print:?}");

    // Another project, and the fourth plate again, from the same slicer.
    let (_, other) = post_slice(&app, ".1000.0", &orca_gcode(&[("Generic PETG", "25")])).await;
    let other = uuid::Uuid::parse_str(other["id"].as_str().unwrap()).unwrap();
    let (_, fourth) = post_slice(&app, ".999.3", &orca_gcode(&[("Generic PETG", "151")])).await;
    plates[3] = uuid::Uuid::parse_str(fourth["id"].as_str().unwrap()).unwrap();
    for (i, plate) in plates.iter().enumerate().skip(1) {
        assert!(waiting(*plate).await, "plate {i} was dropped");
    }
    assert!(waiting(other).await);

    // The second plate, from a printer whose AMS counted about 38 g: its
    // own slice, not the newest one.
    let print = create_needing_grams(
        &pool,
        owner,
        printer_id,
        "job-2",
        "Gift Box_plate_2",
        &[tray(38)],
        true,
        (&[], 100),
        &|_| Default::default(),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(print.id, plates[1], "{print:?}");
    assert!(waiting(other).await);

    // A print from the printer's own file that is none of them (500 g):
    // no waiting slice is taken for it.
    let file = |grams: i64| SlicedPrint {
        slots: vec![SlotUsage {
            slot: 1,
            grams: Decimal::from(grams),
            profile: None,
            filament_type: None,
            color_hex: None,
        }],
        ..Default::default()
    };
    let (print, _) = create_from_printer(
        &pool,
        owner,
        printer_id,
        "job-x",
        "Something else",
        &file(500),
        &file(500),
        &Default::default(),
        true,
        &Default::default(),
    )
    .await
    .unwrap();
    assert!(
        ![plates[2], plates[3], other].contains(&print.id),
        "{print:?}"
    );
    for id in [plates[2], plates[3], other] {
        assert!(waiting(id).await, "a slice was taken for another print");
    }

    // The fourth plate, from its own file: the third, before it, was
    // skipped and goes; the other project's slice stays.
    let (_, created) = create_from_printer(
        &pool,
        owner,
        printer_id,
        "job-4",
        "Gift Box_plate_4",
        &file(151),
        &file(151),
        &Default::default(),
        true,
        &Default::default(),
    )
    .await
    .unwrap();
    assert!(created);
    assert!(!waiting(plates[3]).await, "the fourth plate's slice stayed");
    assert!(!waiting(plates[2]).await, "the skipped plate stayed");
    assert!(
        waiting(other).await,
        "another run's slice went with the skipped plate"
    );
}

/// A print stopped part way, or with objects skipped, used less than its
/// plate: what it used can't say which plate it was, so the plates go in
/// order rather than the smaller plate being taken for it.
#[tokio::test]
async fn a_stopped_plate_is_not_matched_by_what_it_used() {
    use rollcall::{
        gcode::{SlicedPrint, SlotUsage},
        repo::prints::{UsedTray, create_from_printer, create_needing_grams},
    };
    use rust_decimal::Decimal;
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    let owner = rollcall::repo::accounts::find_by_username(&pool, "tester")
        .await
        .unwrap()
        .unwrap()
        .id;
    let (_, printer) = call(
        &app,
        Method::POST,
        "/printers",
        Some(json!({"name": "X1C"})),
    )
    .await;
    let printer_id = uuid::Uuid::parse_str(printer["id"].as_str().unwrap()).unwrap();
    let mut plates = Vec::new();
    for (n, grams) in [("0", "80"), ("1", "40"), ("2", "80")] {
        let (_, p) = post_slice(
            &app,
            &format!(".888.{n}"),
            &orca_gcode(&[("Generic PETG", grams)]),
        )
        .await;
        plates.push(uuid::Uuid::parse_str(p["id"].as_str().unwrap()).unwrap());
    }
    let waiting = |id: uuid::Uuid| {
        let app = app.clone();
        async move {
            let (status, p) = call(&app, Method::GET, &format!("/prints/{id}"), None).await;
            status == StatusCode::OK && p["awaiting_print"] == true
        }
    };
    // The 80 g plate stopped half way, from its own file: 40 g used. Its
    // file says 80 g, like the first plate's, so the first plate's slice
    // goes, by order, and the 40 g plate stays.
    let grams = |g: i64| SlicedPrint {
        slots: vec![SlotUsage {
            slot: 1,
            grams: Decimal::from(g),
            profile: None,
            filament_type: None,
            color_hex: None,
        }],
        ..Default::default()
    };
    create_from_printer(
        &pool,
        owner,
        printer_id,
        "job-a",
        "Box_plate_2",
        &grams(40),
        &grams(80),
        &Default::default(),
        false,
        &Default::default(),
    )
    .await
    .unwrap();
    assert!(!waiting(plates[0]).await);
    assert!(waiting(plates[1]).await, "the 40 g plate was taken");
    // An 80 g AMS count with an object skipped: by order, the 40 g plate.
    let tray = UsedTray {
        printer_slot: Some(0),
        estimated_grams: Some(Decimal::from(80)),
        ..Default::default()
    };
    let print = create_needing_grams(
        &pool,
        owner,
        printer_id,
        "job-b",
        "Box_plate_4",
        &[tray],
        true,
        (&[50], 100),
        &|_| Default::default(),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(print.id, plates[1], "{print:?}");
}

/// A plate of a Slice all that fails is told apart by its printer's copy of
/// the file, the whole plate's grams, not what it used: its own slice goes
/// (the printer's record takes its place), and the plates before it still
/// wait, as they may print next.
#[tokio::test]
async fn a_failed_plate_takes_its_own_slice() {
    use rollcall::{
        gcode::{SlicedPrint, SlotUsage},
        repo::prints::create_from_printer,
    };
    use rust_decimal::Decimal;
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    let owner = rollcall::repo::accounts::find_by_username(&pool, "tester")
        .await
        .unwrap()
        .unwrap()
        .id;
    let (_, printer) = call(
        &app,
        Method::POST,
        "/printers",
        Some(json!({"name": "X1C"})),
    )
    .await;
    let printer_id = uuid::Uuid::parse_str(printer["id"].as_str().unwrap()).unwrap();
    let mut plates = Vec::new();
    for (n, grams) in [("1", "30"), ("2", "60"), ("3", "90")] {
        let (_, p) = post_slice(
            &app,
            &format!(".555.{n}"),
            &orca_gcode(&[("Generic PETG", grams)]),
        )
        .await;
        plates.push(uuid::Uuid::parse_str(p["id"].as_str().unwrap()).unwrap());
    }
    let waiting = |id: uuid::Uuid| {
        let app = app.clone();
        async move {
            let (status, p) = call(&app, Method::GET, &format!("/prints/{id}"), None).await;
            status == StatusCode::OK && p["awaiting_print"] == true
        }
    };
    let grams = |g: i64| SlicedPrint {
        slots: vec![SlotUsage {
            slot: 1,
            grams: Decimal::from(g),
            profile: None,
            filament_type: None,
            color_hex: None,
        }],
        ..Default::default()
    };
    // The third plate fails at 10%: 9 g of its 90.
    create_from_printer(
        &pool,
        owner,
        printer_id,
        "job-3",
        "Box_plate_3 (stopped at 10%)",
        &grams(9),
        &grams(90),
        &Default::default(),
        false,
        &Default::default(),
    )
    .await
    .unwrap();
    assert!(!waiting(plates[2]).await, "the third plate's slice stayed");
    assert!(
        waiting(plates[0]).await,
        "the first plate's slice was taken"
    );
    assert!(
        waiting(plates[1]).await,
        "the second plate's slice was taken"
    );
    // The first prints whole, then: its own slice goes.
    create_from_printer(
        &pool,
        owner,
        printer_id,
        "job-1",
        "Box_plate_1",
        &grams(30),
        &grams(30),
        &Default::default(),
        true,
        &Default::default(),
    )
    .await
    .unwrap();
    assert!(!waiting(plates[0]).await, "the first plate's slice stayed");
    assert!(waiting(plates[1]).await);
}

/// A plate of a project prints while the next is sliced under the same
/// name (the slicer names a project's plates alike): the slice the printer
/// started is marked as printing there, so the new slice doesn't replace
/// it, and the job takes it, not the newer one, when it ends.
#[tokio::test]
async fn a_slice_printing_outlasts_the_next_plate_sliced() {
    use rollcall::repo::prints::{UsedTray, create_needing_grams, mark_printing};
    use rust_decimal::Decimal;
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    let owner = rollcall::repo::accounts::find_by_username(&pool, "tester")
        .await
        .unwrap()
        .unwrap()
        .id;
    let mut printers = Vec::new();
    for name in ["X1C", "P1S"] {
        let (_, p) = call(&app, Method::POST, "/printers", Some(json!({"name": name}))).await;
        printers.push(uuid::Uuid::parse_str(p["id"].as_str().unwrap()).unwrap());
    }
    let (x1c, p1s) = (printers[0], printers[1]);
    let slice = |grams: &'static str| {
        let app = app.clone();
        async move {
            let (status, p) =
                post_slice(&app, "Gift%20Box", &orca_gcode(&[("Generic PETG", grams)])).await;
            assert_eq!(status, StatusCode::CREATED, "{p}");
            uuid::Uuid::parse_str(p["id"].as_str().unwrap()).unwrap()
        }
    };
    let waiting = |id: uuid::Uuid| {
        let app = app.clone();
        async move {
            let (status, p) = call(&app, Method::GET, &format!("/prints/{id}"), None).await;
            status == StatusCode::OK && p["awaiting_print"] == true
        }
    };
    let tray = UsedTray {
        printer_slot: Some(0),
        estimated_grams: None,
        ..Default::default()
    };

    // Sliced again before it prints, it still counts once.
    let first = slice("30").await;
    let plate_1 = slice("40").await;
    assert!(
        !waiting(first).await,
        "slicing again kept the earlier slice"
    );

    // The X1C starts it; the next plate is sliced while it prints.
    mark_printing(&pool, owner, x1c, "Gift Box", None, true)
        .await
        .unwrap();
    let plate_2 = slice("80").await;
    assert!(waiting(plate_1).await, "the printing plate was replaced");
    assert!(waiting(plate_2).await);

    // Another printer's job of the same name doesn't take the X1C's plate.
    mark_printing(&pool, owner, p1s, "Gift Box", None, true)
        .await
        .unwrap();

    // The X1C's job ends and takes its own plate's grams.
    let print = create_needing_grams(
        &pool,
        owner,
        x1c,
        "job-1",
        "Gift Box",
        &[tray],
        true,
        (&[], 100),
        &|_| Default::default(),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(print.id, plate_1, "{print:?}");
    assert_eq!(print.slots[0].grams, Some(Decimal::from(40)));
    assert!(waiting(plate_2).await);

    // The P1S's job is cancelled, and it starts something else: the plate
    // it had is free again, and slicing it again replaces it.
    mark_printing(&pool, owner, p1s, "Something else", None, true)
        .await
        .unwrap();
    let plate_2_again = slice("81").await;
    assert!(!waiting(plate_2).await, "a cancelled job kept its slice");
    assert!(waiting(plate_2_again).await);
}

/// A printer that logs every print from its own file (Klipper) logs a
/// plate while the next one, sliced under the same name, waits: the file's
/// grams and time rule that slice out, so it isn't taken away with it.
#[tokio::test]
async fn a_print_from_its_file_leaves_another_plate_of_its_name() {
    use rollcall::{
        gcode::{SlicedPrint, SlotUsage},
        repo::prints::create_from_printer,
    };
    use rust_decimal::Decimal;
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    let owner = rollcall::repo::accounts::find_by_username(&pool, "tester")
        .await
        .unwrap()
        .unwrap()
        .id;
    let (_, printer) = call(&app, Method::POST, "/printers", Some(json!({"name": "U1"}))).await;
    let printer_id = uuid::Uuid::parse_str(printer["id"].as_str().unwrap()).unwrap();
    let waiting = |id: uuid::Uuid| {
        let app = app.clone();
        async move {
            let (status, p) = call(&app, Method::GET, &format!("/prints/{id}"), None).await;
            status == StatusCode::OK && p["awaiting_print"] == true
        }
    };
    let file = |grams: i64| SlicedPrint {
        slots: vec![SlotUsage {
            slot: 1,
            grams: Decimal::from(grams),
            profile: None,
            filament_type: None,
            color_hex: None,
        }],
        ..Default::default()
    };

    // The second plate is sliced (80 g) while the first (40 g) prints.
    let (_, p) = post_slice(&app, "Gift%20Box", &orca_gcode(&[("Generic PETG", "80")])).await;
    let plate_2 = uuid::Uuid::parse_str(p["id"].as_str().unwrap()).unwrap();

    // The first ends, logged from its own file.
    let (print, created) = create_from_printer(
        &pool,
        owner,
        printer_id,
        "job-1",
        "Gift Box",
        &file(40),
        &file(40),
        &Default::default(),
        true,
        &Default::default(),
    )
    .await
    .unwrap();
    assert!(created);
    assert_ne!(print.id, plate_2);
    assert!(waiting(plate_2).await, "the next plate's slice went");

    // The second plate's own print takes it away.
    create_from_printer(
        &pool,
        owner,
        printer_id,
        "job-2",
        "Gift Box",
        &file(80),
        &file(80),
        &Default::default(),
        true,
        &Default::default(),
    )
    .await
    .unwrap();
    assert!(!waiting(plate_2).await, "the printed plate's slice stayed");
}
