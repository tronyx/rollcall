//! Long lists in pages.

use super::*;

/// A GET that also gives the paging headers: the cursor for the next page
/// and how many rows match in all.
async fn page_of(app: &Router, uri: &str) -> (StatusCode, Value, Option<String>, Option<i64>) {
    let req = Request::builder()
        .method(Method::GET)
        .uri(uri)
        .body(Body::empty())
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let header = |name: &str| {
        resp.headers()
            .get(name)
            .and_then(|v| v.to_str().ok())
            .map(str::to_string)
    };
    let cursor = header("x-next-cursor");
    let total = header("x-total-count").and_then(|t| t.parse().ok());
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        cursor,
        total,
    )
}

/// Follows a list's cursors to its end, `limit` at a time; returns the
/// values of `field` in the order they came.
async fn all_pages(app: &Router, uri: &str, limit: usize, field: &str) -> Vec<String> {
    let sep = if uri.contains('?') { '&' } else { '?' };
    let mut out = Vec::new();
    let mut cursor: Option<String> = None;
    for _ in 0..1000 {
        let at = cursor
            .as_deref()
            .map_or(String::new(), |c| format!("&cursor={c}"));
        let (status, page, next, _) = page_of(app, &format!("{uri}{sep}limit={limit}{at}")).await;
        assert_eq!(status, StatusCode::OK, "{page}");
        let page = page.as_array().unwrap();
        assert!(page.len() <= limit, "a page holds at most its limit");
        out.extend(page.iter().map(|x| x[field].as_str().unwrap().to_string()));
        match next {
            Some(n) => cursor = Some(n),
            None => return out,
        }
    }
    panic!("the list never ended");
}

#[tokio::test]
async fn prints_come_in_pages_that_neither_skip_nor_repeat() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "alice").await;
    let (_, spool) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Red", "#ff0000", 1000.0)),
    )
    .await;
    let spool_id = spool["id"].as_str().unwrap().to_string();
    let log = async |name: String| {
        let (status, print) = call(
            &app,
            Method::POST,
            "/prints/by-hand",
            Some(json!({ "name": name, "filaments": [{ "spool_id": spool_id, "grams": 1 }] })),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{print}");
        print["id"].as_str().unwrap().to_string()
    };
    let mut first = Vec::new();
    for i in 0..7 {
        first.push(log(format!("Print {i}")).await);
    }
    // Several finished at the very same moment: the id puts them in order.
    pool.run(
        rollcall::db::q("UPDATE prints SET finished_at = $1, created_at = $1")
            .bind(rollcall::db::now() - chrono::Duration::hours(1)),
    )
    .await
    .unwrap();

    let (status, page, cursor, total) = page_of(&app, "/prints?limit=3").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(page.as_array().unwrap().len(), 3);
    assert_eq!(total, Some(7));
    let cursor = cursor.expect("more to come");
    let mut seen: Vec<String> = page
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["id"].as_str().unwrap().to_string())
        .collect();

    // Two more are logged while paging: they belong before the first page,
    // so the pages that follow neither show them nor lose their place.
    let mut later = Vec::new();
    for i in 0..2 {
        later.push(log(format!("Later {i}")).await);
    }
    let rest = {
        let mut out = Vec::new();
        let mut at = Some(cursor);
        while let Some(c) = at {
            let (status, page, next, total) =
                page_of(&app, &format!("/prints?limit=3&cursor={c}")).await;
            assert_eq!(status, StatusCode::OK, "{page}");
            assert_eq!(total, Some(9));
            out.extend(
                page.as_array()
                    .unwrap()
                    .iter()
                    .map(|p| p["id"].as_str().unwrap().to_string()),
            );
            at = next;
        }
        out
    };
    seen.extend(rest);
    let mut sorted = seen.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(sorted.len(), seen.len(), "no print twice");
    let mut expected = first.clone();
    expected.sort();
    assert_eq!(sorted, expected, "every print that was there, none skipped");

    // From the start again, all nine, newest first.
    let all = all_pages(&app, "/prints", 4, "id").await;
    assert_eq!(all.len(), 9);
    assert_eq!(all[..2], [later[1].clone(), later[0].clone()]);

    // Without `limit` the answer is as it always was: an array of up to 50.
    let (_, list) = call(&app, Method::GET, "/prints", None).await;
    assert_eq!(list.as_array().unwrap().len(), 9);
    // A limit past the maximum is the maximum, and a cursor from somewhere
    // else is refused.
    let (status, list, cursor, _) = page_of(&app, "/prints?limit=100000").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(list.as_array().unwrap().len(), 9);
    assert_eq!(cursor, None);
    let (status, body, ..) = page_of(&app, "/prints?cursor=not-a-cursor").await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");

    // Filters page too.
    let (_, page, cursor, total) = page_of(&app, "/prints?pending=true&limit=2").await;
    assert_eq!(page, json!([]));
    assert_eq!((cursor, total), (None, Some(0)));

    // Prints older than the 500 a page can hold are still reached.
    let owner: uuid::Uuid = pool
        .scalar(rollcall::db::q("SELECT owner_id FROM prints LIMIT 1"))
        .await
        .unwrap();
    for i in 0..520 {
        pool.run(
            rollcall::db::q(
                "INSERT INTO prints (id, name, fingerprint, owner_id, created_at, finished_at) \
                 VALUES ($1, $2, $3, $4, $5, $5)",
            )
            .bind(uuid::Uuid::now_v7())
            .bind(format!("Old {i}"))
            .bind(format!("old:{i}"))
            .bind(owner)
            .bind(rollcall::db::now() - chrono::Duration::days(30 + i)),
        )
        .await
        .unwrap();
    }
    let (_, page, cursor, total) = page_of(&app, "/prints?limit=100000").await;
    assert_eq!(page.as_array().unwrap().len(), 500);
    assert_eq!(total, Some(529));
    let (_, page, cursor, _) = page_of(
        &app,
        &format!("/prints?limit=500&cursor={}", cursor.unwrap()),
    )
    .await;
    assert_eq!(page.as_array().unwrap().len(), 29);
    assert_eq!(cursor, None);
    assert_eq!(page[28]["name"], "Old 519");

    // Reading one print, or one project's, between pages leaves the order
    // of the list as it was, on every connection of the pool.
    let order = all_pages(&app, "/prints", 200, "id").await;
    assert_eq!(order.len(), 529);
    let (_, project) = call(
        &app,
        Method::POST,
        "/projects",
        Some(json!({ "name": "Paged" })),
    )
    .await;
    for _ in 0..8 {
        let (status, _) = call(&app, Method::GET, &format!("/prints/{}", order[3]), None).await;
        assert_eq!(status, StatusCode::OK);
        let by_project = format!("/prints?project_id={}", project["id"].as_str().unwrap());
        assert_eq!(all_pages(&app, &by_project, 5, "id").await.len(), 0);
        assert_eq!(all_pages(&app, "/prints", 200, "id").await, order);
    }
}

#[tokio::test]
async fn prints_filter_by_printer_with_the_right_counts() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "alice").await;
    let (_, spool) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Red", "#ff0000", 1000.0)),
    )
    .await;
    let spool_id = spool["id"].as_str().unwrap().to_string();
    let printer = async |name: &str| {
        let (status, p) = call(
            &app,
            Method::POST,
            "/printers",
            Some(json!({ "name": name })),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{p}");
        p["id"].as_str().unwrap().to_string()
    };
    let x1c = printer("X1C").await;
    let a1 = printer("A1").await;
    let (_, project) = call(
        &app,
        Method::POST,
        "/projects",
        Some(json!({ "name": "Rings" })),
    )
    .await;
    let project = project["id"].as_str().unwrap().to_string();
    // Two on the X1C (one in the project), one on the A1, two on none.
    let log = async |name: &str, on: Option<&str>| {
        let (status, print) = call(
            &app,
            Method::POST,
            "/prints/by-hand",
            Some(json!({ "name": name, "filaments": [{ "spool_id": spool_id, "grams": 1 }] })),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{print}");
        let id = print["id"].as_str().unwrap().to_string();
        if let Some(on) = on {
            pool.run(
                rollcall::db::q("UPDATE prints SET printer_id = $1 WHERE id = $2")
                    .bind(uuid::Uuid::parse_str(on).unwrap())
                    .bind(uuid::Uuid::parse_str(&id).unwrap()),
            )
            .await
            .unwrap();
        }
        id
    };
    let ring = log("Ring", Some(&x1c)).await;
    log("Hook", Some(&x1c)).await;
    log("Clip", Some(&a1)).await;
    log("Spacer", None).await;
    log("Shim", None).await;
    let (status, _) = call(
        &app,
        Method::PUT,
        &format!("/prints/{ring}"),
        Some(json!({ "project_id": project, "outcome": "success" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let names = async |query: &str| {
        let (status, page, _, total) = page_of(&app, &format!("/prints?{query}")).await;
        assert_eq!(status, StatusCode::OK, "{page}");
        let mut names: Vec<String> = page
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p["name"].as_str().unwrap().to_string())
            .collect();
        names.sort();
        assert_eq!(
            total,
            Some(names.len() as i64),
            "the count matches the filter"
        );
        names
    };
    assert_eq!(names(&format!("printer_id={x1c}")).await, ["Hook", "Ring"]);
    assert_eq!(
        names(&format!("printer_id={x1c},{a1}")).await,
        ["Clip", "Hook", "Ring"]
    );
    assert_eq!(names("no_printer=true").await, ["Shim", "Spacer"]);
    assert_eq!(
        names(&format!("printer_id={a1}&no_printer=true")).await,
        ["Clip", "Shim", "Spacer"]
    );
    assert_eq!(
        names("printer_id=").await.len(),
        5,
        "an empty list is every printer"
    );
    // With the other filters: the project, and the prints needing a spool.
    assert_eq!(
        names(&format!("printer_id={x1c}&project_id={project}")).await,
        ["Ring"]
    );
    assert_eq!(
        names(&format!("printer_id={a1}&project_id={project}")).await,
        Vec::<String>::new()
    );
    assert_eq!(
        names(&format!("printer_id={x1c}&pending=true")).await,
        Vec::<String>::new()
    );
    // A page at a time, the filter holds on every page.
    let paged = all_pages(
        &app,
        &format!("/prints?printer_id={x1c}&no_printer=true"),
        1,
        "name",
    )
    .await;
    assert_eq!(paged.len(), 4);
    assert!(!paged.contains(&"Clip".to_string()));
    // Another user's printer, or one that isn't, finds none of yours.
    let (bob, _) = as_user(&pool, "bob").await;
    let (_, theirs, _, total) = page_of(&bob, &format!("/prints?printer_id={x1c}")).await;
    assert_eq!((theirs.as_array().unwrap().len(), total), (0, Some(0)));
    let (status, ..) = page_of(&app, "/prints?printer_id=not-an-id").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn spools_come_in_pages_with_every_filter_in_the_database() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "alice").await;
    // A garage with a shelf in it, and a box on the shelf.
    let place = async |name: &str, parent: Option<&str>| {
        let (status, l) = call(
            &app,
            Method::POST,
            "/locations",
            Some(json!({ "name": name, "kind": "shelf", "parent_id": parent })),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{l}");
        l["id"].as_str().unwrap().to_string()
    };
    let garage = place("Garage", None).await;
    let shelf = place("Rack", Some(&garage)).await;
    let bin = place("Bin", Some(&shelf)).await;
    let office = place("Office", None).await;

    let colors = [
        ("Red", "#dc2626", 900.0, Some(&bin)),
        ("Orange", "#f97316", 800.0, Some(&shelf)),
        ("Green", "#16a34a", 700.0, Some(&garage)),
        ("Blue", "#2563eb", 600.0, Some(&office)),
        ("Purple", "#9333ea", 500.0, None),
        ("Grey", "#808080", 400.0, None),
        ("Crimson", "#b91c1c", 300.0, None),
    ];
    let mut ids = Vec::new();
    for (name, hex, left, location) in colors {
        let mut body = new_spool(name, hex, left);
        body["location_id"] = json!(location);
        let (status, s) = call(&app, Method::POST, "/spools", Some(body)).await;
        assert_eq!(status, StatusCode::CREATED, "{s}");
        ids.push(s["id"].as_str().unwrap().to_string());
    }

    // Without `limit`: the whole array, as before, and the count with it.
    let (status, all, cursor, total) = page_of(&app, "/spools").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(all.as_array().unwrap().len(), 7);
    assert_eq!((cursor, total), (None, Some(7)));
    let whole: Vec<String> = all
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["id"].as_str().unwrap().to_string())
        .collect();

    // In pages: the same spools in the same order, each once.
    assert_eq!(all_pages(&app, "/spools", 3, "id").await, whole);
    assert_eq!(all_pages(&app, "/spools", 1, "id").await, whole);

    // One is added while paging; the pages after carry on from the spool
    // the last one ended on.
    let (_, first, cursor, total) = page_of(&app, "/spools?limit=3").await;
    assert_eq!(total, Some(7));
    let (_, added) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Aqua", "#06b6d4", 950.0)),
    )
    .await;
    let mut seen: Vec<String> = first
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["id"].as_str().unwrap().to_string())
        .collect();
    let mut at = cursor;
    while let Some(c) = at {
        let (status, page, next, _) = page_of(&app, &format!("/spools?limit=3&cursor={c}")).await;
        assert_eq!(status, StatusCode::OK, "{page}");
        seen.extend(
            page.as_array()
                .unwrap()
                .iter()
                .map(|s| s["id"].as_str().unwrap().to_string()),
        );
        at = next;
    }
    let mut unique = seen.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(unique.len(), seen.len(), "no spool twice");
    for id in &whole {
        assert!(seen.contains(id), "none of the first seven skipped");
    }
    call(
        &app,
        Method::DELETE,
        &format!("/spools/{}", added["id"].as_str().unwrap()),
        None,
    )
    .await;
    // The spool a cursor ended on is deleted: the next page carries on with
    // the spool that followed it, skipping none.
    let before = all_pages(&app, "/spools?sort=remaining", 7, "id").await;
    let (_, first, cursor, _) = page_of(&app, "/spools?limit=3&sort=remaining").await;
    let last = first[2]["id"].as_str().unwrap().to_string();
    assert_eq!(last, before[2]);
    call(&app, Method::DELETE, &format!("/spools/{last}"), None).await;
    let (status, next, ..) = page_of(
        &app,
        &format!("/spools?limit=3&sort=remaining&cursor={}", cursor.unwrap()),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let next: Vec<&str> = next
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["id"].as_str().unwrap())
        .collect();
    assert_eq!(next, [&before[3], &before[4], &before[5]]);
    let names = async |uri: &str| all_pages(&app, uri, 2, "color_name").await;

    // Sorted by the server, so pages are right: least left first, most
    // recently changed first, and around the color wheel with greys last.
    assert_eq!(
        names("/spools?sort=remaining").await,
        ["Crimson", "Grey", "Blue", "Green", "Orange", "Red"]
    );
    call(
        &app,
        Method::POST,
        &format!("/spools/{}/weight", ids[3]),
        Some(json!({ "kind": "quick_adjust", "delta_g": -1 })),
    )
    .await;
    assert_eq!(names("/spools?sort=recent").await[0], "Blue");
    assert_eq!(
        names("/spools?sort=color").await,
        ["Red", "Crimson", "Orange", "Green", "Blue", "Grey"]
    );

    // Starred only, a location with the locations inside it, a color
    // family, and a filament: each narrows in the database, and pages.
    call(
        &app,
        Method::PUT,
        &format!("/spools/{}/favorite", ids[3]),
        Some(json!({ "favorite": true })),
    )
    .await;
    assert_eq!(names("/spools?favorite=true").await, ["Blue"]);
    let mut inside = names(&format!("/spools?location_id={garage}")).await;
    inside.sort();
    assert_eq!(inside, ["Green", "Orange", "Red"]);
    assert_eq!(names(&format!("/spools?location_id={bin}")).await, ["Red"]);
    let mut reds = names("/spools?hue=red").await;
    reds.sort();
    assert_eq!(reds, ["Crimson", "Red"]);
    let (_, one) = call(&app, Method::GET, &format!("/spools/{}", ids[1]), None).await;
    assert_eq!(
        names(&format!(
            "/spools?filament_id={}",
            one["filament_id"].as_str().unwrap()
        ))
        .await,
        ["Orange"]
    );
    let (status, body, ..) = page_of(&app, "/spools?hue=teal").await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    let (status, body, ..) = page_of(&app, "/spools?limit=2&cursor=zz").await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    // The total is of everything that matches, not of the page.
    let (_, page, _, total) = page_of(&app, "/spools?hue=red&limit=1").await;
    assert_eq!(page.as_array().unwrap().len(), 1);
    assert_eq!(total, Some(2));

    // The counts the dashboard shows beside a partly loaded list.
    let (status, summary) = call(&app, Method::GET, "/spools/summary?hue=red", None).await;
    assert_eq!(status, StatusCode::OK, "{summary}");
    assert_eq!(summary["total"], 2);
    assert_eq!(summary["mine"], 6);
    assert_eq!(summary["shared"], 0);
    assert_eq!(summary["needs_drying"], 0);
    assert_eq!(
        summary["hues"],
        json!(["red", "orange", "green", "blue", "grey"])
    );

    // Bob shares a location with Alice: his spools come after hers, and
    // can be asked for alone.
    let (bob, _) = as_user(&pool, "bob").await;
    let (_, shed) = call(
        &bob,
        Method::POST,
        "/locations",
        Some(json!({ "name": "Shed", "kind": "shelf" })),
    )
    .await;
    let mut body = new_spool("Amber", "#f59e0b", 50.0);
    body["location_id"] = shed["id"].clone();
    call(&bob, Method::POST, "/spools", Some(body)).await;
    let (status, shared) = call(
        &bob,
        Method::PUT,
        &format!("/locations/{}/shares", shed["id"].as_str().unwrap()),
        Some(json!({ "username": "alice", "access": "view" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{shared}");
    let order = names("/spools?sort=remaining").await;
    assert_eq!(
        order.last().unwrap(),
        "Amber",
        "the least left, and still last"
    );
    assert_eq!(names("/spools?owner=shared").await, ["Amber"]);
    assert_eq!(names("/spools?owner=mine").await.len(), 6);
    // Asking for one filament's spools leaves the order of the next list
    // as it was (MariaDB 10.11 dropped the brand and color from its
    // `ORDER BY` after that; the order no longer leans on it).
    let usual = ["Blue", "Crimson", "Green", "Grey", "Orange", "Red", "Amber"];
    for _ in 0..12 {
        let uri = format!(
            "/spools?filament_id={}",
            one["filament_id"].as_str().unwrap()
        );
        assert_eq!(names(&uri).await, ["Orange"]);
        assert_eq!(names("/spools").await, usual);
    }
    let (_, summary) = call(&app, Method::GET, "/spools/summary", None).await;
    assert_eq!(
        (summary["mine"].as_i64(), summary["shared"].as_i64()),
        (Some(6), Some(1))
    );
}

#[tokio::test]
async fn humidity_readings_and_models_come_in_pages() {
    let pool = test_db().await;
    let mut st = state(pool.clone());
    let uploads = test_upload_dir();
    st.uploads = Arc::new(uploads.clone());
    let app = signed_in(st).await;
    let (_, spool) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Red", "#FF0000", 1000.0)),
    )
    .await;
    let uri = format!("/spools/{}/humidity", spool["id"].as_str().unwrap());
    for day in 1..=5 {
        let (status, r) = call(
            &app,
            Method::POST,
            &uri,
            Some(json!({ "measured_at": format!("2026-11-0{day}T12:00:00Z"),
                         "humidity_pct": 40 + day })),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{r}");
    }
    // Two at the same moment: told apart by their ids.
    for _ in 0..2 {
        call(
            &app,
            Method::POST,
            &uri,
            Some(json!({ "measured_at": "2026-11-03T12:00:00Z", "humidity_pct": 50 })),
        )
        .await;
    }
    let (status, all, cursor, total) = page_of(&app, &uri).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(all.as_array().unwrap().len(), 7);
    assert_eq!((cursor, total), (None, Some(7)));
    let whole: Vec<String> = all
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["id"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(all[0]["humidity_pct"], 45.0, "newest first");
    assert_eq!(all_pages(&app, &uri, 2, "id").await, whole);
    assert_eq!(all_pages(&app, &uri, 3, "id").await, whole);
    let (status, body, ..) = page_of(&app, &format!("{uri}?cursor=00")).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");

    // Models: five, each with a file; one has two files and a tag.
    let mut models = Vec::new();
    for name in ["Echo", "alpha", "Delta", "bravo", "Charlie"] {
        let file = format!("{name}.stl");
        let body = format!("solid {name}\nendsolid {name}\n");
        let (status, m) = post_files(&app, "/models", &[], &[(&file, body.as_bytes())]).await;
        assert_eq!(status, StatusCode::CREATED, "{m}");
        models.push(m["id"].as_str().unwrap().to_string());
    }
    let (status, more) = post_files(
        &app,
        &format!("/models/{}/files", models[1]),
        &[],
        &[("alpha-lid.stl", b"solid lid of alpha\nendsolid lid\n")],
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{more}");
    let (status, _) = call(
        &app,
        Method::PUT,
        &format!("/models/{}", models[1]),
        Some(json!({ "name": "alpha", "tags": ["clip"] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, list, cursor, total) = page_of(&app, "/models").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!((cursor, total), (None, Some(5)));
    let by_name: Vec<&str> = list
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["name"].as_str().unwrap())
        .collect();
    assert_eq!(by_name, ["alpha", "bravo", "Charlie", "Delta", "Echo"]);
    // Each model's own files and tags, counted for it alone.
    assert_eq!(list[0]["file_count"], 2);
    assert_eq!(list[0]["tags"], json!(["clip"]));
    assert_eq!(list[0]["formats"], json!(["stl"]));
    assert_eq!(list[1]["file_count"], 1);
    assert_eq!(list[1]["tags"], json!([]));
    assert_eq!(
        all_pages(&app, "/models", 2, "name").await,
        ["alpha", "bravo", "Charlie", "Delta", "Echo"]
    );
    assert_eq!(
        all_pages(&app, "/models?sort=newest", 2, "name").await,
        ["Charlie", "bravo", "Delta", "alpha", "Echo"]
    );
    assert_eq!(
        all_pages(&app, "/models?sort=size", 4, "name").await[0],
        "alpha"
    );
    let (_, page, cursor, total) = page_of(&app, "/models?limit=2&tag=clip").await;
    assert_eq!(page.as_array().unwrap().len(), 1);
    assert_eq!((cursor, total), (None, Some(1)));
    // One model alone says the same as the list does.
    let (_, one) = call(&app, Method::GET, &format!("/models/{}", models[1]), None).await;
    assert_eq!(one["file_count"], 2);
    assert_eq!(one["size_bytes"], list[0]["size_bytes"]);
    assert_eq!(one["files"].as_array().unwrap().len(), 2);

    std::fs::remove_dir_all(uploads).ok();
}
