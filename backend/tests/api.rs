//! End-to-end API tests. Each test gets a fresh database with the migrations
//! applied, on the server `TEST_DATABASE_URL` (or `DATABASE_URL`) names:
//!
//! - `postgres://user:pass@host/` or `mysql://user:pass@host/`: a new database
//!   `rc_test_<random>` on that server, so the user needs CREATE DATABASE.
//! - `sqlite:` (anything after the colon is ignored): a new file in the temp folder.
//!
//! CI runs them once for each backend.

use axum::{
    Router,
    body::Body,
    http::{HeaderMap, HeaderValue, Method, Request, StatusCode, header},
};
use http_body_util::BodyExt;
use rollcall::db::Db;
use rollcall::{AppState, config::ScraperConfig, routes, scraper::ScraperService};
use serde_json::{Value, json};
use std::sync::Arc;
use tower::ServiceExt;

/// A new, migrated database for one test.
async fn test_db() -> Db {
    let base = std::env::var("TEST_DATABASE_URL")
        .or_else(|_| std::env::var("DATABASE_URL"))
        .expect("set TEST_DATABASE_URL (or DATABASE_URL) to run the API tests");
    let name = format!("rc_test_{}", uuid::Uuid::new_v4().simple());
    let url = match rollcall::db::Backend::from_url(&base).unwrap() {
        rollcall::db::Backend::Sqlite => {
            let path = std::env::temp_dir().join(format!("{name}.db"));
            format!("sqlite://{}", path.display())
        }
        backend => {
            let admin = rollcall::db::connect(&base).await.unwrap();
            let create = match backend {
                rollcall::db::Backend::MySql => {
                    format!("CREATE DATABASE {name} CHARACTER SET utf8mb4")
                }
                _ => format!("CREATE DATABASE {name}"),
            };
            admin.run(rollcall::db::q(create)).await.unwrap();
            admin.close().await;
            let mut url = url::Url::parse(&base).unwrap();
            url.set_path(&name);
            url.to_string()
        }
    };
    let db = rollcall::db::connect(&url).await.unwrap();
    rollcall::db::migrate(&db).await.unwrap();
    db
}

/// A fresh, empty folder for one test's uploads.
fn test_upload_dir() -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("rollcall-test-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// The catalog, read from the fixture rather than the network.
fn test_catalog() -> Arc<rollcall::catalog::Catalog> {
    Arc::new(
        rollcall::catalog::Catalog::new(rollcall::config::CatalogConfig {
            urls: vec![concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/ofd-all.json").into()],
            cache: test_upload_dir().join("catalog.json.gz"),
            spoolmandb_urls: vec![
                concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/tests/fixtures/spoolmandb-filaments.json"
                )
                .into(),
            ],
            spoolmandb_cache: test_upload_dir().join("spoolmandb.json"),
        })
        .unwrap(),
    )
}

fn state(pool: Db) -> AppState {
    AppState {
        pool: pool.clone(),
        scraper: Arc::new(ScraperService::new(&ScraperConfig::default(), None).unwrap()),
        uploads: Arc::new(test_upload_dir()),
        backups: Arc::new(test_upload_dir()),
        library: Arc::new(test_upload_dir().join("library")),
        catalog: test_catalog(),
        events: Default::default(),
        printers: rollcall::connect::Connections::new(pool.clone(), Default::default()),
        notify: rollcall::notify::Notifier::new(pool.clone(), Some("http://rollcall.test".into())),
    }
}

async fn app(pool: Db) -> Router {
    signed_in(state(pool)).await
}

/// The API, signed in as a new admin through an API token on every request.
async fn signed_in(state: AppState) -> Router {
    let pool = state.pool.clone();
    let hash = rollcall::auth::hash_password("test password")
        .await
        .unwrap();
    let user = rollcall::repo::accounts::create_user(&pool, "tester", &hash, false)
        .await
        .unwrap();
    let secret = rollcall::auth::new_secret();
    rollcall::repo::accounts::create_token(
        &pool,
        user.id,
        "tests",
        &rollcall::auth::hash_secret(&secret),
    )
    .await
    .unwrap();
    with_token(state, &secret)
}

/// The API, sending this API token on every request.
fn with_token(state: AppState, secret: &str) -> Router {
    let bearer = HeaderValue::from_str(&format!("Bearer {secret}")).unwrap();
    routes::api(state).layer(axum::middleware::map_request(
        move |mut req: Request<Body>| {
            let bearer = bearer.clone();
            async move {
                req.headers_mut()
                    .entry(header::AUTHORIZATION)
                    .or_insert(bearer);
                req
            }
        },
    ))
}

async fn call(app: &Router, method: Method, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
    let req = Request::builder()
        .method(method)
        .uri(uri)
        .header("content-type", "application/json")
        .body(body.map_or_else(Body::empty, |b| Body::from(b.to_string())))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let json = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap()
    };
    (status, json)
}

fn new_spool(color: &str, hex: &str, weight: f64) -> Value {
    json!({
        "filament": {
            "brand_name": "bambu lab",
            "material_code": "petg",
            "product_name": "PETG HF",
            "color_name": color,
            "color_hex": hex,
            "nozzle_temp_min_c": 230,
            "nozzle_temp_max_c": 260
        },
        "initial_weight_g": 1000,
        "remaining_weight_g": weight,
        "tare_weight_g": 250,
        "purchase_price": 19.99
    })
}

#[tokio::test]
async fn filament_know_how() {
    let pool = test_db().await;
    let app = app(pool).await;

    // Materials come with defaults; an admin can change them.
    let (_, materials) = call(&app, Method::GET, "/materials", None).await;
    let pla = materials
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["code"] == "PLA")
        .unwrap()
        .clone();
    assert_eq!(pla["dry_after_days"], 60);
    assert_eq!(pla["default_nozzle_temp_min_c"], 190);
    let cf = materials
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["code"] == "PLA-CF")
        .unwrap()
        .clone();
    assert_eq!(cf["is_abrasive"], true);
    let mut changed = pla.clone();
    changed["default_bed_temp_min_c"] = json!(55);
    changed["default_bed_temp_max_c"] = json!(60);
    changed["dry_after_days"] = json!(45);
    let (status, saved) = call(
        &app,
        Method::PUT,
        &format!("/materials/{}", pla["id"].as_str().unwrap()),
        Some(changed),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["dry_after_days"], 45);
    let mut bad = pla.clone();
    bad["default_nozzle_temp_min_c"] = json!(260);
    bad["default_nozzle_temp_max_c"] = json!(200);
    let (status, _) = call(
        &app,
        Method::PUT,
        &format!("/materials/{}", pla["id"].as_str().unwrap()),
        Some(bad),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // A new filament starts from its material's defaults where it says nothing.
    let mut body = new_spool("White", "#ffffff", 1000.0);
    body["filament"]["material_code"] = json!("pla");
    body["status"] = json!("active");
    let (status, spool) = call(&app, Method::POST, "/spools", Some(body)).await;
    assert_eq!(status, StatusCode::CREATED, "{spool}");
    let (_, filament) = call(
        &app,
        Method::GET,
        &format!("/filaments/{}", spool["filament_id"].as_str().unwrap()),
        None,
    )
    .await;
    // The page's nozzle range stays; the bed range and drying come from PLA.
    assert_eq!(filament["nozzle_temp_min_c"], 230);
    assert_eq!(filament["bed_temp_min_c"], 55);
    assert_eq!(filament["drying_temp_c"], 50);
    assert_eq!(filament["density_g_cm3"], 1.24);
    assert_eq!(spool["remaining_length_m"], 335.3);
    assert_eq!(spool["is_abrasive"], false);
    assert_eq!(spool["needs_drying"], false);
    assert!(spool["dry_by"].is_string(), "{spool}");

    // A sealed spool has no drying date; an abrasive filament says so.
    let mut body = new_spool("Black", "#000000", 1000.0);
    body["filament"]["material_code"] = json!("pla-cf");
    let (_, sealed) = call(&app, Method::POST, "/spools", Some(body)).await;
    assert!(sealed["dry_by"].is_null(), "{sealed}");
    assert_eq!(sealed["is_abrasive"], true);

    // Printers can say they have a hardened nozzle.
    let (status, printer) = call(
        &app,
        Method::POST,
        "/printers",
        Some(json!({ "name": "X1C", "hardened_nozzle": true })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{printer}");
    assert_eq!(printer["hardened_nozzle"], true);
}

/// Materials: more of them from the start, added by being used, and an
/// admin adds, renames and removes them.
#[tokio::test]
async fn materials_are_added_renamed_and_removed() {
    let pool = test_db().await;
    let (admin, _) = as_user(&pool, "alice").await;
    let (bob, _) = as_user(&pool, "bob").await;
    let materials = |app: Router| async move {
        let (status, list) = call(&app, Method::GET, "/materials", None).await;
        assert_eq!(status, StatusCode::OK, "{list}");
        list.as_array().unwrap().clone()
    };
    let named = |list: &[Value], code: &str| list.iter().find(|m| m["code"] == code).cloned();

    // The list starts with the common ones, each once.
    let list = materials(admin.clone()).await;
    let mut codes: Vec<&str> = list.iter().map(|m| m["code"].as_str().unwrap()).collect();
    for code in [
        "PLA", "PETG", "PCTG", "PET", "PET-CF", "PP", "PPS", "PPS-CF", "PA6-CF", "PAHT-CF", "PVB",
        "BVOH", "HIPS", "PVA", "TPE", "PC-ABS",
    ] {
        assert!(codes.contains(&code), "{code} in {codes:?}");
    }
    let count = codes.len();
    codes.sort();
    codes.dedup();
    assert_eq!(codes.len(), count, "no code twice");
    let pctg = named(&list, "PCTG").unwrap();
    assert_eq!(pctg["family"], "PETG");
    assert_eq!(pctg["density_g_cm3"], 1.23);
    assert_eq!(pctg["filament_count"], 0);
    assert_eq!(named(&list, "PPS-CF").unwrap()["is_abrasive"], true);

    // Anyone adds a material by using it. It starts from what its code
    // says: PLA's family and defaults for a kind of PLA.
    let mut wood = new_spool("Walnut", "#5c4033", 1000.0);
    wood["filament"]["material_code"] = json!("pla wood");
    wood["filament"]["nozzle_temp_min_c"] = Value::Null;
    wood["filament"]["nozzle_temp_max_c"] = Value::Null;
    let (status, spool) = call(&bob, Method::POST, "/spools", Some(wood.clone())).await;
    assert_eq!(status, StatusCode::CREATED, "{spool}");
    assert_eq!(spool["material_code"], "PLA-WOOD");
    assert_eq!(spool["finish"], "wood", "the code says so");
    let list = materials(bob.clone()).await;
    let new = named(&list, "PLA-WOOD").expect("added with the spool");
    assert_eq!(new["display_name"], "PLA-WOOD");
    assert_eq!(new["family"], "PLA");
    assert_eq!(new["density_g_cm3"], 1.24);
    assert_eq!(new["default_nozzle_temp_min_c"], 190);
    assert_eq!(new["dry_after_days"], 60);
    assert_eq!(new["is_abrasive"], false);
    assert_eq!(new["filament_count"], 1);
    // Its filament got those defaults, and the family filter finds it.
    let filament = format!("/filaments/{}", spool["filament_id"].as_str().unwrap());
    let (_, f) = call(&bob, Method::GET, &filament, None).await;
    assert_eq!(f["nozzle_temp_min_c"], 190);
    assert_eq!(f["density_g_cm3"], 1.24);
    let (_, found) = call(&bob, Method::GET, "/spools?material_family=pla", None).await;
    assert_eq!(found.as_array().unwrap().len(), 1);
    // Used again, in any spelling, it is the same material.
    wood["filament"]["color_name"] = json!("Oak");
    wood["filament"]["material_code"] = json!("PLA_Wood");
    let (status, again) = call(&admin, Method::POST, "/spools", Some(wood)).await;
    assert_eq!(status, StatusCode::CREATED, "{again}");
    assert_eq!(again["material_id"], spool["material_id"]);
    assert_eq!(materials(bob.clone()).await.len(), list.len());

    // One Rollcall can't place is its own family; fibre makes it abrasive.
    let mut peek = new_spool("Natural", "#c8b89a", 500.0);
    peek["filament"]["material_code"] = json!("peek-cf");
    let (status, spool) = call(&bob, Method::POST, "/spools", Some(peek)).await;
    assert_eq!(status, StatusCode::CREATED, "{spool}");
    assert_eq!(spool["is_abrasive"], true);
    let peek = named(&materials(bob.clone()).await, "PEEK-CF").unwrap();
    assert_eq!(peek["family"], "PEEK");
    assert_eq!(peek["density_g_cm3"], Value::Null);
    assert_eq!(peek["default_nozzle_temp_min_c"], Value::Null);
    // Changing a filament to a new material adds it too.
    let (_, f) = call(&bob, Method::GET, &filament, None).await;
    let mut edit = f.clone();
    edit["material_code"] = json!("pla-hemp");
    let (status, f) = call(&bob, Method::PUT, &filament, Some(edit)).await;
    assert_eq!(status, StatusCode::OK, "{f}");
    assert_eq!(f["material_code"], "PLA-HEMP");
    assert!(named(&materials(bob.clone()).await, "PLA-HEMP").is_some());

    // Adding one outright, renaming and removing are the admin's.
    let pekk = json!({ "code": "pekk", "display_name": "PEKK", "family": "paek", "density_g_cm3": 1.3, "default_nozzle_temp_min_c": 340, "default_nozzle_temp_max_c": 380 });
    let wood_uri = format!("/materials/{}", new["id"].as_str().unwrap());
    let (status, _) = call(&bob, Method::POST, "/materials", Some(pekk.clone())).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = call(&bob, Method::PUT, &wood_uri, Some(new.clone())).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = call(&bob, Method::DELETE, &wood_uri, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, made) = call(&admin, Method::POST, "/materials", Some(pekk.clone())).await;
    assert_eq!(status, StatusCode::CREATED, "{made}");
    assert_eq!(made["code"], "PEKK");
    assert_eq!(made["display_name"], "PEKK");
    assert_eq!(made["family"], "PAEK");
    assert_eq!(made["density_g_cm3"], 1.3);
    assert_eq!(made["default_nozzle_temp_max_c"], 380);
    assert_eq!(made["filament_count"], 0);
    let (status, body) = call(&admin, Method::POST, "/materials", Some(pekk)).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    // With only a code, the rest comes from the code.
    let (status, asa) = call(
        &admin,
        Method::POST,
        "/materials",
        Some(json!({ "code": "ASA-GF" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{asa}");
    assert_eq!(asa["family"], "ASA");
    assert_eq!(asa["is_abrasive"], true);
    assert_eq!(asa["density_g_cm3"], 1.07);
    assert_eq!(asa["default_bed_temp_min_c"], 90);
    for bad in [
        json!({ "code": "" }),
        json!({ "code": "P.E.T" }),
        json!({ "code": "ABC", "family": "no good!" }),
        json!({ "code": "ABC", "default_nozzle_temp_min_c": 300, "default_nozzle_temp_max_c": 200 }),
    ] {
        let (status, body) = call(&admin, Method::POST, "/materials", Some(bad.clone())).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}: {body}");
    }
    let (status, body) = call(
        &admin,
        Method::POST,
        "/materials",
        Some(json!({ "code": "ABC", "default_nozzle_temp_min_c": 20 })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");

    // A rename changes the name, and the code or family when they're sent.
    // Spools show the new code.
    let (_, list) = call(&admin, Method::GET, "/materials", None).await;
    let mut rename = named(list.as_array().unwrap(), "PLA-WOOD").unwrap();
    rename["display_name"] = json!("Wood PLA");
    let (status, saved) = call(&admin, Method::PUT, &wood_uri, Some(rename.clone())).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["display_name"], "Wood PLA");
    assert_eq!(saved["code"], "PLA-WOOD");
    rename["code"] = json!("pla-w");
    rename["family"] = json!("wood");
    let (status, saved) = call(&admin, Method::PUT, &wood_uri, Some(rename.clone())).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["code"], "PLA-W");
    assert_eq!(saved["family"], "WOOD");
    let (_, s) = call(
        &admin,
        Method::GET,
        &format!("/spools/{}", again["id"].as_str().unwrap()),
        None,
    )
    .await;
    assert_eq!(s["material_code"], "PLA-W");
    // A body from before codes could change leaves the code alone.
    let mut old = rename.clone();
    old.as_object_mut().unwrap().remove("code");
    old.as_object_mut().unwrap().remove("family");
    let (status, saved) = call(&admin, Method::PUT, &wood_uri, Some(old)).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["code"], "PLA-W");
    assert_eq!(saved["family"], "WOOD");
    rename["code"] = json!("PLA");
    let (status, body) = call(&admin, Method::PUT, &wood_uri, Some(rename.clone())).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    rename["code"] = json!("not a code!");
    let (status, _) = call(&admin, Method::PUT, &wood_uri, Some(rename)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // One in use stays, whoever's filament it is; an unused one goes.
    let (status, body) = call(&admin, Method::DELETE, &wood_uri, None).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    let message = body["error"]["message"].as_str().unwrap();
    assert!(message.contains("1 filament is of it"), "{message}");
    assert!(named(&materials(admin.clone()).await, "PLA-W").is_some());
    let pekk_uri = format!("/materials/{}", made["id"].as_str().unwrap());
    let (status, _) = call(&admin, Method::DELETE, &pekk_uri, None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = call(&admin, Method::DELETE, &pekk_uri, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(named(&materials(admin.clone()).await, "PEKK").is_none());
    // Even one Rollcall came with, which using it again brings back.
    let hips = named(&materials(admin.clone()).await, "HIPS").unwrap();
    let hips_uri = format!("/materials/{}", hips["id"].as_str().unwrap());
    let (status, _) = call(&admin, Method::DELETE, &hips_uri, None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let mut body = new_spool("White", "#ffffff", 1000.0);
    body["filament"]["material_code"] = json!("hips");
    let (status, spool) = call(&admin, Method::POST, "/spools", Some(body)).await;
    assert_eq!(status, StatusCode::CREATED, "{spool}");
    assert_eq!(spool["material_code"], "HIPS");
}

#[tokio::test]
async fn spool_lifecycle() {
    let pool = test_db().await;
    let app = app(pool).await;

    let (status, spool) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Black", "000", 1000.0)),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{spool}");
    let id = spool["id"].as_str().unwrap().to_string();
    assert_eq!(
        spool["brand_name"], "Bambu Lab",
        "known brands are canonicalized"
    );
    assert_eq!(spool["material_code"], "PETG");
    assert_eq!(spool["color_hex"], "#000000");
    assert_eq!(spool["status"], "sealed");
    assert_eq!(spool["currency"], "USD");

    // Same product again reuses the filament row.
    let (_, second) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("black", "#000000", 400.0)),
    )
    .await;
    assert_eq!(second["filament_id"], spool["filament_id"]);

    // Quick adjust opens the spool.
    let (status, change) = call(
        &app,
        Method::POST,
        &format!("/spools/{id}/weight"),
        Some(json!({ "kind": "quick_adjust", "delta_g": -50 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{change}");
    assert_eq!(change["spool"]["remaining_weight_g"], 950.0);
    assert_eq!(change["spool"]["status"], "active");
    assert_eq!(change["event"]["delta_g"], -50.0);

    // Weigh-in subtracts tare: 400 g gross - 250 g tare = 150 g → low stock.
    let (_, change) = call(
        &app,
        Method::POST,
        &format!("/spools/{id}/weight"),
        Some(json!({ "kind": "weigh_in", "gross_reading_g": 400 })),
    )
    .await;
    assert_eq!(change["spool"]["remaining_weight_g"], 150.0);
    assert_eq!(change["spool"]["is_low_stock"], true);

    let (_, stats) = call(&app, Method::GET, "/stats", None).await;
    assert_eq!(stats["spools_in_stock"], 2);
    assert_eq!(stats["low_stock_count"], 1);
    assert_eq!(stats["remaining_kg"], 0.55);

    // Logging a print larger than what's left empties the spool.
    let (_, change) = call(
        &app,
        Method::POST,
        &format!("/spools/{id}/weight"),
        Some(json!({ "kind": "print", "delta_g": -500, "print_name": "Benchy" })),
    )
    .await;
    assert_eq!(change["spool"]["status"], "empty");
    assert_eq!(change["spool"]["remaining_weight_g"], 0.0);
    assert!(change["spool"]["emptied_at"].is_string());

    // Empty spools are hidden by default.
    let (_, list) = call(&app, Method::GET, "/spools", None).await;
    assert_eq!(list.as_array().unwrap().len(), 1);
    let (_, list) = call(&app, Method::GET, "/spools?include_empty=true", None).await;
    assert_eq!(list.as_array().unwrap().len(), 2);

    let (_, history) = call(
        &app,
        Method::GET,
        &format!("/spools/{id}/weight-events"),
        None,
    )
    .await;
    let kinds: Vec<&str> = history
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["kind"].as_str().unwrap())
        .collect();
    assert_eq!(kinds, ["print", "weigh_in", "quick_adjust", "initial"]);

    // Coming out of the dryer sets when it was last dried.
    let other = second["id"].as_str().unwrap().to_string();
    let put = |status: &'static str, dried: Value| {
        let (app, uri) = (app.clone(), format!("/spools/{other}"));
        let body = json!({
            "filament_id": second["filament_id"], "status": status, "initial_weight_g": 1000,
            "currency": "USD", "last_dried_at": dried
        });
        async move { call(&app, Method::PUT, &uri, Some(body)).await.1 }
    };
    let time = |v: &Value| {
        let text = v["last_dried_at"].as_str().unwrap_or_else(|| panic!("{v}"));
        chrono::DateTime::parse_from_rfc3339(text).unwrap().to_utc()
    };
    let started = chrono::Utc::now() - chrono::Duration::seconds(1);
    let drying = put("drying", Value::Null).await;
    assert_eq!(drying["status"], "drying");
    assert!(drying["last_dried_at"].is_null(), "{drying}");
    let dried = put("active", Value::Null).await;
    assert_eq!(dried["status"], "active");
    assert!(time(&dried) >= started, "{dried}");

    // A time given with the change is kept as given.
    put("drying", dried["last_dried_at"].clone()).await;
    let given = put("active", json!("2026-01-02T03:04:00Z")).await;
    assert_eq!(time(&given).to_rfc3339(), "2026-01-02T03:04:00+00:00");

    // Changing several at once does the same.
    for status in ["drying", "active"] {
        let (code, done) = call(
            &app,
            Method::POST,
            "/spools/batch",
            Some(json!({ "ids": [other], "action": "status", "status": status })),
        )
        .await;
        assert_eq!(code, StatusCode::OK, "{done}");
        assert_eq!(done["changed"], 1, "{done}");
    }
    let (_, batched) = call(&app, Method::GET, &format!("/spools/{other}"), None).await;
    assert!(time(&batched) >= started, "{batched}");

    // A time set while it was drying is the one that stays.
    put("drying", batched["last_dried_at"].clone()).await;
    let later = (chrono::Utc::now() + chrono::Duration::hours(1)).to_rfc3339();
    let set = put("drying", json!(later)).await;
    let out = put("active", set["last_dried_at"].clone()).await;
    assert_eq!(time(&out), time(&set));
    assert!(time(&out) > chrono::Utc::now(), "{out}");
}

#[tokio::test]
async fn several_spools_in_one_entry() {
    let pool = test_db().await;
    let app = app(pool).await;

    // Two 1 kg spools: one entry, 2 kg between them.
    let mut body = new_spool("Red", "c00", 0.0);
    body.as_object_mut().unwrap().remove("remaining_weight_g");
    body["initial_weight_g"] = json!(2000);
    body["spool_count"] = json!(2);
    let (status, s) = call(&app, Method::POST, "/spools", Some(body.clone())).await;
    assert_eq!(status, StatusCode::CREATED, "{s}");
    assert_eq!(s["spool_count"], 2);
    assert_eq!(s["spools_left"], 2);
    assert_eq!(s["initial_weight_g"], 2000.0);
    assert_eq!(s["spool_weight_g"], 1000.0);
    assert_eq!(s["remaining_weight_g"], 2000.0);
    assert_eq!(s["remaining_pct"], 100.0);
    let id = s["id"].as_str().unwrap().to_string();
    let (_, list) = call(&app, Method::GET, "/spools", None).await;
    assert_eq!(list.as_array().unwrap().len(), 1);

    // Using 300 g starts the first spool.
    let (_, c) = call(
        &app,
        Method::POST,
        &format!("/spools/{id}/weight"),
        Some(json!({ "kind": "quick_adjust", "delta_g": -300 })),
    )
    .await;
    assert_eq!(c["spool"]["remaining_weight_g"], 1700.0);
    assert_eq!(c["spool"]["spools_left"], 2);
    assert_eq!(c["spool"]["remaining_pct"], 85.0);
    // The dashboard counts both: the open one and the sealed one.
    let (_, stats) = call(&app, Method::GET, "/stats", None).await;
    assert_eq!(stats["spools_in_stock"], 2, "{stats}");
    assert_eq!(stats["spools_active"], 1);
    assert_eq!(stats["spools_sealed"], 1);

    // Weighing the spool in use (250 g empty) keeps the full one counted.
    let (_, c) = call(
        &app,
        Method::POST,
        &format!("/spools/{id}/weight"),
        Some(json!({ "kind": "weigh_in", "gross_reading_g": 850 })),
    )
    .await;
    assert_eq!(c["spool"]["remaining_weight_g"], 1600.0, "{c}");

    // Buying another adds a full spool, logged in the history.
    let edit = json!({
        "filament_id": s["filament_id"], "status": "active", "initial_weight_g": 3000,
        "tare_weight_g": 250, "currency": "USD", "spool_count": 3
    });
    let (status, e) = call(
        &app,
        Method::PUT,
        &format!("/spools/{id}"),
        Some(edit.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{e}");
    assert_eq!(e["spool_count"], 3);
    assert_eq!(e["remaining_weight_g"], 2600.0);
    assert_eq!(e["spools_left"], 3);
    assert_eq!(e["remaining_pct"], 86.7);
    let (_, history) = call(
        &app,
        Method::GET,
        &format!("/spools/{id}/weight-events"),
        None,
    )
    .await;
    assert_eq!(history[0]["kind"], "correction");
    assert_eq!(history[0]["delta_g"], 1000.0);

    // Back down to one spool takes two full ones off.
    let mut one = edit.clone();
    one["initial_weight_g"] = json!(1000);
    one["spool_count"] = json!(1);
    let (status, e) = call(
        &app,
        Method::PUT,
        &format!("/spools/{id}"),
        Some(one.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{e}");
    assert_eq!(e["spool_count"], 1);
    assert_eq!(e["remaining_weight_g"], 600.0);

    // A second spool added by mistake, then taken off again.
    let mut full = new_spool("Blue", "00c", 0.0);
    full.as_object_mut().unwrap().remove("remaining_weight_g");
    full["initial_weight_g"] = json!(1000);
    let (_, f) = call(&app, Method::POST, "/spools", Some(full)).await;
    let fid = f["id"].as_str().unwrap().to_string();
    let mut two = json!({
        "filament_id": f["filament_id"], "status": "sealed", "initial_weight_g": 2000,
        "tare_weight_g": 250, "currency": "USD", "spool_count": 2
    });
    let (_, e) = call(
        &app,
        Method::PUT,
        &format!("/spools/{fid}"),
        Some(two.clone()),
    )
    .await;
    assert_eq!(e["remaining_weight_g"], 2000.0, "{e}");
    two["initial_weight_g"] = json!(1000);
    two["spool_count"] = json!(1);
    let (status, e) = call(
        &app,
        Method::PUT,
        &format!("/spools/{fid}"),
        Some(two.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{e}");
    assert_eq!(e["spool_count"], 1);
    assert_eq!(e["remaining_weight_g"], 1000.0);
    assert_eq!(e["status"], "sealed");

    // A smaller net weight cuts what's left down to it.
    two["initial_weight_g"] = json!(750);
    let (status, e) = call(&app, Method::PUT, &format!("/spools/{fid}"), Some(two)).await;
    assert_eq!(status, StatusCode::OK, "{e}");
    assert_eq!(e["remaining_weight_g"], 750.0);
    let (_, history) = call(
        &app,
        Method::GET,
        &format!("/spools/{fid}/weight-events"),
        None,
    )
    .await;
    assert_eq!(history[0]["note"], "Cut down to the new net weight");
    assert_eq!(history[1]["note"], "Spools: 2 → 1");

    for n in [0, 1000] {
        body["spool_count"] = json!(n);
        let (status, _) = call(&app, Method::POST, "/spools", Some(body.clone())).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "spool_count {n}");
    }
}

#[tokio::test]
async fn finds_and_merges_duplicates() {
    let pool = test_db().await;
    let app = app(pool).await;

    let mut one = new_spool("Red", "c00", 1000.0);
    one["label_code"] = json!("R-1");
    one["purchase_price"] = json!(20);
    let (_, a) = call(&app, Method::POST, "/spools", Some(one)).await;
    let a_id = a["id"].as_str().unwrap().to_string();
    let mut two = new_spool("Red", "c00", 1000.0);
    two["purchase_price"] = json!(18);
    two["notes"] = json!("from the sale");
    let (_, b) = call(&app, Method::POST, "/spools", Some(two)).await;
    let b_id = b["id"].as_str().unwrap().to_string();
    assert_eq!(a["filament_id"], b["filament_id"]);
    // Another color and another size aren't duplicates.
    call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Blue", "00c", 1000.0)),
    )
    .await;
    let mut big = new_spool("Red", "c00", 3000.0);
    big["initial_weight_g"] = json!(3000);
    call(&app, Method::POST, "/spools", Some(big)).await;
    // Nor is an open one: it's tracked by itself.
    let mut open = new_spool("Red", "c00", 600.0);
    open["status"] = json!("active");
    call(&app, Method::POST, "/spools", Some(open)).await;

    let (status, dups) = call(
        &app,
        Method::GET,
        &format!("/spools/{a_id}/duplicates"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{dups}");
    let dups = dups.as_array().unwrap();
    assert_eq!(dups.len(), 1, "{dups:?}");
    assert_eq!(dups[0]["id"], b_id.as_str());

    // b's humidity reading and custom value move over.
    let (status, _) = call(
        &app,
        Method::POST,
        &format!("/spools/{b_id}/humidity"),
        Some(json!({ "humidity_pct": 30 })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let (_, field) = call(
        &app,
        Method::POST,
        "/custom-fields",
        Some(json!({ "name": "Dryer", "kind": "text" })),
    )
    .await;
    let field_id = field["id"].as_str().unwrap();
    call(
        &app,
        Method::PUT,
        &format!("/spools/{b_id}/custom"),
        Some(json!({ field_id: "Sunlu" })),
    )
    .await;

    let (status, m) = call(
        &app,
        Method::POST,
        &format!("/spools/{a_id}/merge"),
        Some(json!({ "spool_ids": [b_id] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{m}");
    assert_eq!(m["spool_count"], 2);
    assert_eq!(m["initial_weight_g"], 2000.0);
    assert_eq!(m["remaining_weight_g"], 2000.0);
    assert_eq!(m["spools_left"], 2);
    assert_eq!(m["purchase_price"], 38.0);
    assert_eq!(m["status"], "sealed");
    assert_eq!(m["label_code"], "R-1");
    assert_eq!(m["notes"], "from the sale");
    let (status, _) = call(&app, Method::GET, &format!("/spools/{b_id}"), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (_, h) = call(&app, Method::GET, &format!("/spools/{a_id}/humidity"), None).await;
    assert_eq!(h.as_array().unwrap().len(), 1, "{h}");
    let (_, history) = call(
        &app,
        Method::GET,
        &format!("/spools/{a_id}/weight-events"),
        None,
    )
    .await;
    assert_eq!(history[0]["kind"], "correction");
    assert_eq!(history[0]["delta_g"], 1000.0);
    assert_eq!(history[0]["note"], "Merged in 1 spool");
    assert!(m["custom"].to_string().contains("Sunlu"), "{m}");

    // Nothing left to merge; merging into itself or a different filament fails.
    let (_, dups) = call(
        &app,
        Method::GET,
        &format!("/spools/{a_id}/duplicates"),
        None,
    )
    .await;
    assert_eq!(dups.as_array().unwrap().len(), 0);
    let (status, _) = call(
        &app,
        Method::POST,
        &format!("/spools/{a_id}/merge"),
        Some(json!({ "spool_ids": [a_id] })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (_, list) = call(&app, Method::GET, "/spools", None).await;
    let blue = list
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["color_name"] == "Blue")
        .unwrap()["id"]
        .clone();
    let (status, _) = call(
        &app,
        Method::POST,
        &format!("/spools/{a_id}/merge"),
        Some(json!({ "spool_ids": [blue] })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn filters_and_search() {
    let pool = test_db().await;
    let app = app(pool).await;
    let (_, loc) = call(
        &app,
        Method::POST,
        "/locations",
        Some(json!({ "name": "AMS Slot 2", "kind": "ams_slot" })),
    )
    .await;
    let mut body = new_spool("Jade White", "#F4F4F0", 800.0);
    body["location_id"] = loc["id"].clone();
    body["filament"]["material_code"] = json!("PLA");
    call(&app, Method::POST, "/spools", Some(body)).await;
    call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Red", "#FF0000", 900.0)),
    )
    .await;

    let count = |v: &Value| v.as_array().unwrap().len();
    let (_, r) = call(&app, Method::GET, "/spools?material=pla", None).await;
    assert_eq!(count(&r), 1);
    let (_, r) = call(&app, Method::GET, "/spools?material_family=PETG", None).await;
    assert_eq!(count(&r), 1);
    let (_, r) = call(
        &app,
        Method::GET,
        &format!("/spools?location_id={}", loc["id"].as_str().unwrap()),
        None,
    )
    .await;
    assert_eq!(r[0]["location_name"], "AMS Slot 2");
    let (_, r) = call(&app, Method::GET, "/spools?q=jade", None).await;
    assert_eq!(count(&r), 1);
    let (_, r) = call(&app, Method::GET, "/spools?color=re", None).await;
    assert_eq!(r[0]["color_name"], "Red");
    // Wildcards in user input are literal.
    let (_, r) = call(&app, Method::GET, "/spools?q=%25", None).await;
    assert_eq!(count(&r), 0);

    // A search of several words finds the spools that have every word
    // somewhere, in any order: brand, material, color, product, label code,
    // lot number, notes or location.
    let (_, garage) = call(
        &app,
        Method::POST,
        "/locations",
        Some(json!({ "name": "Garage", "kind": "other" })),
    )
    .await;
    let (status, bin) = call(
        &app,
        Method::POST,
        "/locations",
        Some(json!({ "name": "Bin 7", "kind": "dry_box", "parent_id": garage["id"] })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{bin}");
    let mut body = new_spool("Sky Blue", "#3090FF", 700.0);
    body["location_id"] = bin["id"].clone();
    body["filament"]["brand_name"] = json!("Polymaker");
    body["filament"]["material_code"] = json!("ASA");
    body["filament"]["product_name"] = json!("PolyLite");
    body["lot_number"] = json!("LOT-77");
    body["notes"] = json!("50%_off at the fair");
    let (status, blue) = call(&app, Method::POST, "/spools", Some(body)).await;
    assert_eq!(status, StatusCode::CREATED, "{blue}");
    let found = |q: &'static str| {
        let app = app.clone();
        async move {
            let (status, r) = call(&app, Method::GET, &format!("/spools?q={q}"), None).await;
            assert_eq!(status, StatusCode::OK, "{q}: {r}");
            let mut colors: Vec<String> = r
                .as_array()
                .unwrap()
                .iter()
                .map(|s| s["color_name"].as_str().unwrap().to_string())
                .collect();
            colors.sort();
            colors
        }
    };
    assert_eq!(found("red%20petg").await, ["Red"]);
    assert_eq!(found("PETG%20%20red").await, ["Red"]);
    assert_eq!(found("bambu%20red").await, ["Red"]);
    assert_eq!(found("bambu+lab+hf").await, ["Jade White", "Red"]);
    assert_eq!(found("blue%20asa%20polymaker").await, ["Sky Blue"]);
    assert_eq!(found("red%20asa").await, [""; 0]);
    // One word still works as before.
    assert_eq!(found("bambu").await, ["Jade White", "Red"]);
    // A location's name, and for your own spools the ones it is inside.
    assert_eq!(found("ams").await, ["Jade White"]);
    assert_eq!(found("slot%20jade").await, ["Jade White"]);
    assert_eq!(found("ams%20red").await, [""; 0]);
    assert_eq!(found("bin").await, ["Sky Blue"]);
    assert_eq!(found("garage").await, ["Sky Blue"]);
    assert_eq!(found("garage%20blue").await, ["Sky Blue"]);
    assert_eq!(found("garage%20red").await, [""; 0]);
    // Lot number and notes, with % and _ taken as typed.
    assert_eq!(found("lot-77").await, ["Sky Blue"]);
    assert_eq!(found("50%25_off").await, ["Sky Blue"]);
    assert_eq!(found("%25%20fair").await, ["Sky Blue"]);
    assert_eq!(found("5_%25").await, [""; 0]);
    assert_eq!(found("50%25%25off").await, [""; 0]);
    assert_eq!(found("_").await, ["Sky Blue"]);
    // It combines with the other filters.
    let (_, r) = call(&app, Method::GET, "/spools?q=bambu%20hf&material=pla", None).await;
    assert_eq!(count(&r), 1);
    assert_eq!(r[0]["color_name"], "Jade White");
}

#[tokio::test]
async fn validation_errors() {
    let pool = test_db().await;
    let app = app(pool).await;
    let mut bad = new_spool("Blue", "#0000FF", 1000.0);
    // A material is added by being used, but not one that can't be a code.
    bad["filament"]["material_code"] = json!("un/obtain(ium)");
    let (status, body) = call(&app, Method::POST, "/spools", Some(bad)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"]["code"], "bad_request");
    let message = body["error"]["message"].as_str().unwrap();
    assert!(message.contains("can't be a material code"), "{message}");

    let mut bad = new_spool("Blue", "#0000FF", 1000.0);
    bad["filament"]["nozzle_temp_min_c"] = json!(900);
    let (status, _) = call(&app, Method::POST, "/spools", Some(bad)).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    let (status, _) = call(
        &app,
        Method::GET,
        "/spools/00000000-0000-0000-0000-000000000000",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let (_, spool) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Blue", "#0000FF", 1000.0)),
    )
    .await;
    let (status, body) = call(
        &app,
        Method::POST,
        &format!("/spools/{}/weight", spool["id"].as_str().unwrap()),
        Some(json!({ "kind": "print", "delta_g": 25 })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");

    let (status, _) = call(
        &app,
        Method::POST,
        "/filaments/parse-url",
        Some(json!({ "url": "http://127.0.0.1/admin" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

/// A request the API turns away before a handler sees it (a malformed id,
/// a bad query value, broken JSON, an unknown path) gets the same JSON error
/// shape as everything else, without repeating what was sent.
#[tokio::test]
async fn refused_requests_answer_in_the_json_error_shape() {
    let pool = test_db().await;
    let app = app(pool).await;
    let raw = |method: Method,
               uri: &'static str,
               content_type: Option<&'static str>,
               body: &'static str| {
        let app = app.clone();
        async move {
            let mut req = Request::builder().method(method).uri(uri);
            if let Some(t) = content_type {
                req = req.header("content-type", t);
            }
            let resp = app
                .oneshot(req.body(Body::from(body)).unwrap())
                .await
                .unwrap();
            let status = resp.status();
            let headers = resp.headers().clone();
            let bytes = resp.into_body().collect().await.unwrap().to_bytes();
            let text = String::from_utf8_lossy(&bytes).to_string();
            let json: Value = serde_json::from_slice(&bytes)
                .unwrap_or_else(|_| panic!("{uri} didn't answer in JSON: {text}"));
            (status, headers, json, text)
        }
    };
    let json = Some("application/json");
    for (method, uri, content_type, body, status, code) in [
        (
            Method::GET,
            "/spools/not-a-uuid%3Cscript%3E",
            None,
            "",
            400,
            "bad_request",
        ),
        (Method::DELETE, "/spools/123", None, "", 400, "bad_request"),
        (
            Method::PUT,
            "/spools/zzz/favorite",
            json,
            r#"{"favorite":true}"#,
            400,
            "bad_request",
        ),
        (
            Method::GET,
            "/spools/00000000-0000-0000-0000-000000000000/weight-events?limit=lots",
            None,
            "",
            400,
            "bad_request",
        ),
        (
            Method::POST,
            "/locations",
            json,
            r#"{"name": "#,
            400,
            "bad_request",
        ),
        (
            Method::POST,
            "/locations",
            json,
            r#"{"name": 7}"#,
            422,
            "validation_failed",
        ),
        (
            Method::POST,
            "/locations",
            Some("text/plain"),
            r#"{"name":"x"}"#,
            415,
            "unsupported_media_type",
        ),
        (
            Method::PATCH,
            "/locations",
            json,
            "{}",
            405,
            "method_not_allowed",
        ),
        (Method::GET, "/does-not-exist", None, "", 404, "not_found"),
        (Method::POST, "/spools/x/y/z", json, "{}", 404, "not_found"),
    ] {
        let (got, headers, answer, text) = raw(method.clone(), uri, content_type, body).await;
        assert_eq!(got.as_u16(), status, "{method} {uri}: {text}");
        assert_eq!(answer["error"]["code"], code, "{method} {uri}: {text}");
        assert!(answer["error"]["message"].is_string(), "{text}");
        assert!(
            headers[header::CONTENT_TYPE]
                .to_str()
                .unwrap()
                .starts_with("application/json"),
            "{method} {uri}"
        );
        assert_eq!(headers[header::CACHE_CONTROL], "no-store", "{method} {uri}");
        for internal in [
            "Uuid",
            "UUID",
            "not-a-uuid",
            "script",
            "lots",
            "target type",
            "axum",
        ] {
            assert!(
                !text.contains(internal),
                "{method} {uri} repeats {internal:?}: {text}"
            );
        }
    }
    // A JSON body that doesn't fit still says what is wrong with it.
    let (_, _, answer, _) = raw(Method::POST, "/locations", json, r#"{"name": 7}"#).await;
    let message = answer["error"]["message"].as_str().unwrap();
    assert!(
        message.starts_with("A value in the request is missing or the wrong kind"),
        "{message}"
    );

    // Answers that worked aren't kept by browsers or proxies either.
    let req = Request::builder()
        .uri("/spools")
        .body(Body::empty())
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(resp.headers()[header::CACHE_CONTROL], "no-store");
}

/// The built frontend is served from STATIC_DIR, and any other path that
/// isn't a file gets index.html with 200, so links to client routes work.
/// With BASE_PATH set, everything moves under it, and the placeholder the
/// build leaves in its files becomes the base path.
#[tokio::test]
async fn serves_frontend_with_spa_fallback() {
    let pool = test_db().await;
    let dir = std::env::temp_dir().join(format!("rollcall-static-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(dir.join("_app")).unwrap();
    std::fs::write(
        dir.join("index.html"),
        "<script src=\"/__rollcall_base__/_app/app.js\"></script>",
    )
    .unwrap();
    std::fs::write(dir.join("_app/app.js"), "base=\"/__rollcall_base__\"").unwrap();

    for base in ["", "/rollcall"] {
        let config = rollcall::config::Config {
            database_url: String::new(),
            bind_addr: String::new(),
            static_dir: Some(dir.clone()),
            cors_origin: None,
            trusted_proxies: Default::default(),
            base_path: base.to_string(),
            public_url: None,
            update_check: false,
            frame_ancestors: rollcall::config::DEFAULT_FRAME_ANCESTORS.into(),
            scraper: ScraperConfig::default(),
            llm: None,
            upload_dir: test_upload_dir(),
            backup_dir: test_upload_dir(),
            library_dir: test_upload_dir().join("library"),
            catalog: rollcall::config::CatalogConfig {
                urls: Vec::new(),
                spoolmandb_urls: Vec::new(),
                ..Default::default()
            },
        };
        let state = AppState {
            pool: pool.clone(),
            scraper: Arc::new(ScraperService::new(&ScraperConfig::default(), None).unwrap()),
            uploads: Arc::new(config.upload_dir.clone()),
            backups: Arc::new(config.backup_dir.clone()),
            library: Arc::new(config.library_dir.clone()),
            catalog: test_catalog(),
            events: Default::default(),
            printers: rollcall::connect::Connections::new(pool.clone(), Default::default()),
            notify: rollcall::notify::Notifier::new(pool.clone(), None),
        };
        let web = rollcall::web::WebApp::load(&dir, base).unwrap();
        let app = routes::router(state, &config, Some(web));

        let index = format!("<script src=\"{base}/_app/app.js\"></script>");
        let js = format!("base=\"{base}\"");
        for (uri, expected) in [
            (format!("{base}/"), index.as_str()),
            (format!("{base}/spools/some-id"), index.as_str()),
            (format!("{base}/_app/app.js"), js.as_str()),
        ] {
            let req = Request::builder().uri(&uri).body(Body::empty()).unwrap();
            let resp = app.clone().oneshot(req).await.unwrap();
            assert_eq!(resp.status(), StatusCode::OK, "{uri}");
            assert_eq!(resp.headers()[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
            let csp = resp.headers()[header::CONTENT_SECURITY_POLICY]
                .to_str()
                .unwrap()
                .to_string();
            assert!(csp.contains("frame-ancestors 'self'"), "{uri}: {csp}");
            if expected == index {
                assert!(csp.contains("script-src 'self'"), "{uri}: {csp}");
            }
            let bytes = resp.into_body().collect().await.unwrap().to_bytes();
            assert_eq!(String::from_utf8_lossy(&bytes), expected, "{uri}");
        }
        // A missing build file is a 404, not the app.
        let req = Request::builder()
            .uri(format!("{base}/_app/missing.js"))
            .body(Body::empty())
            .unwrap();
        let resp = app.clone().oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::NOT_FOUND);

        // Pages say which browser features they use; other files don't need to.
        for (uri, expected) in [
            (format!("{base}/"), true),
            (format!("{base}/prints"), true),
            (format!("{base}/_app/app.js"), false),
            (format!("{base}/api/health"), false),
        ] {
            let req = Request::builder().uri(&uri).body(Body::empty()).unwrap();
            let resp = app.clone().oneshot(req).await.unwrap();
            let policy = resp.headers().get("permissions-policy");
            assert_eq!(policy.is_some(), expected, "{uri}");
            if let Some(policy) = policy {
                assert_eq!(
                    policy,
                    "camera=(self), microphone=(), geolocation=(), payment=()"
                );
            }
        }

        // An API path that doesn't exist is the API's 404, not the app's
        // page with a 200; the app's own routes still get the page.
        for uri in [
            format!("{base}/api/does-not-exist"),
            format!("{base}/api/spools/x/y/z"),
            format!("{base}/api/"),
            format!("{base}/api"),
        ] {
            let (status, _, body) = send(&app, Method::GET, &uri, None, None).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{uri}");
            assert_eq!(body["error"]["code"], "not_found", "{uri}: {body}");
        }
        let req = Request::builder()
            .uri(format!("{base}/apiary"))
            .body(Body::empty())
            .unwrap();
        let resp = app.clone().oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        assert!(
            resp.headers()[header::CONTENT_TYPE]
                .to_str()
                .unwrap()
                .starts_with("text/html")
        );
        // The API isn't kept by browsers or proxies; the app's files say
        // for themselves.
        let req = Request::builder()
            .uri(format!("{base}/api/health"))
            .body(Body::empty())
            .unwrap();
        let resp = app.clone().oneshot(req).await.unwrap();
        assert_eq!(resp.headers()[header::CACHE_CONTROL], "no-store");
        let req = Request::builder()
            .uri(format!("{base}/"))
            .body(Body::empty())
            .unwrap();
        let resp = app.clone().oneshot(req).await.unwrap();
        assert_eq!(resp.headers()[header::CACHE_CONTROL], "no-cache");

        let (status, body) = call(&app, Method::GET, &format!("{base}/api/health?x=1"), None).await;
        assert_eq!(status, StatusCode::OK, "{base}");
        assert_eq!(body["status"], "ok");

        if !base.is_empty() {
            let req = Request::builder().uri("/").body(Body::empty()).unwrap();
            let resp = app.clone().oneshot(req).await.unwrap();
            assert_eq!(resp.status(), StatusCode::TEMPORARY_REDIRECT);
            assert_eq!(resp.headers()["location"], "/rollcall/");
            let (status, _) = call(&app, Method::GET, "/api/health", None).await;
            assert_eq!(status, StatusCode::NOT_FOUND);
            let (status, _) = call(&app, Method::GET, "/rollcallx/api/health", None).await;
            assert_eq!(status, StatusCode::NOT_FOUND);
        }

        // Every response carries an id for the logs: pages, the API and its
        // errors alike. A short, plain one that came with the request is
        // kept, so a proxy's id follows the request; anything else is replaced.
        for uri in [
            format!("{base}/"),
            format!("{base}/api/health"),
            format!("{base}/api/does-not-exist"),
            format!("{base}/api/spools"),
        ] {
            let req = Request::builder().uri(&uri).body(Body::empty()).unwrap();
            let resp = app.clone().oneshot(req).await.unwrap();
            let id = resp.headers()["x-request-id"].to_str().unwrap();
            assert_eq!(id.len(), 32, "{uri}: {id}");
            assert!(id.bytes().all(|b| b.is_ascii_hexdigit()), "{uri}: {id}");
        }
        for (sent, kept) in [
            ("proxy-7f3a.01_b", true),
            ("two words", false),
            ("<script>", false),
            (&"a".repeat(65), false),
        ] {
            let req = Request::builder()
                .uri(format!("{base}/api/health"))
                .header("x-request-id", sent)
                .body(Body::empty())
                .unwrap();
            let resp = app.clone().oneshot(req).await.unwrap();
            let id = resp.headers()["x-request-id"].to_str().unwrap();
            assert_eq!(id == sent, kept, "{sent}: {id}");
            assert!(!id.is_empty());
        }

        // With the database gone, health says so: a 503 in the same shape,
        // so `rollcall health` and a container's health check fail. Done
        // last, on the last round, since it closes the pool.
        if !base.is_empty() {
            pool.close().await;
            let (status, body) = call(&app, Method::GET, &format!("{base}/api/health"), None).await;
            assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
            assert_eq!(body["status"], "unavailable");
            assert_eq!(body["error"]["code"], "unavailable");
        }
    }

    std::fs::remove_dir_all(dir).ok();
}

/// `/metrics` is off until it has a token, asks for it, and then describes
/// the inventory, the printers, the server and its requests in the
/// Prometheus text format. And `/api/health` asks the database.
#[tokio::test]
async fn metrics_for_prometheus() {
    use rollcall::models::{LinkState, Live};
    let pool = test_db().await;
    let st = state(pool.clone());
    let (app, _) = as_user_in(st.clone(), "alice").await;
    let (_, spool) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Green", "#00ff00", 120.0)),
    )
    .await;
    let sid = spool["id"].as_str().unwrap().to_string();
    let material = spool["material_code"].as_str().unwrap().to_string();
    let (_, printer) = call(
        &app,
        Method::POST,
        "/printers",
        Some(json!({ "name": "Voron \"2.4\"" })),
    )
    .await;
    let pid = printer["id"].as_str().unwrap().to_string();
    let (status, c) = call(
        &app,
        Method::PUT,
        &format!("/printers/{pid}/connection"),
        Some(json!({ "kind": "moonraker", "host": "192.0.2.1", "enabled": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{c}");
    st.printers
        .pretend(
            pid.parse().unwrap(),
            Live {
                state: LinkState::Online,
                progress: Some(42),
                ..Default::default()
            },
        )
        .await;
    let (url, _got) = webhook_receiver().await;
    let (_, channel) = call(
        &app,
        Method::POST,
        "/notifications/channels",
        Some(json!({ "kind": "webhook", "name": "Hook", "url": url })),
    )
    .await;
    let cid = channel["id"].as_str().unwrap();
    call(
        &app,
        Method::POST,
        &format!("/notifications/channels/{cid}/test"),
        None,
    )
    .await;

    // As the server lays it out: the API under /api, metrics next to it.
    let for_metrics = st.clone();
    let site = Router::new().nest("/api", routes::api(st.clone())).route(
        "/metrics",
        axum::routing::get(move |headers: HeaderMap| {
            let state = for_metrics.clone();
            async move { rollcall::metrics::serve(&state, &headers).await }
        }),
    );
    let get = |uri: &str, token: Option<&str>| {
        let site = site.clone();
        let mut req = Request::builder().uri(uri);
        if let Some(t) = token {
            req = req.header(header::AUTHORIZATION, format!("Bearer {t}"));
        }
        let req = req.body(Body::empty()).unwrap();
        async move {
            let resp = site.oneshot(req).await.unwrap();
            let status = resp.status();
            let kind = resp
                .headers()
                .get(header::CONTENT_TYPE)
                .map(|v| v.to_str().unwrap().to_string());
            let bytes = resp.into_body().collect().await.unwrap().to_bytes();
            (status, kind, String::from_utf8_lossy(&bytes).to_string())
        }
    };

    let (status, _, body) = get("/api/health", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, r#"{"status":"ok"}"#);
    // An address with an id in it, to see how it's counted.
    let (status, ..) = get(&format!("/api/spools/{sid}"), None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    // Off unless a token is set: nothing about the inventory leaks.
    let (status, _, body) = get("/metrics", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert!(!body.contains("rollcall_"));
    rollcall::metrics::set_token(Some("scrape-me".into()));
    for wrong in [None, Some("scrape-you"), Some("")] {
        let (status, _, body) = get("/metrics", wrong).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{wrong:?}");
        assert!(!body.contains("rollcall_"));
    }
    let (status, kind, text) = get("/metrics", Some("scrape-me")).await;
    assert_eq!(status, StatusCode::OK, "{text}");
    assert_eq!(
        kind.as_deref(),
        Some("text/plain; version=0.0.4; charset=utf-8")
    );

    let has = |line: &str| {
        assert!(
            text.lines().any(|l| l == line),
            "no line {line:?} in\n{text}"
        )
    };
    let starts = |prefix: &str| {
        assert!(
            text.lines().any(|l| l.starts_with(prefix)),
            "no line starting {prefix:?} in\n{text}"
        )
    };
    starts("rollcall_build_info{version=\"");
    has("# TYPE rollcall_spools gauge");
    has(&format!(
        "rollcall_spools{{status=\"sealed\",material=\"{material}\"}} 1"
    ));
    has(&format!(
        "rollcall_filament_grams{{status=\"sealed\",material=\"{material}\"}} 120"
    ));
    has("rollcall_low_stock_spools 1");
    has("rollcall_accounts 1");
    has("rollcall_prints_waiting 0");
    // Names are escaped; the state it's in is the 1.
    has(r#"rollcall_printer_state{printer="Voron \"2.4\"",kind="moonraker",state="online"} 1"#);
    has(r#"rollcall_printer_state{printer="Voron \"2.4\"",kind="moonraker",state="offline"} 0"#);
    has(r#"rollcall_printer_progress_percent{printer="Voron \"2.4\"",kind="moonraker"} 42"#);
    has("rollcall_mqtt_connected 0");
    starts("rollcall_db_pool_connections{state=\"idle\"} ");
    starts("rollcall_db_pool_max_connections ");
    starts("rollcall_notifications_total{channel=\"webhook\",result=\"delivered\"} ");
    // Requests by the route's pattern, never the address: no ids as labels.
    starts(r#"rollcall_http_requests_total{method="GET",route="/api/health",status="200"} "#);
    starts(r#"rollcall_http_requests_total{method="GET",route="/api/spools/{id}",status="401"} "#);
    starts(
        r#"rollcall_http_request_duration_seconds_bucket{method="GET",route="/api/health",le="+Inf"} "#,
    );
    starts(r#"rollcall_http_request_duration_seconds_count{method="GET",route="/api/health"} "#);
    assert!(!text.contains(&sid), "an id became a label");
    // Every sample line is a name, optional labels, and a number.
    for line in text.lines().filter(|l| !l.starts_with('#')) {
        let value = line.rsplit(' ').next().unwrap();
        assert!(value.parse::<f64>().is_ok(), "{line}");
        assert!(line.starts_with("rollcall_"), "{line}");
    }

    // A logged print shows up by how it went.
    pool.run(
        rollcall::db::q(
            "INSERT INTO prints (id, owner_id, name, fingerprint, outcome, created_at) \
             SELECT $1, owner_id, 'Benchy', 'by-hand:1', 'failed', $2 FROM spools WHERE id = $3",
        )
        .bind(rollcall::db::new_id())
        .bind(rollcall::db::now())
        .bind(sid.parse::<uuid::Uuid>().unwrap()),
    )
    .await
    .unwrap();
    let (_, _, text) = get("/metrics", Some("scrape-me")).await;
    assert!(
        text.lines()
            .any(|l| l == "rollcall_prints{result=\"failed\"} 1"),
        "{text}"
    );
    assert!(
        text.lines()
            .any(|l| l == "rollcall_print_grams{result=\"failed\"} 0"),
        "{text}"
    );

    // The health check notices a database that's gone.
    pool.close().await;
    let (status, _, body) = get("/api/health", None).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    let body: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(body["status"], "unavailable");
    assert_eq!(body["error"]["code"], "unavailable");
}

#[tokio::test]
async fn edit_filament() {
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    let (status, spool) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Black", "#000000", 800.0)),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let filament_id = spool["filament_id"].as_str().unwrap().to_string();
    let uri = format!("/filaments/{filament_id}");

    let edit = json!({
        "brand_name": "polymaker",
        "material_code": "pla",
        "product_name": "PolyTerra",
        "color_name": " Charcoal Black ",
        "color_hex": "222",
        "diameter_mm": 1.75,
        "nozzle_temp_min_c": 190,
        "nozzle_temp_max_c": 220,
        "td_value": 1.2
    });
    let (status, f) = call(&app, Method::PUT, &uri, Some(edit.clone())).await;
    assert_eq!(status, StatusCode::OK, "{f}");
    assert_eq!(f["brand_name"], "Polymaker");
    assert_eq!(f["material_code"], "PLA");
    assert_eq!(f["color_name"], "Charcoal Black");
    assert_eq!(f["color_hex"], "#222222");
    assert_eq!(f["nozzle_temp_max_c"], 220);
    // Fields left out are cleared, like the spool PUT.
    assert_eq!(f["bed_temp_min_c"], Value::Null);

    // The spool shows the new details.
    let (_, s) = call(
        &app,
        Method::GET,
        &format!("/spools/{}", spool["id"].as_str().unwrap()),
        None,
    )
    .await;
    assert_eq!(s["brand_name"], "Polymaker");
    assert_eq!(s["color_name"], "Charcoal Black");

    // Bad input is a 400, a missing filament a 404.
    let mut bad = edit.clone();
    bad["material_code"] = json!("no pe!");
    let (status, _) = call(&app, Method::PUT, &uri, Some(bad)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let mut bad = edit.clone();
    bad["nozzle_temp_min_c"] = json!(260);
    let (status, body) = call(&app, Method::PUT, &uri, Some(bad)).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    // In Rollcall's words, not the database's: no table, column or
    // constraint names, and nothing of what was sent.
    assert_eq!(body["error"]["code"], "validation_failed");
    let message = body["error"]["message"].as_str().unwrap();
    assert!(message.ends_with("Rollcall accepts."), "{message}");
    for raw in [
        "filaments",
        "nozzle_temp",
        "_ck",
        "constraint",
        "CHECK",
        "260",
    ] {
        assert!(!message.contains(raw), "{message}");
    }

    // The product link is shown as a link, so it has to be a web address.
    for link in [
        "javascript:alert(1)",
        "data:text/html,x",
        "example.com/pla",
        "https://",
    ] {
        let mut bad = edit.clone();
        bad["source_url"] = json!(link);
        let (status, body) = call(&app, Method::PUT, &uri, Some(bad)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{link}: {body}");
        assert!(
            body["error"]["message"]
                .as_str()
                .unwrap()
                .contains("http://"),
            "{body}"
        );
        let mut new = new_spool("Pink", "#ff00ff", 500.0);
        new["filament"]["source_url"] = json!(link);
        let (status, body) = call(&app, Method::POST, "/spools", Some(new)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{link}: {body}");
    }
    let mut good = edit.clone();
    good["source_url"] = json!(" https://example.com/pla?color=charcoal ");
    let (status, f) = call(&app, Method::PUT, &uri, Some(good)).await;
    assert_eq!(status, StatusCode::OK, "{f}");
    assert_eq!(f["source_url"], "https://example.com/pla?color=charcoal");
    // One saved before this was checked still reads, and can be fixed.
    pool.run(rollcall::db::q(
        "UPDATE filaments SET source_url = 'javascript:alert(1)'",
    ))
    .await
    .unwrap();
    let (status, f) = call(&app, Method::GET, &uri, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(f["source_url"], "javascript:alert(1)");
    let (status, list) = call(&app, Method::GET, "/spools", None).await;
    assert_eq!(status, StatusCode::OK, "{list}");
    let (status, f) = call(&app, Method::PUT, &uri, Some(edit.clone())).await;
    assert_eq!(status, StatusCode::OK, "{f}");
    assert!(f["source_url"].is_null());
    let (status, _) = call(
        &app,
        Method::PUT,
        "/filaments/00000000-0000-7000-8000-000000000000",
        Some(edit),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

/// A filament's finish and its colors: more than two, in order, with the
/// two fields from before kept in step for clients that only know those.
#[tokio::test]
async fn filament_finish_and_colors() {
    let pool = test_db().await;
    let app = app(pool).await;

    // All of it when adding a spool, with the lot number.
    let mut body = new_spool("Sunset", "#000000", 1000.0);
    body["filament"]["product_name"] = json!("PLA Silk+");
    body["filament"]["color_hexes"] = json!(["#ff0000", "ffa500", "nope", "#FFFF00"]);
    body["filament"]["multi_color"] = json!("gradient");
    body["filament"]["finish"] = json!("silk");
    body["filament"]["td_value"] = json!(4.5);
    body["lot_number"] = json!("L-2026-11");
    let (status, spool) = call(&app, Method::POST, "/spools", Some(body)).await;
    assert_eq!(status, StatusCode::CREATED, "{spool}");
    assert_eq!(spool["lot_number"], "L-2026-11");
    assert_eq!(spool["finish"], "silk");
    assert_eq!(spool["multi_color"], "gradient");
    assert_eq!(spool["td_value"], 4.5);
    // The list wins over color_hex, and what isn't a color is left out.
    let colors = json!(["#FF0000", "#FFA500", "#FFFF00"]);
    assert_eq!(spool["color_hexes"], colors);
    assert_eq!(spool["color_hex"], "#FF0000");
    assert_eq!(spool["color_hex_secondary"], "#FFA500");
    let uri = format!("/filaments/{}", spool["filament_id"].as_str().unwrap());
    let (_, f) = call(&app, Method::GET, &uri, None).await;
    assert_eq!(f["color_hexes"], colors);
    assert_eq!(f["color_hex_secondary"], "#FFA500");
    assert_eq!(f["finish"], "silk");
    assert_eq!(f["multi_color"], "gradient");
    let (_, list) = call(&app, Method::GET, "/filaments", None).await;
    assert_eq!(list[0]["color_hexes"], colors);

    // A client from before sends the two colors it knows and nothing
    // else: the third color, the finish and the kind stay.
    let old = json!({
        "brand_name": f["brand_name"], "material_code": f["material_code"],
        "product_name": f["product_name"], "color_name": "Sunset",
        "color_hex": "#FF0000", "color_hex_secondary": "#FFA500", "diameter_mm": 1.75
    });
    let (status, f) = call(&app, Method::PUT, &uri, Some(old.clone())).await;
    assert_eq!(status, StatusCode::OK, "{f}");
    assert_eq!(f["color_hexes"], colors);
    assert_eq!(f["finish"], "silk");
    assert_eq!(f["multi_color"], "gradient");
    // Sent as null, they're cleared.
    let mut clear = old.clone();
    clear["finish"] = Value::Null;
    clear["multi_color"] = Value::Null;
    let (_, f) = call(&app, Method::PUT, &uri, Some(clear)).await;
    assert_eq!(f["finish"], Value::Null);
    assert_eq!(f["multi_color"], Value::Null);
    assert_eq!(f["color_hexes"], colors);
    // Without its second color it has one color, and no kind.
    let mut one = old.clone();
    one["color_hex_secondary"] = Value::Null;
    one["multi_color"] = json!("coextruded");
    let (_, f) = call(&app, Method::PUT, &uri, Some(one)).await;
    assert_eq!(f["color_hexes"], json!(["#FF0000"]));
    assert_eq!(f["color_hex_secondary"], Value::Null);
    assert_eq!(f["multi_color"], Value::Null);
    // A list replaces them all; an empty one leaves no color.
    let mut list = old.clone();
    list["color_hexes"] = json!(["#111", "#222", "#333", "#444"]);
    list["multi_color"] = json!("coextruded");
    list["finish"] = json!("matte");
    let (_, f) = call(&app, Method::PUT, &uri, Some(list.clone())).await;
    assert_eq!(
        f["color_hexes"],
        json!(["#111111", "#222222", "#333333", "#444444"])
    );
    assert_eq!(f["color_hex"], "#111111");
    assert_eq!(f["multi_color"], "coextruded");
    let (_, s) = call(
        &app,
        Method::GET,
        &format!("/spools/{}", spool["id"].as_str().unwrap()),
        None,
    )
    .await;
    assert_eq!(s["color_hexes"], f["color_hexes"]);
    assert_eq!(s["finish"], "matte");
    list["color_hexes"] = json!([]);
    let (_, f) = call(&app, Method::PUT, &uri, Some(list.clone())).await;
    assert_eq!(f["color_hexes"], json!([]));
    assert_eq!(f["color_hex"], Value::Null);
    assert_eq!(f["multi_color"], Value::Null);
    // Too many colors, or a finish that isn't one, is refused.
    list["color_hexes"] = json!([
        "#1", "#111", "#222", "#333", "#444", "#555", "#666", "#777", "#888", "#999"
    ]);
    let (status, body) = call(&app, Method::PUT, &uri, Some(list.clone())).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    list["color_hexes"] = json!(["#111"]);
    list["finish"] = json!("shiny");
    let (status, _) = call(&app, Method::PUT, &uri, Some(list)).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    // Left out for a new filament, the finish and the kind are what its
    // names say; sent as null they stay unknown.
    let mut guessed = new_spool("Galaxy Purple", "#4b0082", 1000.0);
    guessed["filament"]["product_name"] = json!("PLA Dual Color");
    guessed["filament"]["color_hex_secondary"] = json!("#00ffff");
    let (_, g) = call(&app, Method::POST, "/spools", Some(guessed)).await;
    assert_eq!(g["finish"], "sparkle", "{g}");
    assert_eq!(g["multi_color"], "coextruded");
    assert_eq!(g["color_hexes"], json!(["#4B0082", "#00FFFF"]));
    let mut unknown = new_spool("Silk Gold", "#d4af37", 1000.0);
    unknown["filament"]["finish"] = Value::Null;
    let (_, u) = call(&app, Method::POST, "/spools", Some(unknown)).await;
    assert_eq!(u["finish"], Value::Null, "{u}");
    assert_eq!(u["color_hexes"], json!(["#D4AF37"]));
    let (_, plain) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Jade White", "#ffffff", 1000.0)),
    )
    .await;
    assert_eq!(plain["finish"], Value::Null);
    assert_eq!(plain["multi_color"], Value::Null);

    // Spools by finish.
    let names = |list: &Value| -> Vec<String> {
        list.as_array()
            .unwrap()
            .iter()
            .map(|s| s["color_name"].as_str().unwrap().to_string())
            .collect()
    };
    let (status, list) = call(&app, Method::GET, "/spools?finish=sparkle", None).await;
    assert_eq!(status, StatusCode::OK, "{list}");
    assert_eq!(names(&list), ["Galaxy Purple"]);
    let (_, list) = call(&app, Method::GET, "/spools?finish=matte&q=sunset", None).await;
    assert_eq!(names(&list), ["Sunset"]);
    let (_, list) = call(&app, Method::GET, "/spools?finish=glow", None).await;
    assert_eq!(names(&list), [""; 0]);
    let (status, _) = call(&app, Method::GET, "/spools?finish=shiny", None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn settings_printers_and_locations() {
    let pool = test_db().await;
    let app = app(pool).await;

    // Settings: defaults, update, and the dashboard follows the threshold.
    let (status, s) = call(&app, Method::GET, "/settings", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(s["low_stock_threshold_g"], 200.0);
    assert_eq!(s["default_currency"], "USD");
    call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Red", "#FF0000", 300.0)),
    )
    .await;
    let (_, stats) = call(&app, Method::GET, "/stats", None).await;
    assert_eq!(stats["low_stock_count"], 0);
    let (status, s) = call(
        &app,
        Method::PUT,
        "/settings",
        Some(json!({ "low_stock_threshold_g": 350, "default_currency": " eur " })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{s}");
    assert_eq!(s["default_currency"], "EUR");
    let (_, stats) = call(&app, Method::GET, "/stats", None).await;
    assert_eq!(stats["low_stock_count"], 1);
    let (status, _) = call(
        &app,
        Method::PUT,
        "/settings",
        Some(json!({ "low_stock_threshold_g": -1, "default_currency": "USD" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    // Printers: only one default at a time.
    let (status, x1) = call(
        &app,
        Method::POST,
        "/printers",
        Some(json!({ "name": " X1C ", "model": "Bambu Lab X1 Carbon", "is_default": true })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{x1}");
    assert_eq!(x1["name"], "X1C");
    assert_eq!(x1["nozzle_diameter_mm"], 0.4);
    let (_, mk4) = call(
        &app,
        Method::POST,
        "/printers",
        Some(json!({ "name": "MK4", "nozzle_diameter_mm": 0.6, "is_default": true })),
    )
    .await;
    let (_, list) = call(&app, Method::GET, "/printers", None).await;
    let defaults: Vec<_> = list
        .as_array()
        .unwrap()
        .iter()
        .filter(|p| p["is_default"] == true)
        .map(|p| p["name"].clone())
        .collect();
    assert_eq!(defaults, vec![json!("MK4")]);
    let x1_uri = format!("/printers/{}", x1["id"].as_str().unwrap());
    let (status, x1b) = call(
        &app,
        Method::PUT,
        &x1_uri,
        Some(json!({ "name": "X1C", "notes": "AMS", "is_default": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(x1b["is_default"], true);
    let (_, list) = call(&app, Method::GET, "/printers", None).await;
    assert_eq!(list[0]["name"], "X1C");
    assert_eq!(list[1]["is_default"], false);
    let (status, _) = call(
        &app,
        Method::POST,
        "/printers",
        Some(json!({ "name": "x1c" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    let mk4_uri = format!("/printers/{}", mk4["id"].as_str().unwrap());
    let (status, _) = call(&app, Method::DELETE, &mk4_uri, None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = call(&app, Method::DELETE, &mk4_uri, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Locations: rename, and deleting one leaves its spools without a location.
    let (_, loc) = call(
        &app,
        Method::POST,
        "/locations",
        Some(json!({ "name": "Dry Box 1", "kind": "dry_box" })),
    )
    .await;
    let loc_uri = format!("/locations/{}", loc["id"].as_str().unwrap());
    let (status, loc2) = call(
        &app,
        Method::PUT,
        &loc_uri,
        Some(
            json!({ "name": "Dry Box A", "kind": "dry_box", "description": "  ", "sort_order": 3 }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(loc2["name"], "Dry Box A");
    assert_eq!(loc2["description"], Value::Null);
    assert_eq!(loc2["sort_order"], 3);
    let mut body = new_spool("Blue", "#0000FF", 900.0);
    body["location_id"] = loc["id"].clone();
    let (_, spool) = call(&app, Method::POST, "/spools", Some(body)).await;
    assert_eq!(spool["location_name"], "Dry Box A");
    let (status, _) = call(&app, Method::DELETE, &loc_uri, None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, spool) = call(
        &app,
        Method::GET,
        &format!("/spools/{}", spool["id"].as_str().unwrap()),
        None,
    )
    .await;
    assert_eq!(spool["location_id"], Value::Null);
    let (status, _) = call(
        &app,
        Method::PUT,
        &loc_uri,
        Some(json!({ "name": "Gone", "kind": "other" })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

/// Printers saved as the default at the same moment leave one default.
/// MySQL has no index that keeps it to one, so the saves take turns.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn one_default_printer_when_several_are_saved_at_once() {
    const AT_ONCE: usize = 6;
    let pool = test_db().await;
    let app = app(pool).await;
    let start = Arc::new(tokio::sync::Barrier::new(AT_ONCE));
    let tasks: Vec<_> = (0..AT_ONCE)
        .map(|i| {
            let (app, start) = (app.clone(), start.clone());
            tokio::spawn(async move {
                start.wait().await;
                let body = json!({ "name": format!("Printer {i}"), "is_default": true });
                call(&app, Method::POST, "/printers", Some(body)).await
            })
        })
        .collect();
    for t in tasks {
        let (status, body) = t.await.unwrap();
        assert_eq!(status, StatusCode::CREATED, "{body}");
    }
    let (_, list) = call(&app, Method::GET, "/printers", None).await;
    let list = list.as_array().unwrap();
    assert_eq!(list.len(), AT_ONCE);
    let defaults = list.iter().filter(|p| p["is_default"] == true).count();
    assert_eq!(defaults, 1, "{list:?}");
}

#[tokio::test]
async fn quick_deduct_amounts_are_each_accounts_own() {
    let pool = test_db().await;
    let (alice, _) = as_user(&pool, "alice").await;
    let (bob, _) = as_user(&pool, "bob").await;
    let (_, s) = call(&alice, Method::GET, "/settings", None).await;
    assert_eq!(s["quick_deduct_1_g"], 10.0);
    assert_eq!(s["quick_deduct_2_g"], 50.0);

    let (status, s) = call(
        &alice,
        Method::PUT,
        "/settings",
        Some(json!({
            "low_stock_threshold_g": 200, "default_currency": "USD",
            "quick_deduct_1_g": 2.54, "quick_deduct_2_g": 25
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{s}");
    assert_eq!(s["quick_deduct_1_g"], 2.5);
    assert_eq!(s["quick_deduct_2_g"], 25.0);
    let (_, s) = call(&bob, Method::GET, "/settings", None).await;
    assert_eq!(s["quick_deduct_1_g"], 10.0);

    // An older app that doesn't know them leaves them as they are.
    let (status, s) = call(
        &alice,
        Method::PUT,
        "/settings",
        Some(json!({ "low_stock_threshold_g": 150, "default_currency": "USD" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{s}");
    assert_eq!(s["low_stock_threshold_g"], 150.0);
    assert_eq!(s["quick_deduct_1_g"], 2.5);
    assert_eq!(s["quick_deduct_2_g"], 25.0);

    for bad in [json!(0), json!(-10), json!(5001)] {
        let (status, refused) = call(
            &alice,
            Method::PUT,
            "/settings",
            Some(json!({
                "low_stock_threshold_g": 150, "default_currency": "USD", "quick_deduct_2_g": bad
            })),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}: {refused}");
    }
    let (_, s) = call(&alice, Method::GET, "/settings", None).await;
    assert_eq!(s["quick_deduct_2_g"], 25.0);
}

#[tokio::test]
async fn exports_filaments_for_hueforge() {
    let pool = test_db().await;
    let app = app(pool).await;
    let mut red = new_spool("Red", "#c8102e", 800.0);
    red["filament"]["td_value"] = json!(1.2);
    call(&app, Method::POST, "/spools", Some(red)).await;
    // No TD: left out.
    call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Blue", "#0000FF", 800.0)),
    )
    .await;
    // Used up: still listed, as not owned.
    let mut white = new_spool("White", "#FFFFFF", 0.0);
    white["filament"]["td_value"] = json!(5);
    white["status"] = json!("empty");
    call(&app, Method::POST, "/spools", Some(white)).await;

    let (status, csv) = get_text(&app, "/filaments/hueforge.csv").await;
    assert_eq!(status, StatusCode::OK);
    let lines: Vec<&str> = csv.lines().collect();
    assert_eq!(
        lines[0],
        "Brand,Type,Color,Name,TD,Tags,Secondary_Type,Secondary_Color,Secondary_Strength,Owned,Uuid"
    );
    assert_eq!(lines.len(), 3, "{csv}");
    assert!(
        lines[1].starts_with("Bambu Lab,PETG,#C8102E,Red,1.2,,,,,TRUE,"),
        "{csv}"
    );
    assert!(
        lines[2].starts_with("Bambu Lab,PETG,#FFFFFF,White,5,,,,,FALSE,"),
        "{csv}"
    );

    // A name a spreadsheet would run as a formula is written as text.
    let mut risky = new_spool("=1+1", "#123456", 500.0);
    risky["filament"]["brand_name"] = json!("@brand");
    risky["filament"]["td_value"] = json!(2);
    call(&app, Method::POST, "/spools", Some(risky)).await;
    let (_, csv) = get_text(&app, "/filaments/hueforge.csv").await;
    assert!(
        csv.contains("\n'@brand,PETG,#123456,'=1+1,2,,,,,TRUE,"),
        "{csv}"
    );
}

#[tokio::test]
async fn favorites_and_batch_changes() {
    let pool = test_db().await;
    let app = app(pool).await;
    let mut ids = Vec::new();
    for (c, h) in [
        ("Red", "#FF0000"),
        ("Blue", "#0000FF"),
        ("Green", "#00FF00"),
    ] {
        let (_, s) = call(&app, Method::POST, "/spools", Some(new_spool(c, h, 800.0))).await;
        assert_eq!(s["favorite"], false);
        ids.push(s["id"].as_str().unwrap().to_string());
    }

    // Star one, and only it shows with the favorites filter.
    let (status, s) = call(
        &app,
        Method::PUT,
        &format!("/spools/{}/favorite", ids[0]),
        Some(json!({ "favorite": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(s["favorite"], true);
    let (_, list) = call(&app, Method::GET, "/spools?favorite=true", None).await;
    assert_eq!(list.as_array().unwrap().len(), 1);
    assert_eq!(list[0]["color_name"], "Red");

    // Move two into a dry box, star them, and open them.
    let (_, boxes) = call(
        &app,
        Method::POST,
        "/locations/batch",
        Some(json!({ "name": "Box", "kind": "dry_box", "count": 1 })),
    )
    .await;
    let dry_box = boxes[0]["id"].clone();
    let two = json!([ids[1], ids[2]]);
    let (status, r) = call(
        &app,
        Method::POST,
        "/spools/batch",
        Some(json!({ "ids": two, "action": "move", "location_id": dry_box })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{r}");
    assert_eq!(r["changed"], 2);
    let (_, r) = call(
        &app,
        Method::POST,
        "/spools/batch",
        Some(json!({ "ids": two, "action": "favorite", "favorite": true })),
    )
    .await;
    assert_eq!(r["changed"], 2);
    let (_, r) = call(
        &app,
        Method::POST,
        "/spools/batch",
        Some(json!({ "ids": two, "action": "status", "status": "active" })),
    )
    .await;
    assert_eq!(r["changed"], 2);
    let (_, list) = call(
        &app,
        Method::GET,
        &format!("/spools?location_id={}", dry_box.as_str().unwrap()),
        None,
    )
    .await;
    let list = list.as_array().unwrap();
    assert_eq!(list.len(), 2);
    assert!(
        list.iter()
            .all(|s| s["status"] == "active" && s["favorite"] == true)
    );
    let (_, act) = call(&app, Method::GET, "/activity", None).await;
    assert!(
        act.to_string().contains("Box"),
        "moves are in the activity feed"
    );

    // Off the shelf again, and delete them; a spool that isn't there is named.
    let (_, r) = call(
        &app,
        Method::POST,
        "/spools/batch",
        Some(json!({ "ids": two, "action": "move", "location_id": null })),
    )
    .await;
    assert_eq!(r["changed"], 2);
    let gone = "00000000-0000-0000-0000-000000000001";
    let (_, r) = call(
        &app,
        Method::POST,
        "/spools/batch",
        Some(json!({ "ids": [ids[1], ids[2], gone], "action": "delete" })),
    )
    .await;
    assert_eq!(r["changed"], 2);
    assert_eq!(r["failed"][0]["id"], gone);
    assert_eq!(r["failed"][0]["error"], "spool not found");
    let (_, list) = call(&app, Method::GET, "/spools", None).await;
    assert_eq!(list.as_array().unwrap().len(), 1);

    let (status, _) = call(
        &app,
        Method::POST,
        "/spools/batch",
        Some(json!({ "ids": [], "action": "delete" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn a_move_swaps_or_moves_out_the_spool_that_is_there() {
    let pool = test_db().await;
    let app = app(pool).await;
    let mut locs = Vec::new();
    for (name, kind, capacity) in [
        ("AMS 1", "ams_slot", json!(1)),
        ("Shelf", "shelf", json!(null)),
        ("Dry box", "dry_box", json!(null)),
    ] {
        let (status, l) = call(
            &app,
            Method::POST,
            "/locations",
            Some(json!({ "name": name, "kind": kind, "capacity": capacity })),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{l}");
        locs.push(l["id"].as_str().unwrap().to_string());
    }
    let (ams, shelf, box_) = (locs[0].clone(), locs[1].clone(), locs[2].clone());
    let add = |color: &'static str, at: Option<String>| {
        let app = app.clone();
        async move {
            let mut body = new_spool(color, "#123456", 500.0);
            body["location_id"] = json!(at);
            let (status, s) = call(&app, Method::POST, "/spools", Some(body)).await;
            assert_eq!(status, StatusCode::CREATED, "{s}");
            s["id"].as_str().unwrap().to_string()
        }
    };
    let red = add("Red", Some(ams.clone())).await;
    let blue = add("Blue", Some(shelf.clone())).await;
    let loose = add("Green", None).await;
    let at = |id: String| {
        let app = app.clone();
        async move {
            call(&app, Method::GET, &format!("/spools/{id}"), None)
                .await
                .1["location_id"]
                .clone()
        }
    };

    // A swap: Blue takes the slot, and Red goes to the shelf Blue came from.
    let (status, moved) = call(
        &app,
        Method::POST,
        &format!("/spools/{blue}/move"),
        Some(json!({ "location_id": ams, "occupants": "swap" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{moved}");
    assert_eq!(moved["spool"]["location_id"], ams.as_str());
    assert_eq!(moved["moved_out"].as_array().unwrap().len(), 1);
    assert_eq!(moved["moved_out"][0]["id"], red.as_str());
    assert_eq!(moved["moved_out"][0]["location_id"], shelf.as_str());
    assert_eq!(at(red.clone()).await, shelf.as_str());
    let (_, locations) = call(&app, Method::GET, "/locations", None).await;
    let slot = locations
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["id"] == ams.as_str())
        .unwrap();
    assert_eq!(slot["spools_here"], 1);
    // Both moves are in the activity feed.
    let (_, feed) = call(&app, Method::GET, "/activity", None).await;
    let moves = feed
        .as_array()
        .unwrap()
        .iter()
        .filter(|a| a["action"] == "moved")
        .count();
    assert_eq!(moves, 2, "{feed}");

    // A spool from no location swaps too: the one there ends up in none.
    let (status, moved) = call(
        &app,
        Method::POST,
        &format!("/spools/{loose}/move"),
        Some(json!({ "location_id": ams, "occupants": "swap" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{moved}");
    assert_eq!(moved["moved_out"][0]["id"], blue.as_str());
    assert!(moved["moved_out"][0]["location_id"].is_null());
    assert_eq!(at(loose.clone()).await, ams.as_str());

    // "Move that one out to...": Red takes the slot, Green goes in the dry box.
    let (status, moved) = call(
        &app,
        Method::POST,
        &format!("/spools/{red}/move"),
        Some(json!({ "location_id": ams, "occupants": "move", "occupants_to": box_ })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{moved}");
    assert_eq!(moved["moved_out"][0]["id"], loose.as_str());
    assert_eq!(at(loose.clone()).await, box_.as_str());
    assert_eq!(at(red.clone()).await, ams.as_str());

    // All or nothing: a place the other spool can't go stops both.
    let nowhere = uuid::Uuid::new_v4().to_string();
    let (status, refused) = call(
        &app,
        Method::POST,
        &format!("/spools/{loose}/move"),
        Some(json!({ "location_id": ams, "occupants": "move", "occupants_to": nowhere })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{refused}");
    // Moving it "out" to the slot itself makes no room.
    let (status, refused) = call(
        &app,
        Method::POST,
        &format!("/spools/{loose}/move"),
        Some(json!({ "location_id": ams, "occupants": "move", "occupants_to": ams })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{refused}");
    assert_eq!(at(loose.clone()).await, box_.as_str());
    assert_eq!(at(red.clone()).await, ams.as_str());

    // Left to themselves, the ones there stay (as a plain move always did),
    // and a used-up spool is never in the way.
    let (status, moved) = call(
        &app,
        Method::POST,
        &format!("/spools/{blue}/move"),
        Some(json!({ "location_id": ams })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{moved}");
    assert_eq!(moved["moved_out"].as_array().unwrap().len(), 0);
    assert_eq!(at(red.clone()).await, ams.as_str());
    call(
        &app,
        Method::POST,
        &format!("/spools/{red}/weight"),
        Some(json!({ "kind": "correction", "delta_g": -500 })),
    )
    .await;
    call(
        &app,
        Method::POST,
        &format!("/spools/{blue}/move"),
        Some(json!({ "location_id": shelf })),
    )
    .await;
    let (status, moved) = call(
        &app,
        Method::POST,
        &format!("/spools/{loose}/move"),
        Some(json!({ "location_id": ams, "occupants": "swap" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{moved}");
    assert_eq!(moved["moved_out"].as_array().unwrap().len(), 0);
    assert_eq!(at(red).await, ams.as_str());

    // Out of every location, and a spool that isn't there.
    let (status, moved) = call(
        &app,
        Method::POST,
        &format!("/spools/{loose}/move"),
        Some(json!({ "location_id": null })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{moved}");
    assert!(moved["spool"]["location_id"].is_null());
    let (status, _) = call(
        &app,
        Method::POST,
        &format!("/spools/{nowhere}/move"),
        Some(json!({ "location_id": ams })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_swap_stays_inside_what_is_shared() {
    let pool = test_db().await;
    let (alice, _) = as_user(&pool, "alice").await;
    let (bob, _) = as_user(&pool, "bob").await;
    let mut locs = Vec::new();
    for name in ["Slot", "Shelf", "Private"] {
        let (_, l) = call(
            &alice,
            Method::POST,
            "/locations",
            Some(json!({ "name": name, "kind": "shelf", "capacity": 1 })),
        )
        .await;
        locs.push(l["id"].as_str().unwrap().to_string());
    }
    let mut ids = Vec::new();
    for (color, loc) in [("Red", &locs[0]), ("Blue", &locs[1])] {
        let mut body = new_spool(color, "#123456", 500.0);
        body["location_id"] = json!(loc);
        let (_, s) = call(&alice, Method::POST, "/spools", Some(body)).await;
        ids.push(s["id"].as_str().unwrap().to_string());
    }
    let share = |loc: String, access: &'static str| {
        let alice = alice.clone();
        async move {
            call(
                &alice,
                Method::PUT,
                &format!("/locations/{loc}/shares"),
                Some(json!({ "username": "bob", "access": access })),
            )
            .await
        }
    };
    share(locs[0].clone(), "edit").await;
    share(locs[1].clone(), "view").await;
    let swap = json!({ "location_id": locs[0], "occupants": "swap" });
    let uri = format!("/spools/{}/move", ids[1]);

    // Blue is only Bob's to look at: he can't move it at all.
    let (status, _) = call(&bob, Method::POST, &uri, Some(swap.clone())).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    // With both shared to edit he can swap them, but not push the one
    // there out to a place of Alice's he can't put spools in, or to none.
    share(locs[1].clone(), "edit").await;
    for to in [json!(locs[2]), json!(null)] {
        let (status, refused) = call(
            &bob,
            Method::POST,
            &uri,
            Some(json!({ "location_id": locs[0], "occupants": "move", "occupants_to": to })),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{refused}");
    }
    let (_, red) = call(&alice, Method::GET, &format!("/spools/{}", ids[0]), None).await;
    assert_eq!(red["location_id"], locs[0].as_str());
    let (status, moved) = call(&bob, Method::POST, &uri, Some(swap)).await;
    assert_eq!(status, StatusCode::OK, "{moved}");
    assert_eq!(moved["spool"]["location_id"], locs[0].as_str());
    assert_eq!(moved["moved_out"][0]["location_id"], locs[1].as_str());
}

#[tokio::test]
async fn reads_an_order_email() {
    let pool = test_db().await;
    let app = app(pool).await;
    let (status, body) = call(
        &app,
        Method::POST,
        "/orders/parse",
        Some(json!({ "text": "Your order\nSUNLU PLA+ 1.75mm 1kg White\nQty: 3\n$18.99\nTotal: $56.97" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let items = body["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["brand_name"], "SUNLU");
    assert_eq!(items[0]["material_code"], "PLA+");
    assert_eq!(items[0]["color_name"], "White");
    assert_eq!(items[0]["quantity"], 3);
    assert_eq!(items[0]["unit_price"], 18.99);
    let (status, _) = call(
        &app,
        Method::POST,
        "/orders/parse",
        Some(json!({ "text": "x".repeat(300_000) })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn scans_barcodes() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "alice").await;
    let (bob, _) = as_user(&pool, "bob").await;
    let mut body = new_spool("Red", "#ff0000", 900.0);
    body["label_code"] = json!("RC-0042");
    let (_, red) = call(&app, Method::POST, "/spools", Some(body)).await;
    let red_id = red["id"].as_str().unwrap().to_string();
    let fid = red["filament_id"].as_str().unwrap().to_string();

    // A spool's label code finds the spool.
    let (status, scan) = call(&app, Method::GET, "/barcodes/rc-0042", None).await;
    assert_eq!(status, StatusCode::OK, "{scan}");
    assert_eq!(scan["spool_id"], red_id.as_str());
    assert_eq!(scan["filament"], Value::Null);

    // An unknown UPC: nothing yet. Link it to the filament.
    let (_, scan) = call(&app, Method::GET, "/barcodes/012345678905", None).await;
    assert_eq!(scan["code"], "0012345678905");
    assert_eq!(scan["spool_id"], Value::Null);
    assert_eq!(scan["filament"], Value::Null);
    let (status, scan) = call(
        &app,
        Method::PUT,
        "/barcodes/012345678905",
        Some(json!({ "filament_id": fid })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{scan}");
    assert_eq!(scan["filament"]["color_name"], "Red");
    assert_eq!(scan["spools"][0]["id"], red_id.as_str());
    // The same code read as an EAN-13 finds it too.
    let (_, scan) = call(&app, Method::GET, "/barcodes/0012345678905", None).await;
    assert_eq!(scan["filament"]["id"], fid.as_str());
    let (_, codes) = call(
        &app,
        Method::GET,
        &format!("/filaments/{fid}/barcodes"),
        None,
    )
    .await;
    assert_eq!(codes, json!(["0012345678905"]));

    // Codes are each account's own; someone else's filament can't be linked.
    let (_, theirs) = call(&bob, Method::GET, "/barcodes/012345678905", None).await;
    assert_eq!(theirs["filament"], Value::Null);
    let (status, _) = call(
        &bob,
        Method::PUT,
        "/barcodes/999",
        Some(json!({ "filament_id": fid })),
    )
    .await;
    assert!(status.is_client_error(), "{status}");
    let (status, _) = call(&app, Method::GET, "/barcodes/has%20space", None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // Unlinked, it's unknown again.
    let (status, _) = call(&app, Method::DELETE, "/barcodes/012345678905", None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, scan) = call(&app, Method::GET, "/barcodes/012345678905", None).await;
    assert_eq!(scan["filament"], Value::Null);
    let (status, _) = call(&app, Method::DELETE, "/barcodes/012345678905", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn adds_many_locations_at_once() {
    let pool = test_db().await;
    let app = app(pool).await;
    let (_, shelf) = call(
        &app,
        Method::POST,
        "/locations",
        Some(json!({ "name": "Rack", "kind": "shelf" })),
    )
    .await;
    // One already taken is skipped, not duplicated.
    call(
        &app,
        Method::POST,
        "/locations",
        Some(json!({ "name": "dry box 3", "kind": "dry_box" })),
    )
    .await;
    let (status, made) = call(
        &app,
        Method::POST,
        "/locations/batch",
        Some(json!({
            "name": " Dry box ", "kind": "dry_box", "count": 12, "sort_order": 5,
            "parent_id": shelf["id"], "capacity": 4
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{made}");
    let made = made.as_array().unwrap();
    assert_eq!(made.len(), 11);
    assert_eq!(made[0]["name"], "Dry box 1");
    assert_eq!(made[2]["name"], "Dry box 4");
    assert_eq!(made[10]["name"], "Dry box 12");
    assert!(
        made.iter()
            .all(|l| l["parent_id"] == shelf["id"] && l["capacity"] == 4 && l["kind"] == "dry_box")
    );
    assert_eq!(made[0]["sort_order"], 5);
    assert_eq!(made[10]["sort_order"], 16);

    // More later, from a starting number.
    let (status, more) = call(
        &app,
        Method::POST,
        "/locations/batch",
        Some(json!({ "name": "Dry box", "kind": "dry_box", "count": 2, "start": 13 })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(more[1]["name"], "Dry box 14");
    let (_, all) = call(&app, Method::GET, "/locations", None).await;
    assert_eq!(all.as_array().unwrap().len(), 15);

    // All taken, too many, or no name.
    for (body, want) in [
        (
            json!({ "name": "Dry box", "count": 3 }),
            StatusCode::CONFLICT,
        ),
        (
            json!({ "name": "Bin", "count": 101 }),
            StatusCode::BAD_REQUEST,
        ),
        (
            json!({ "name": "Bin", "count": 0 }),
            StatusCode::BAD_REQUEST,
        ),
        (json!({ "name": " ", "count": 3 }), StatusCode::BAD_REQUEST),
    ] {
        let (status, _) = call(&app, Method::POST, "/locations/batch", Some(body)).await;
        assert_eq!(status, want);
    }
    let (_, all) = call(&app, Method::GET, "/locations", None).await;
    assert_eq!(all.as_array().unwrap().len(), 15);
}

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
async fn acquisition_and_discount() {
    let pool = test_db().await;
    let app = app(pool).await;

    // Defaults: bought, no discount.
    let (_, plain) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Red", "#FF0000", 1000.0)),
    )
    .await;
    assert_eq!(plain["acquisition"], "bought");
    assert_eq!(plain["discounted"], false);
    assert!(plain["discount_note"].is_null());

    // A discounted purchase keeps its note; a gift can have no price.
    let mut body = new_spool("Blue", "#0000FF", 1000.0);
    body["discounted"] = json!(true);
    body["discount_note"] = json!("  Black Friday, 30% off  ");
    body["vendor"] = json!("Micro Center");
    body["purchase_date"] = json!("2026-11-27");
    let (status, s) = call(&app, Method::POST, "/spools", Some(body)).await;
    assert_eq!(status, StatusCode::CREATED, "{s}");
    assert_eq!(s["discount_note"], "Black Friday, 30% off");
    assert_eq!(s["vendor"], "Micro Center");
    assert_eq!(s["purchase_date"], "2026-11-27");

    let id = s["id"].as_str().unwrap();
    let edit = json!({
        "filament_id": s["filament_id"], "status": "sealed", "initial_weight_g": 1000,
        "currency": "USD", "acquisition": "gift", "vendor": "Sam",
        "discounted": false, "discount_note": "ignored without a discount"
    });
    let (status, g) = call(&app, Method::PUT, &format!("/spools/{id}"), Some(edit)).await;
    assert_eq!(status, StatusCode::OK, "{g}");
    assert_eq!(g["acquisition"], "gift");
    assert!(g["purchase_price"].is_null());
    assert_eq!(g["discounted"], false);
    assert!(g["discount_note"].is_null());
    assert_eq!(g["is_refill"], false);

    // A refill, then edited back to a spool.
    assert_eq!(plain["is_refill"], false);
    let mut body = new_spool("Green", "#00FF00", 1000.0);
    body["is_refill"] = json!(true);
    let (status, r) = call(&app, Method::POST, "/spools", Some(body)).await;
    assert_eq!(status, StatusCode::CREATED, "{r}");
    assert_eq!(r["is_refill"], true);
    let rid = r["id"].as_str().unwrap();
    let (_, r) = call(&app, Method::GET, &format!("/spools/{rid}"), None).await;
    assert_eq!(r["is_refill"], true);
    let edit = json!({
        "filament_id": r["filament_id"], "status": "sealed", "initial_weight_g": 1000,
        "currency": "USD", "is_refill": false
    });
    let (status, r) = call(&app, Method::PUT, &format!("/spools/{rid}"), Some(edit)).await;
    assert_eq!(status, StatusCode::OK, "{r}");
    assert_eq!(r["is_refill"], false);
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
async fn equipment_and_accessories() {
    let pool = test_db().await;
    let app = app(pool).await;
    let (_, x1) = call(
        &app,
        Method::POST,
        "/printers",
        Some(json!({ "name": "X1C", "is_default": true })),
    )
    .await;
    let (_, mk4) = call(
        &app,
        Method::POST,
        "/printers",
        Some(json!({ "name": "MK4" })),
    )
    .await;
    let x1_id = x1["id"].as_str().unwrap().to_string();

    let (status, nozzle) = call(
        &app,
        Method::POST,
        "/equipment",
        Some(json!({
            "category": "equipment", "kind": "Nozzle", "name": " Hardened steel 0.4 ",
            "brand_name": "bambu lab", "printer_id": x1_id, "quantity": 2,
            "acquired_on": "2026-11-01", "acquired_from": "store.bambulab.com", "price": 29.99,
            "discounted": true, "discount_note": "Bundle"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{nozzle}");
    assert_eq!(nozzle["name"], "Hardened steel 0.4");
    assert_eq!(nozzle["brand_name"], "bambu lab");
    assert_eq!(nozzle["printer_name"], "X1C");
    assert_eq!(nozzle["quantity"], 2);
    assert_eq!(nozzle["currency"], "USD");
    assert_eq!(nozzle["acquisition"], "bought");
    assert_eq!(nozzle["discount_note"], "Bundle");

    // The brand is shared with filaments, matched without case.
    let (_, spool) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Red", "#FF0000", 1000.0)),
    )
    .await;
    assert_eq!(spool["brand_id"], nozzle["brand_id"]);

    let (_, plate) = call(
        &app,
        Method::POST,
        "/equipment",
        Some(
            json!({ "category": "accessory", "kind": "Build plate", "name": "Textured PEI",
                     "brand_name": "Prusa", "printer_id": mk4["id"], "acquisition": "gift" }),
        ),
    )
    .await;
    assert_eq!(plate["acquisition"], "gift");
    let (_, tool) = call(
        &app,
        Method::POST,
        "/equipment",
        Some(json!({ "category": "accessory", "kind": "Tool", "name": "Flush cutters" })),
    )
    .await;
    assert!(tool["brand_id"].is_null());
    assert!(tool["printer_id"].is_null());

    async fn names(app: &Router, uri: &str) -> Vec<String> {
        let (status, v) = call(app, Method::GET, uri, None).await;
        assert_eq!(status, StatusCode::OK, "{uri}: {v}");
        v.as_array()
            .unwrap()
            .iter()
            .map(|e| e["name"].as_str().unwrap().to_string())
            .collect()
    }
    assert_eq!(names(&app, "/equipment").await.len(), 3);
    assert_eq!(
        names(&app, "/equipment?category=accessory").await,
        ["Textured PEI", "Flush cutters"]
    );
    let brand = nozzle["brand_id"].as_str().unwrap();
    assert_eq!(
        names(&app, &format!("/equipment?brand_id={brand}")).await,
        ["Hardened steel 0.4"]
    );
    assert_eq!(
        names(&app, &format!("/equipment?printer={x1_id}")).await,
        ["Hardened steel 0.4"]
    );
    assert_eq!(
        names(&app, "/equipment?printer=none").await,
        ["Flush cutters"]
    );
    assert_eq!(names(&app, "/equipment?q=pei").await, ["Textured PEI"]);
    let (status, _) = call(&app, Method::GET, "/equipment?printer=x1", None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // Edit: retire the nozzle and clear its discount. Retired items are hidden by default.
    let id = nozzle["id"].as_str().unwrap();
    let (status, edited) = call(
        &app,
        Method::PUT,
        &format!("/equipment/{id}"),
        Some(
            json!({ "category": "equipment", "kind": "Nozzle", "name": "Hardened steel 0.4",
                     "brand_name": "Bambu Lab", "printer_id": x1_id, "retired": true,
                     "discount_note": "dropped" }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{edited}");
    assert_eq!(edited["retired"], true);
    assert_eq!(edited["quantity"], 1);
    assert!(edited["discount_note"].is_null());
    assert_eq!(names(&app, "/equipment").await.len(), 2);
    assert_eq!(
        names(&app, "/equipment?include_retired=true").await.len(),
        3
    );
    let (status, _) = call(&app, Method::GET, &format!("/equipment/{id}"), None).await;
    assert_eq!(status, StatusCode::OK);

    // Errors.
    let (status, _) = call(
        &app,
        Method::POST,
        "/equipment",
        Some(json!({ "category": "accessory", "name": "  " })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = call(
        &app,
        Method::POST,
        "/equipment",
        Some(json!({ "category": "accessory", "name": "Spare", "quantity": -1 })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let missing = "/equipment/0193b0c4-8a7e-7c1e-9d2f-5b1a2c3d4e5f";
    let (status, _) = call(
        &app,
        Method::PUT,
        missing,
        Some(json!({ "category": "accessory", "name": "Ghost" })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Deleting a printer unlinks its items; deleting an item works once.
    call(
        &app,
        Method::DELETE,
        &format!("/printers/{}", mk4["id"].as_str().unwrap()),
        None,
    )
    .await;
    let (_, p) = call(
        &app,
        Method::GET,
        &format!("/equipment/{}", plate["id"].as_str().unwrap()),
        None,
    )
    .await;
    assert!(p["printer_id"].is_null());
    let (status, _) = call(&app, Method::DELETE, &format!("/equipment/{id}"), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = call(&app, Method::DELETE, &format!("/equipment/{id}"), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn nozzles_plates_and_what_is_on_the_printer() {
    let pool = test_db().await;
    let app = app(pool).await;
    let (_, x1) = call(
        &app,
        Method::POST,
        "/printers",
        Some(json!({ "name": "X1C" })),
    )
    .await;
    let x1_id = x1["id"].as_str().unwrap().to_string();

    // A nozzle with its diameter, on the printer now.
    let (status, nozzle) = call(
        &app,
        Method::POST,
        "/equipment",
        Some(json!({
            "category": "equipment", "kind": "Nozzle", "name": "Hardened steel",
            "printer_id": x1_id, "nozzle_diameter_mm": 0.6, "installed": true
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{nozzle}");
    assert_eq!(nozzle["nozzle_diameter_mm"], 0.6);
    assert_eq!(nozzle["installed"], true);
    assert!(nozzle["plate_surface"].is_null());

    // A plate with its surface, a spare for the printer; older apps that
    // send neither field still save.
    let (status, plate) = call(
        &app,
        Method::POST,
        "/equipment",
        Some(json!({
            "category": "accessory", "kind": "Build plate", "name": "Cool plate",
            "printer_id": x1_id, "plate_surface": "  Textured PEI  "
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{plate}");
    assert_eq!(plate["plate_surface"], "Textured PEI");
    assert_eq!(plate["installed"], false);
    assert!(plate["nozzle_diameter_mm"].is_null());

    // Nothing is "on" no printer; a diameter is a real one.
    let (status, loose) = call(
        &app,
        Method::POST,
        "/equipment",
        Some(json!({ "category": "accessory", "name": "Scraper", "installed": true })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{loose}");
    assert_eq!(loose["installed"], false);
    for bad in [0.0, -0.4, 25.0] {
        let (status, _) = call(
            &app,
            Method::POST,
            "/equipment",
            Some(json!({ "category": "equipment", "name": "Odd", "nozzle_diameter_mm": bad })),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}");
    }

    // Editing keeps them, and can take them off.
    let uri = format!("/equipment/{}", nozzle["id"].as_str().unwrap());
    let (status, saved) = call(
        &app,
        Method::PUT,
        &uri,
        Some(json!({
            "category": "equipment", "kind": "Nozzle", "name": "Hardened steel",
            "printer_id": x1_id, "nozzle_diameter_mm": 0.4, "installed": false
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["nozzle_diameter_mm"], 0.4);
    assert_eq!(saved["installed"], false);
    let (_, list) = call(&app, Method::GET, "/equipment", None).await;
    assert_eq!(list.as_array().unwrap().len(), 3);
}

/// A `multipart/form-data` upload: text fields, then an optional file.
async fn upload(
    app: &Router,
    fields: &[(&str, &str)],
    file: Option<(&str, &[u8])>,
) -> (StatusCode, Value) {
    const B: &str = "rollcall-test-boundary";
    let mut body = Vec::new();
    for (name, value) in fields {
        body.extend_from_slice(
            format!("--{B}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n")
                .as_bytes(),
        );
    }
    if let Some((file_name, bytes)) = file {
        body.extend_from_slice(
            format!(
                "--{B}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{file_name}\"\r\nContent-Type: application/octet-stream\r\n\r\n"
            )
            .as_bytes(),
        );
        body.extend_from_slice(bytes);
        body.extend_from_slice(b"\r\n");
    }
    body.extend_from_slice(format!("--{B}--\r\n").as_bytes());
    let req = Request::builder()
        .method(Method::POST)
        .uri("/photos")
        .header("content-type", format!("multipart/form-data; boundary={B}"))
        .body(Body::from(body))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

#[tokio::test]
async fn photos() {
    let pool = test_db().await;
    let dir = test_upload_dir();
    let app = signed_in(AppState {
        pool: pool.clone(),
        scraper: Arc::new(ScraperService::new(&ScraperConfig::default(), None).unwrap()),
        uploads: Arc::new(dir.clone()),
        backups: Arc::new(test_upload_dir()),
        library: Arc::new(test_upload_dir().join("library")),
        catalog: test_catalog(),
        events: Default::default(),
        printers: rollcall::connect::Connections::new(pool.clone(), Default::default()),
        notify: rollcall::notify::Notifier::new(pool.clone(), Some("http://rollcall.test".into())),
    })
    .await;
    let files = || std::fs::read_dir(&dir).unwrap().count();
    let png: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR fake png body";
    let jpg: &[u8] = b"\xFF\xD8\xFF\xE0\0\x10JFIF fake jpeg body";

    let (_, spool) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Red", "#ff0000", 900.0)),
    )
    .await;
    let spool_id = spool["id"].as_str().unwrap().to_string();
    let filament_id = spool["filament_id"].as_str().unwrap().to_string();
    let (_, item) = call(
        &app,
        Method::POST,
        "/equipment",
        Some(json!({ "category": "accessory", "name": "Textured PEI plate" })),
    )
    .await;
    let item_id = item["id"].as_str().unwrap().to_string();

    // One photo for each kind of owner.
    let (status, p1) = upload(
        &app,
        &[("spool_id", &spool_id), ("caption", " On the shelf ")],
        Some(("IMG_1.png", png)),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{p1}");
    assert_eq!(p1["content_type"], "image/png");
    assert_eq!(p1["caption"], "On the shelf");
    assert_eq!(p1["original_name"], "IMG_1.png");
    assert_eq!(p1["size_bytes"], png.len());
    let p1_id = p1["id"].as_str().unwrap().to_string();
    assert_eq!(p1["url"], format!("/api/photos/{p1_id}/file"));
    let (status, p2) = upload(
        &app,
        &[("filament_id", &filament_id)],
        Some(("swatch.jpg", jpg)),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{p2}");
    assert_eq!(p2["content_type"], "image/jpeg");
    let (status, p3) = upload(
        &app,
        &[("equipment_id", &item_id)],
        Some(("plate.jpg", jpg)),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{p3}");
    assert_eq!(files(), 3);

    // The type comes from the bytes, not the name.
    let (status, _) = upload(
        &app,
        &[("spool_id", &spool_id)],
        Some(("evil.png", b"<svg onload=alert(1)>")),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = upload(&app, &[("spool_id", &spool_id)], None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = upload(&app, &[], Some(("a.png", png))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = upload(
        &app,
        &[("spool_id", &spool_id), ("equipment_id", &item_id)],
        Some(("a.png", png)),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = upload(&app, &[("spool_id", "not-an-id")], Some(("a.png", png))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let missing = uuid::Uuid::now_v7().to_string();
    let (status, _) = upload(&app, &[("equipment_id", &missing)], Some(("a.png", png))).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(files(), 3, "rejected uploads leave no files");

    // Listing needs exactly one owner.
    let (status, list) = call(
        &app,
        Method::GET,
        &format!("/photos?spool_id={spool_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(list.as_array().unwrap().len(), 1);
    assert_eq!(list[0]["id"], p1_id.as_str());
    let (_, list) = call(
        &app,
        Method::GET,
        &format!("/photos?filament_id={filament_id}"),
        None,
    )
    .await;
    assert_eq!(list.as_array().unwrap().len(), 1);
    let (status, _) = call(&app, Method::GET, "/photos", None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // The file itself, with headers that keep it an image.
    let req = Request::builder()
        .uri(format!("/photos/{p1_id}/file"))
        .body(Body::empty())
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let h = resp.headers();
    assert_eq!(h["content-type"], "image/png");
    assert_eq!(h["x-content-type-options"], "nosniff");
    // A photo never changes, so it keeps its own caching, unlike the API's JSON.
    assert_eq!(h["cache-control"], "private, max-age=31536000, immutable");
    assert!(
        h["content-security-policy"]
            .to_str()
            .unwrap()
            .contains("sandbox")
    );
    let body = resp.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(&body[..], png);

    // Captions can be changed and cleared.
    let (status, p) = call(
        &app,
        Method::PATCH,
        &format!("/photos/{p1_id}"),
        Some(json!({ "caption": "Opened" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(p["caption"], "Opened");
    let (_, p) = call(
        &app,
        Method::PATCH,
        &format!("/photos/{p1_id}"),
        Some(json!({ "caption": "  " })),
    )
    .await;
    assert_eq!(p["caption"], Value::Null);

    // Deleting a photo removes its file.
    let (status, _) = call(&app, Method::DELETE, &format!("/photos/{p1_id}"), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(files(), 2);
    let (status, _) = call(&app, Method::GET, &format!("/photos/{p1_id}"), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // The first photo is the equipment card's picture.
    let (_, e) = call(&app, Method::GET, &format!("/equipment/{item_id}"), None).await;
    assert_eq!(e["photo_url"], p3["url"]);

    // Deleting equipment takes its photos and their files with it.
    let (status, _) = call(&app, Method::DELETE, &format!("/equipment/{item_id}"), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(files(), 1);
    let (status, _) = call(
        &app,
        Method::GET,
        &format!("/photos?equipment_id={item_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // The startup sweep removes stray files the app wrote, and nothing else.
    std::fs::write(dir.join(format!("{}.png", uuid::Uuid::now_v7())), png).unwrap();
    std::fs::write(dir.join("keep-me.txt"), b"not ours").unwrap();
    let removed = rollcall::repo::photos::remove_orphan_files(&pool, &dir)
        .await
        .unwrap();
    assert_eq!(removed, 1);
    assert!(dir.join("keep-me.txt").exists());
    assert_eq!(files(), 2);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// The admin can cap the room each account's photos and uploaded model
/// files take. With no cap, the default, nothing is refused.
#[tokio::test]
async fn storage_quota() {
    const MB: usize = 1024 * 1024;
    let pool = test_db().await;
    let mut st = state(pool.clone());
    let uploads = test_upload_dir();
    st.uploads = Arc::new(uploads.clone());
    let app = signed_in(st.clone()).await;
    let (bob, _) = as_user_in(st, "bob").await;
    let on_disk = || {
        let count = |dir: std::path::PathBuf| std::fs::read_dir(dir).map_or(0, |d| d.count());
        count(uploads.clone()) + count(uploads.join("models"))
    };
    let big_png = |bytes: usize| {
        let mut png = PNG.to_vec();
        png.resize(bytes, 0);
        png
    };
    let stl = |bytes: usize| {
        let mut stl = b"solid part\n".to_vec();
        stl.resize(bytes, b' ');
        stl
    };
    let (_, spool) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Red", "#ff0000", 900.0)),
    )
    .await;
    let spool_id = spool["id"].as_str().unwrap().to_string();

    // No limit to begin with.
    let (status, usage) = call(&app, Method::GET, "/storage", None).await;
    assert_eq!(status, StatusCode::OK, "{usage}");
    assert_eq!(usage, json!({ "used_bytes": 0, "quota_bytes": null }));
    let (_, settings) = call(&app, Method::GET, "/admin/settings", None).await;
    assert_eq!(settings["storage_quota_mb"], Value::Null, "{settings}");
    let (status, photo) = upload(
        &app,
        &[("spool_id", &spool_id)],
        Some(("a.png", &big_png(MB / 4))),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{photo}");

    // Only an admin sets it, to a megabyte or more.
    let one = json!({ "storage_quota_mb": 1 });
    let (status, _) = call(&bob, Method::PUT, "/admin/settings", Some(one.clone())).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    for bad in [json!(0), json!(-5), json!(2_000_000)] {
        let (status, body) = call(
            &app,
            Method::PUT,
            "/admin/settings",
            Some(json!({ "storage_quota_mb": bad })),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}: {body}");
    }
    let (status, settings) = call(&app, Method::PUT, "/admin/settings", Some(one)).await;
    assert_eq!(status, StatusCode::OK, "{settings}");
    assert_eq!(settings["storage_quota_mb"], 1);
    // Saving another setting leaves it alone.
    let (_, settings) = call(
        &app,
        Method::PUT,
        "/admin/settings",
        Some(json!({ "registration_enabled": true })),
    )
    .await;
    assert_eq!(settings["storage_quota_mb"], 1, "{settings}");
    let (_, usage) = call(&app, Method::GET, "/storage", None).await;
    assert_eq!(usage, json!({ "used_bytes": MB / 4, "quota_bytes": MB }));

    // What fits is taken; what doesn't is refused in words, and nothing of
    // it stays on disk: a model file, a ZIP that unpacks to too much, a photo.
    let (status, model) = post_files(&app, "/models", &[], &[("Part.stl", &stl(MB / 2))]).await;
    assert_eq!(status, StatusCode::CREATED, "{model}");
    let model_id = model["id"].as_str().unwrap().to_string();
    let (_, usage) = call(&app, Method::GET, "/storage", None).await;
    assert_eq!(usage["used_bytes"], MB / 4 + MB / 2);
    let kept = on_disk();
    let (status, refused) = post_files(&app, "/models", &[], &[("More.stl", &stl(MB / 2))]).await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE, "{refused}");
    assert_eq!(refused["error"]["code"], "payload_too_large");
    assert!(
        refused["error"]["message"]
            .as_str()
            .unwrap()
            .contains("storage"),
        "{refused}"
    );
    let packed = zip_of(&[("a.stl", &stl(MB / 2)), ("b.stl", &stl(MB / 8))]);
    assert!(packed.len() < MB / 8);
    let (status, refused) = post_files(&app, "/models", &[], &[("Parts.zip", &packed)]).await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE, "{refused}");
    let files_uri = format!("/models/{model_id}/files");
    let (status, refused) = post_files(&app, &files_uri, &[], &[("More.stl", &stl(MB / 2))]).await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE, "{refused}");
    let (status, refused) = upload(
        &app,
        &[("spool_id", &spool_id)],
        Some(("b.png", &big_png(MB / 2))),
    )
    .await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE, "{refused}");
    assert_eq!(on_disk(), kept);
    let (_, usage) = call(&app, Method::GET, "/storage", None).await;
    assert_eq!(usage["used_bytes"], MB / 4 + MB / 2);
    // Something small still fits in what is left.
    let (status, small) = post_files(&app, &files_uri, &[], &[("Clip.stl", &stl(MB / 8))]).await;
    assert_eq!(status, StatusCode::OK, "{small}");

    // The room is each account's own.
    let (_, theirs) = call(&bob, Method::GET, "/storage", None).await;
    assert_eq!(theirs, json!({ "used_bytes": 0, "quota_bytes": MB }));
    let (status, model) = post_files(&bob, "/models", &[], &[("Bobs.stl", &stl(MB / 2))]).await;
    assert_eq!(status, StatusCode::CREATED, "{model}");

    // Deleting makes room, and taking the limit away ends the checks.
    let (status, _) = call(&app, Method::DELETE, &format!("/models/{model_id}"), None).await;
    assert!(status.is_success(), "{status}");
    let (_, usage) = call(&app, Method::GET, "/storage", None).await;
    assert_eq!(usage["used_bytes"], MB / 4);
    let (status, model) = post_files(&app, "/models", &[], &[("More.stl", &stl(MB / 2))]).await;
    assert_eq!(status, StatusCode::CREATED, "{model}");
    let (status, settings) = call(
        &app,
        Method::PUT,
        "/admin/settings",
        Some(json!({ "storage_quota_mb": null })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{settings}");
    assert_eq!(settings["storage_quota_mb"], Value::Null);
    let (status, model) = post_files(&app, "/models", &[], &[("Big.stl", &stl(2 * MB))]).await;
    assert_eq!(status, StatusCode::CREATED, "{model}");
    let (_, usage) = call(&app, Method::GET, "/storage", None).await;
    assert_eq!(usage["quota_bytes"], Value::Null);
    std::fs::remove_dir_all(&uploads).ok();
}

async fn post_gcode(app: &Router, name: &str, gcode: &str) -> (StatusCode, Value) {
    let req = Request::builder()
        .method(Method::POST)
        .uri(format!("/prints?name={name}&printed=true"))
        .header("content-type", "text/plain")
        .body(Body::from(gcode.to_string()))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

/// A slice from the slicer script, which waits to be printed.
async fn post_slice(app: &Router, name: &str, gcode: &str) -> (StatusCode, Value) {
    let req = Request::builder()
        .method(Method::POST)
        .uri(format!("/prints?name={name}"))
        .header("content-type", "text/plain")
        .body(Body::from(gcode.to_string()))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

/// Slices wait until they're printed, and slicing again replaces them.
#[tokio::test]
async fn slices_wait_until_printed() {
    let pool = test_db().await;
    let app = signed_in(state(pool.clone())).await;
    let mut body = new_spool("Red", "#FF0000", 1000.0);
    body["status"] = json!("active");
    let (_, spool) = call(&app, Method::POST, "/spools", Some(body)).await;
    let spool_id = spool["id"].as_str().unwrap().to_string();
    let start = spool["remaining_weight_g"].as_f64().unwrap();
    let filament_id = spool["filament_id"].as_str().unwrap().to_string();
    let (status, _) = call(
        &app,
        Method::PUT,
        "/slicer-profiles",
        Some(json!({"name": "Generic PLA", "filament_id": filament_id})),
    )
    .await;
    assert!(status.is_success());
    let weight = || async {
        let (_, s) = call(&app, Method::GET, &format!("/spools/{spool_id}"), None).await;
        s["remaining_weight_g"].as_f64().unwrap()
    };

    // A slice takes nothing yet, and isn't a print that needs a spool.
    let (status, first) = post_slice(&app, "Dragon", &orca_gcode(&[("Generic PLA", "40")])).await;
    assert_eq!(status, StatusCode::CREATED, "{first}");
    assert_eq!(first["awaiting_print"], true);
    assert_eq!(first["slots"][0]["status"], "pending");
    assert_eq!(weight().await, start);
    let (_, pending) = call(&app, Method::GET, "/prints?pending=true", None).await;
    assert_eq!(pending, json!([]));
    let (_, stats) = call(&app, Method::GET, "/stats/usage", None).await;
    assert_eq!(stats["totals"]["pending_prints"], 0, "{stats}");

    // Slicing it again with other settings replaces it; another model doesn't.
    let (_, second) = post_slice(&app, "dragon", &orca_gcode(&[("Generic PLA", "55")])).await;
    assert_eq!(second["awaiting_print"], true);
    post_slice(&app, "Vase", &orca_gcode(&[("Generic PLA", "12")])).await;
    let (_, list) = call(&app, Method::GET, "/prints", None).await;
    let names: Vec<&str> = list
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["Vase", "dragon"], "{list}");
    assert_eq!(weight().await, start);

    // Printed: its grams come off the spool its preset is known to be.
    let id = second["id"].as_str().unwrap();
    let (status, done) = call(&app, Method::POST, &format!("/prints/{id}/printed"), None).await;
    assert_eq!(status, StatusCode::OK, "{done}");
    assert_eq!(done["awaiting_print"], false);
    assert_eq!(done["slots"][0]["status"], "logged", "{done}");
    assert_eq!(done["slots"][0]["spool_id"], spool_id.as_str());
    assert_eq!(weight().await, start - 55.0);
    // When it was sliced stays; when it was printed is kept beside it.
    assert_eq!(second["finished_at"], Value::Null, "{second}");
    assert_eq!(done["created_at"], second["created_at"], "{done}");
    assert!(done["finished_at"].is_string(), "{done}");
    assert!(
        done["finished_at"].as_str().unwrap() >= done["created_at"].as_str().unwrap(),
        "{done}"
    );
    // Nothing measured how long it ran, so there is no start to show.
    assert_eq!(done["started_at"], Value::Null, "{done}");
    // Only once.
    let (status, _) = call(&app, Method::POST, &format!("/prints/{id}/printed"), None).await;
    assert_eq!(status, StatusCode::CONFLICT);
    // A new slice of a printed model doesn't replace the print.
    post_slice(&app, "Dragon", &orca_gcode(&[("Generic PLA", "60")])).await;
    let (_, list) = call(&app, Method::GET, "/prints", None).await;
    assert_eq!(list.as_array().unwrap().len(), 3);

    // `printed=true` takes it straight away, as before.
    let (_, now) = post_gcode(&app, "Bracket", &orca_gcode(&[("Generic PLA", "8")])).await;
    assert_eq!(now["awaiting_print"], false);
    assert_eq!(weight().await, start - 63.0);

    // A slice never printed goes after a week.
    pool.run(
        rollcall::db::q("UPDATE prints SET created_at = $1 WHERE name = 'Vase'")
            .bind(rollcall::db::now() - chrono::Duration::days(8)),
    )
    .await
    .unwrap();
    let (_, list) = call(&app, Method::GET, "/prints", None).await;
    let names: Vec<&str> = list
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["Bracket", "Dragon", "dragon"], "{list}");
}

fn orca_gcode(slots: &[(&str, &str)]) -> String {
    let profiles: Vec<String> = slots.iter().map(|(p, _)| format!("\"{p}\"")).collect();
    let grams: Vec<&str> = slots.iter().map(|(_, g)| *g).collect();
    format!(
        "; HEADER_BLOCK_START\n; generated by OrcaSlicer 2.3.1 on 2026-11-27 at 10:00:00 UTC\n; HEADER_BLOCK_END\n\
         ; CONFIG_BLOCK_START\n; filament_settings_id = {}\n; filament_type = PETG;PETG\n\
         ; filament_colour = #FF0000;#0000FF\n; printer_settings_id = \"X1C 0.4\"\n; CONFIG_BLOCK_END\n\
         ; filament used [g] = {}\n",
        profiles.join(";"),
        grams.join(", ")
    )
}

/// A one-filament Bambu Studio G-code with this preset and color.
fn preset_gcode(preset: &str, color: &str, grams: &str) -> String {
    format!(
        "; HEADER_BLOCK_START\n; BambuStudio 02.03.00.70\n; HEADER_BLOCK_END\n\
         ; CONFIG_BLOCK_START\n; filament_settings_id = \"{preset}\"\n; filament_type = PLA\n\
         ; filament_colour = {color}\n; printer_settings_id = \"Bambu Lab X2D 0.4 nozzle\"\n\
         ; CONFIG_BLOCK_END\n; filament used [g] = {grams}\n"
    )
}

#[tokio::test]
async fn one_slicer_preset_in_many_colors() {
    let pool = test_db().await;
    let app = app(pool).await;
    let (_, green) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Bambu Green", "#00AE42", 900.0)),
    )
    .await;
    let (_, black) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Black", "#000000", 900.0)),
    )
    .await;
    let green_id = green["id"].as_str().unwrap().to_string();
    let black_id = black["id"].as_str().unwrap().to_string();
    let preset = "Bambu PLA Basic @BBL X2D 0.4 nozzle";
    let mut n = 0;
    let mut print = |color: &'static str| {
        n += 1;
        let app = app.clone();
        let name = format!("Part{n}.gcode");
        async move {
            let (status, p) = post_gcode(&app, &name, &preset_gcode(preset, color, "10")).await;
            assert_eq!(status, StatusCode::CREATED, "{p}");
            p
        }
    };
    let pick = |p: &Value, spool: &str| {
        let app = app.clone();
        let url = format!("/prints/{}/slots/1", p["id"].as_str().unwrap());
        let body = json!({ "spool_id": spool, "remember": true });
        async move {
            let (status, p) = call(&app, Method::PUT, &url, Some(body)).await;
            assert_eq!(status, StatusCode::OK, "{p}");
        }
    };

    // Green first: picked once, remembered in green.
    let p = print("#00AE42").await;
    assert_eq!(p["slots"][0]["status"], "pending");
    pick(&p, &green_id).await;

    // The same preset in black isn't taken from the green spool.
    let p = print("#000000").await;
    assert_eq!(p["slots"][0]["status"], "pending");
    pick(&p, &black_id).await;

    // From then on, each color goes to its own spool by itself.
    let p = print("#00AE42").await;
    assert_eq!(p["slots"][0]["status"], "logged");
    assert_eq!(p["slots"][0]["spool_id"], green_id.as_str());
    let p = print("#000000").await;
    assert_eq!(p["slots"][0]["status"], "logged");
    assert_eq!(p["slots"][0]["spool_id"], black_id.as_str());
    // A color it hasn't seen waits.
    let p = print("#FFFFFF").await;
    assert_eq!(p["slots"][0]["status"], "pending");

    let (_, list) = call(&app, Method::GET, "/slicer-profiles", None).await;
    let colors: Vec<&str> = list
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["color_hex"].as_str().unwrap())
        .collect();
    assert_eq!(colors, ["#000000", "#00AE42"]);

    // A preset exported from Rollcall is for any color, but only takes from
    // a spool of the print's color.
    let filament = green["filament_id"].as_str().unwrap();
    let (status, _) = call(
        &app,
        Method::PUT,
        "/slicer-profiles",
        Some(json!({ "name": "Rollcall Green", "filament_id": filament })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, p) = post_gcode(
        &app,
        "Other1.gcode",
        &preset_gcode("Rollcall Green", "#00AE42", "5"),
    )
    .await;
    assert_eq!(p["slots"][0]["spool_id"], green_id.as_str());
    let (_, p) = post_gcode(
        &app,
        "Other2.gcode",
        &preset_gcode("Rollcall Green", "#000000", "5"),
    )
    .await;
    assert_eq!(p["slots"][0]["status"], "pending");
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

#[tokio::test]
async fn prints_logged_by_hand() {
    let pool = test_db().await;
    let app = app(pool).await;
    let (_, spool) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Green", "#00ff00", 800.0)),
    )
    .await;
    let id = spool["id"].as_str().unwrap().to_string();
    let weight = format!("/spools/{id}/weight");

    // Log print on a spool's card shows on the prints page.
    let (status, change) = call(
        &app,
        Method::POST,
        &weight,
        Some(json!({ "kind": "print", "delta_g": -42.57, "print_name": "Bracket" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{change}");
    // Two decimals, as slicers show them.
    assert_eq!(change["spool"]["remaining_weight_g"], 757.43);
    assert_eq!(change["event"]["delta_g"], -42.57);
    assert_eq!(change["event"]["kind"], "print");
    assert_eq!(change["event"]["print_name"], "Bracket");
    let (_, list) = call(&app, Method::GET, "/prints", None).await;
    let list = list.as_array().unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0]["name"], "Bracket");
    assert_eq!(list[0]["slots"][0]["status"], "logged");
    assert_eq!(list[0]["slots"][0]["spool_id"], id.as_str());
    assert_eq!(list[0]["slots"][0]["grams"], 42.57);

    // Undoing its event gives the filament back and removes the print.
    let event = change["event"]["id"].as_i64().unwrap();
    let (status, undone) = call(
        &app,
        Method::POST,
        &weight,
        Some(json!({ "kind": "correction", "delta_g": 42.57, "undoes": event })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{undone}");
    assert_eq!(undone["spool"]["remaining_weight_g"], 800.0);
    assert_eq!(undone["event"]["kind"], "correction");
    let (_, list) = call(&app, Method::GET, "/prints", None).await;
    assert_eq!(list.as_array().unwrap().len(), 0);

    // Without a name it is still listed; deleting it there gives the grams back.
    let (_, change) = call(
        &app,
        Method::POST,
        &weight,
        Some(json!({ "kind": "print", "delta_g": -10 })),
    )
    .await;
    assert_eq!(change["spool"]["remaining_weight_g"], 790.0);
    let (_, list) = call(&app, Method::GET, "/prints", None).await;
    assert_eq!(list[0]["name"], "Untitled print");
    let print = list[0]["id"].as_str().unwrap().to_string();
    let (status, _) = call(&app, Method::DELETE, &format!("/prints/{print}"), None).await;
    assert!(status.is_success());
    let (_, after) = call(&app, Method::GET, &format!("/spools/{id}"), None).await;
    assert_eq!(after["remaining_weight_g"], 800.0);

    // A correction that undoes something else is a plain correction.
    let (status, plain) = call(
        &app,
        Method::POST,
        &weight,
        Some(json!({ "kind": "correction", "delta_g": -5, "undoes": 999_999 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{plain}");
    assert_eq!(plain["spool"]["remaining_weight_g"], 795.0);
}

#[tokio::test]
async fn a_spool_is_not_used_up_without_a_word() {
    let pool = test_db().await;
    let app = app(pool).await;
    let (_, spool) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Green", "#00ff00", 40.0)),
    )
    .await;
    let id = spool["id"].as_str().unwrap().to_string();
    let weight = format!("/spools/{id}/weight");
    let left = || {
        let (app, id) = (app.clone(), id.clone());
        async move {
            let (_, s) = call(&app, Method::GET, &format!("/spools/{id}"), None).await;
            (
                s["remaining_weight_g"].as_f64().unwrap(),
                s["status"].clone(),
            )
        }
    };

    // More than the spool ever held is a slip of the finger, whoever asks.
    for body in [
        json!({ "kind": "print", "delta_g": -99999 }),
        json!({ "kind": "print", "delta_g": -99999, "allow_empty": true }),
        json!({ "kind": "quick_adjust", "delta_g": -1100.5 }),
        json!({ "kind": "correction", "delta_g": -5000 }),
        json!({ "kind": "weigh_in", "gross_reading_g": -1 }),
    ] {
        let (status, refused) = call(&app, Method::POST, &weight, Some(body.clone())).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}: {refused}");
    }
    assert_eq!(left().await, (40.0, json!("sealed")));
    let (_, prints) = call(&app, Method::GET, "/prints", None).await;
    assert_eq!(prints.as_array().unwrap().len(), 0);

    // Asked to say first: more than is left is refused, with what is left.
    for body in [
        json!({ "kind": "print", "delta_g": -50, "allow_empty": false }),
        json!({ "kind": "quick_adjust", "delta_g": -40.01, "allow_empty": false }),
        // 250 g is the empty spool: at or under it there is nothing on it.
        json!({ "kind": "weigh_in", "gross_reading_g": 250, "allow_empty": false }),
        json!({ "kind": "weigh_in", "gross_reading_g": 100, "allow_empty": false }),
    ] {
        let (status, refused) = call(&app, Method::POST, &weight, Some(body.clone())).await;
        assert_eq!(status, StatusCode::CONFLICT, "{body}: {refused}");
        assert_eq!(refused["error"]["code"], "would_empty", "{refused}");
        assert_eq!(refused["remaining_g"], 40.0);
    }
    assert_eq!(left().await, (40.0, json!("sealed")));
    let (_, prints) = call(&app, Method::GET, "/prints", None).await;
    assert_eq!(
        prints.as_array().unwrap().len(),
        0,
        "a refused print leaves none"
    );
    let (_, history) = call(
        &app,
        Method::GET,
        &format!("/spools/{id}/weight-events"),
        None,
    )
    .await;
    assert_eq!(history.as_array().unwrap().len(), 1);

    // Within what is left needs no asking, down to the last gram.
    let (status, ok) = call(
        &app,
        Method::POST,
        &weight,
        Some(json!({ "kind": "quick_adjust", "delta_g": -10, "allow_empty": false })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{ok}");
    assert_eq!(ok["spool"]["remaining_weight_g"], 30.0);
    let (status, ok) = call(
        &app,
        Method::POST,
        &weight,
        Some(json!({ "kind": "weigh_in", "gross_reading_g": 275, "allow_empty": false })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{ok}");
    assert_eq!(ok["spool"]["remaining_weight_g"], 25.0);

    // "Yes, take the rest": the spool is used up, and the print says what
    // was asked for.
    let (status, done) = call(
        &app,
        Method::POST,
        &weight,
        Some(json!({ "kind": "print", "delta_g": -60, "print_name": "Last one", "allow_empty": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{done}");
    assert_eq!(done["spool"]["remaining_weight_g"], 0.0);
    assert_eq!(done["spool"]["status"], "empty");
    assert_eq!(done["event"]["delta_g"], -25.0);

    // A script, a scale or an older app says nothing either way, and gets
    // what it always did: what is there.
    let (_, other) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Blue", "#0000ff", 40.0)),
    )
    .await;
    let other = format!("/spools/{}/weight", other["id"].as_str().unwrap());
    let (status, done) = call(
        &app,
        Method::POST,
        &other,
        Some(json!({ "kind": "quick_adjust", "delta_g": -50 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{done}");
    assert_eq!(done["spool"]["status"], "empty");
    let (status, done) = call(
        &app,
        Method::POST,
        &other,
        Some(json!({ "kind": "weigh_in", "gross_reading_g": 100 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{done}");
    assert_eq!(done["spool"]["remaining_weight_g"], 0.0);
}

#[tokio::test]
async fn prints_get_more_filaments_by_hand() {
    let pool = test_db().await;
    let app = app(pool).await;
    let (_, red) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Red", "#ff0000", 900.0)),
    )
    .await;
    let red_id = red["id"].as_str().unwrap().to_string();
    let gcode = orca_gcode(&[("Generic PETG @System", "5")]);
    let (status, print) = post_gcode(&app, "Vase.gcode", &gcode).await;
    assert_eq!(status, StatusCode::CREATED, "{print}");
    let id = print["id"].as_str().unwrap().to_string();

    // A second filament the slicer didn't report waits for its grams.
    let (status, p) = call(&app, Method::POST, &format!("/prints/{id}/slots"), None).await;
    assert_eq!(status, StatusCode::CREATED, "{p}");
    let slots = p["slots"].as_array().unwrap();
    assert_eq!(slots.len(), 2);
    assert_eq!(slots[1]["slot"], 2);
    assert_eq!(slots[1]["status"], "pending");
    assert!(slots[1]["grams"].is_null());

    // Grams and a spool log it like any other.
    let (status, p) = call(
        &app,
        Method::PUT,
        &format!("/prints/{id}/slots/2"),
        Some(json!({ "spool_id": red_id, "grams": 20 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{p}");
    assert_eq!(p["slots"][1]["status"], "logged");
    let (_, spool) = call(&app, Method::GET, &format!("/spools/{red_id}"), None).await;
    assert_eq!(spool["remaining_weight_g"].as_f64().unwrap(), 880.0);

    // A logged filament stays until it's undone; a waiting one can go.
    let (status, _) = call(&app, Method::DELETE, &format!("/prints/{id}/slots/2"), None).await;
    assert_eq!(status, StatusCode::CONFLICT);
    let (_, p) = call(&app, Method::POST, &format!("/prints/{id}/slots"), None).await;
    assert_eq!(p["slots"][2]["slot"], 3);
    let (status, p) = call(&app, Method::DELETE, &format!("/prints/{id}/slots/3"), None).await;
    assert_eq!(status, StatusCode::OK, "{p}");
    assert_eq!(p["slots"].as_array().unwrap().len(), 2);

    // A print keeps at least one filament.
    let (_, p) = call(
        &app,
        Method::POST,
        &format!("/prints/{id}/slots/2/undo"),
        None,
    )
    .await;
    assert_eq!(p["slots"][1]["status"], "pending");
    let (status, _) = call(&app, Method::DELETE, &format!("/prints/{id}/slots/2"), None).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = call(&app, Method::DELETE, &format!("/prints/{id}/slots/1"), None).await;
    assert_eq!(status, StatusCode::CONFLICT);
}

#[tokio::test]
async fn several_filaments_logged_by_hand_as_one_print() {
    let pool = test_db().await;
    let app = app(pool).await;
    let mut ids = Vec::new();
    for (color, hex, left) in [("Red", "#ff0000", 800.0), ("Blue", "#0000ff", 30.0)] {
        let (_, s) = call(
            &app,
            Method::POST,
            "/spools",
            Some(new_spool(color, hex, left)),
        )
        .await;
        ids.push(s["id"].as_str().unwrap().to_string());
    }
    let (red, blue) = (ids[0].clone(), ids[1].clone());
    let left = |id: String| {
        let app = app.clone();
        async move {
            call(&app, Method::GET, &format!("/spools/{id}"), None)
                .await
                .1["remaining_weight_g"]
                .as_f64()
                .unwrap()
        }
    };

    // Two colors, one print, each from its own spool.
    let (status, print) = call(
        &app,
        Method::POST,
        "/prints/by-hand",
        Some(json!({
            "name": " Two-tone vase ",
            "filaments": [
                { "spool_id": red, "grams": 120.456 },
                { "spool_id": blue, "grams": 12 }
            ]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{print}");
    assert_eq!(print["name"], "Two-tone vase");
    let slots = print["slots"].as_array().unwrap();
    assert_eq!(slots.len(), 2);
    assert_eq!(slots[0]["status"], "logged");
    assert_eq!(slots[0]["spool_id"], red.as_str());
    assert_eq!(slots[0]["grams"], 120.46);
    assert_eq!(slots[0]["filament_type"], "PETG");
    assert_eq!(slots[1]["spool_id"], blue.as_str());
    assert_eq!(left(red.clone()).await, 679.54);
    assert_eq!(left(blue.clone()).await, 18.0);
    let (_, list) = call(&app, Method::GET, "/prints", None).await;
    assert_eq!(list.as_array().unwrap().len(), 1);
    let print_id = print["id"].as_str().unwrap().to_string();

    // All or nothing: asked to say first, a spool that holds too little
    // stops the whole print, and names itself.
    let (status, refused) = call(
        &app,
        Method::POST,
        "/prints/by-hand",
        Some(json!({
            "filaments": [
                { "spool_id": red, "grams": 50 },
                { "spool_id": blue, "grams": 40 }
            ],
            "allow_empty": false
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    assert_eq!(refused["error"]["code"], "would_empty");
    assert_eq!(refused["spool_id"], blue.as_str());
    assert_eq!(refused["remaining_g"], 18.0);
    assert_eq!(left(red.clone()).await, 679.54);
    assert_eq!(left(blue.clone()).await, 18.0);
    let (_, list) = call(&app, Method::GET, "/prints", None).await;
    assert_eq!(list.as_array().unwrap().len(), 1);

    // What can't be a print: none, nothing, one spool twice, a spool that
    // isn't there, or more than a spool ever held. None leaves a trace.
    let gone = uuid::Uuid::new_v4().to_string();
    for (filaments, expect) in [
        (json!([]), StatusCode::BAD_REQUEST),
        (
            json!([{ "spool_id": red, "grams": 0 }]),
            StatusCode::BAD_REQUEST,
        ),
        (
            json!([{ "spool_id": red, "grams": -5 }]),
            StatusCode::BAD_REQUEST,
        ),
        (
            json!([{ "spool_id": red, "grams": 5 }, { "spool_id": red, "grams": 5 }]),
            StatusCode::BAD_REQUEST,
        ),
        (
            json!([{ "spool_id": red, "grams": 5 }, { "spool_id": gone, "grams": 5 }]),
            StatusCode::NOT_FOUND,
        ),
        (
            json!([{ "spool_id": blue, "grams": 5 }, { "spool_id": red, "grams": 99999 }]),
            StatusCode::BAD_REQUEST,
        ),
    ] {
        let (status, body) = call(
            &app,
            Method::POST,
            "/prints/by-hand",
            Some(json!({ "filaments": filaments })),
        )
        .await;
        assert_eq!(status, expect, "{filaments}: {body}");
    }
    assert_eq!(left(red.clone()).await, 679.54);
    assert_eq!(left(blue.clone()).await, 18.0);
    let (_, list) = call(&app, Method::GET, "/prints", None).await;
    assert_eq!(list.as_array().unwrap().len(), 1);

    // Said yes to (or not asked, as before): it takes what is there.
    let (status, print) = call(
        &app,
        Method::POST,
        "/prints/by-hand",
        Some(json!({
            "filaments": [{ "spool_id": blue, "grams": 40 }],
            "allow_empty": true
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{print}");
    assert_eq!(print["name"], "Untitled print");
    let (_, after) = call(&app, Method::GET, &format!("/spools/{blue}"), None).await;
    assert_eq!(after["remaining_weight_g"], 0.0);
    assert_eq!(after["status"], "empty");

    // Undoing one filament of several from its spool's history gives that
    // one back and leaves the print, with the filament waiting.
    let (_, history) = call(
        &app,
        Method::GET,
        &format!("/spools/{red}/weight-events"),
        None,
    )
    .await;
    let event = history[0]["id"].as_i64().unwrap();
    assert_eq!(history[0]["print_name"], "Two-tone vase");
    let (status, undone) = call(
        &app,
        Method::POST,
        &format!("/spools/{red}/weight"),
        Some(json!({ "kind": "correction", "delta_g": 120.46, "undoes": event })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{undone}");
    assert_eq!(undone["spool"]["remaining_weight_g"], 800.0);
    let (status, print) = call(&app, Method::GET, &format!("/prints/{print_id}"), None).await;
    assert_eq!(status, StatusCode::OK, "{print}");
    assert_eq!(print["slots"][0]["status"], "pending");
    assert_eq!(print["slots"][1]["status"], "logged");
    // Deleting the print gives back the rest.
    let (status, _) = call(&app, Method::DELETE, &format!("/prints/{print_id}"), None).await;
    assert!(status.is_success());
    assert_eq!(left(red).await, 800.0);
}

/// Sends these requests at the same moment, each from its own task.
async fn at_once(app: &Router, requests: Vec<(Method, String, Option<Value>)>) -> Vec<StatusCode> {
    let start = Arc::new(tokio::sync::Barrier::new(requests.len()));
    let tasks: Vec<_> = requests
        .into_iter()
        .map(|(method, uri, body)| {
            let (app, start) = (app.clone(), start.clone());
            tokio::spawn(async move {
                start.wait().await;
                call(&app, method, &uri, body).await
            })
        })
        .collect();
    let mut statuses = Vec::new();
    for t in tasks {
        let (status, body) = t.await.unwrap();
        // The one that loses is told so plainly: never a server error.
        assert!(
            status == StatusCode::OK || status == StatusCode::CONFLICT,
            "{status}: {body}"
        );
        statuses.push(status);
    }
    statuses
}

/// Several requests for one print slot at the same moment (two tabs, an
/// assistant and the page, a retry) take its filament once and give it back
/// once. Runs on several threads so the requests really overlap.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_print_slot_is_logged_and_undone_once() {
    const AT_ONCE: usize = 6;
    let pool = test_db().await;
    let app = app(pool).await;
    let mut ids = Vec::new();
    for (color, hex) in [("Red", "#ff0000"), ("Blue", "#0000ff")] {
        let (_, s) = call(
            &app,
            Method::POST,
            "/spools",
            Some(new_spool(color, hex, 900.0)),
        )
        .await;
        ids.push(s["id"].as_str().unwrap().to_string());
    }
    // What both spools hold, and their weight events of one kind.
    let state = |kind: &'static str| {
        let (app, ids) = (app.clone(), ids.clone());
        async move {
            let (mut grams, mut events) = (0.0, Vec::new());
            for id in &ids {
                let (_, s) = call(&app, Method::GET, &format!("/spools/{id}"), None).await;
                grams += s["remaining_weight_g"].as_f64().unwrap();
                let uri = format!("/spools/{id}/weight-events?limit=500");
                let (_, list) = call(&app, Method::GET, &uri, None).await;
                events.extend(
                    list.as_array()
                        .unwrap()
                        .iter()
                        .filter(|e| e["kind"] == kind)
                        .cloned(),
                );
            }
            (grams, events)
        }
    };

    let gcode = orca_gcode(&[("Generic PETG @System", "10")]);
    let (status, print) = post_gcode(&app, "Vase.gcode", &gcode).await;
    assert_eq!(status, StatusCode::CREATED, "{print}");
    let print = print["id"].as_str().unwrap().to_string();
    let slot = format!("/prints/{print}/slots/1");

    // A few rounds, to give a race more than one chance to show.
    for round in 1..=3 {
        // Assigned from everywhere at once, to either spool: one wins.
        let assigns = (0..AT_ONCE)
            .map(|i| {
                let body = json!({ "spool_id": ids[i % 2], "remember": false });
                (Method::PUT, slot.clone(), Some(body))
            })
            .collect();
        let statuses = at_once(&app, assigns).await;
        let won = statuses.iter().filter(|s| **s == StatusCode::OK).count();
        assert_eq!(won, 1, "{statuses:?}");
        let (grams, prints) = state("print").await;
        assert_eq!(grams, 1790.0, "round {round}");
        assert_eq!(prints.len(), round, "{prints:?}");
        let (_, p) = call(&app, Method::GET, &format!("/prints/{print}"), None).await;
        assert_eq!(p["slots"][0]["status"], "logged", "{p}");
        // The slot points at the one event that took its grams.
        let event = prints
            .iter()
            .find(|e| e["id"] == p["slots"][0]["weight_event_id"])
            .unwrap_or_else(|| panic!("{p} {prints:?}"));
        assert_eq!(event["delta_g"], -10.0);
        assert_eq!(event["spool_id"], p["slots"][0]["spool_id"]);

        // A slot that's taken stays as it is: no skipping, new grams or
        // removing it from under its spool.
        for body in [json!({ "skip": true }), json!({ "grams": 500 })] {
            let (status, _) = call(&app, Method::PUT, &slot, Some(body)).await;
            assert_eq!(status, StatusCode::CONFLICT);
        }

        // Undone from everywhere at once: the grams come back once. An undo
        // that arrives after the others finds nothing left to do.
        let undos = (0..AT_ONCE)
            .map(|_| (Method::POST, format!("{slot}/undo"), None))
            .collect();
        let statuses = at_once(&app, undos).await;
        assert!(statuses.contains(&StatusCode::OK), "{statuses:?}");
        let (grams, corrections) = state("correction").await;
        assert_eq!(grams, 1800.0, "round {round}");
        assert_eq!(corrections.len(), round, "{corrections:?}");
        let (_, p) = call(&app, Method::GET, &format!("/prints/{print}"), None).await;
        assert_eq!(p["slots"][0]["status"], "pending", "{p}");
        assert!(p["slots"][0]["spool_id"].is_null());
    }

    // The same for a print logged on a spool's card and undone from there:
    // the second undo of its event isn't taken for a plain correction.
    let weight = format!("/spools/{}/weight", ids[0]);
    let (status, change) = call(
        &app,
        Method::POST,
        &weight,
        Some(json!({ "kind": "print", "delta_g": -25, "print_name": "Clip" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{change}");
    let undo = json!({ "kind": "correction", "delta_g": 25, "undoes": change["event"]["id"] });
    let undos = (0..AT_ONCE)
        .map(|_| (Method::POST, weight.clone(), Some(undo.clone())))
        .collect();
    let statuses = at_once(&app, undos).await;
    let won = statuses.iter().filter(|s| **s == StatusCode::OK).count();
    assert_eq!(won, 1, "{statuses:?}");
    let (status, again) = call(&app, Method::POST, &weight, Some(undo)).await;
    assert_eq!(status, StatusCode::CONFLICT, "{again}");
    let (grams, corrections) = state("correction").await;
    assert_eq!(grams, 1800.0);
    assert_eq!(corrections.len(), 4, "{corrections:?}");
    let (_, list) = call(&app, Method::GET, "/prints", None).await;
    assert!(list.as_array().unwrap().iter().all(|p| p["name"] != "Clip"));

    // A print that took nothing, from a spool that was already empty, can
    // still be undone and deleted.
    let (_, empty) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Grey", "#808080", 0.0)),
    )
    .await;
    let empty = empty["id"].as_str().unwrap().to_string();
    let (status, p) = call(
        &app,
        Method::PUT,
        &slot,
        Some(json!({ "spool_id": empty, "remember": false })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{p}");
    let (status, _) = call(&app, Method::DELETE, &format!("/prints/{print}"), None).await;
    assert!(status.is_success(), "{status}");
    let (_, s) = call(&app, Method::GET, &format!("/spools/{empty}"), None).await;
    assert_eq!(s["remaining_weight_g"], 0.0);
}

/// The same G-code arriving several times at the same moment (a slicer
/// running its script twice, a retry racing the first try) is one print,
/// and its filament is taken once.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_same_upload_at_once_is_one_print() {
    const AT_ONCE: usize = 6;
    let pool = test_db().await;
    let app = app(pool).await;
    let mut body = new_spool("Red", "#ff0000", 900.0);
    body["status"] = json!("active");
    let (_, red) = call(&app, Method::POST, "/spools", Some(body)).await;
    let red_id = red["id"].as_str().unwrap().to_string();
    let (status, _) = call(
        &app,
        Method::PUT,
        "/slicer-profiles",
        Some(json!({ "name": "Red PETG (Rollcall)", "filament_id": red["filament_id"] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let gcode = orca_gcode(&[("Red PETG (Rollcall)", "25")]);
    let start = Arc::new(tokio::sync::Barrier::new(AT_ONCE));
    let tasks: Vec<_> = (0..AT_ONCE)
        .map(|_| {
            let (app, start, gcode) = (app.clone(), start.clone(), gcode.clone());
            tokio::spawn(async move {
                start.wait().await;
                post_gcode(&app, "Clip.gcode", &gcode).await
            })
        })
        .collect();
    let mut ids = std::collections::HashSet::new();
    let mut created = 0;
    for t in tasks {
        let (status, print) = t.await.unwrap();
        assert!(
            status == StatusCode::CREATED || status == StatusCode::OK,
            "{status}: {print}"
        );
        created += usize::from(status == StatusCode::CREATED);
        ids.insert(print["id"].as_str().unwrap().to_string());
    }
    assert_eq!(created, 1);
    assert_eq!(ids.len(), 1, "{ids:?}");
    let (_, list) = call(&app, Method::GET, "/prints", None).await;
    assert_eq!(list.as_array().unwrap().len(), 1, "{list}");
    let (_, s) = call(&app, Method::GET, &format!("/spools/{red_id}"), None).await;
    assert_eq!(s["remaining_weight_g"], 875.0, "{s}");
}

#[tokio::test]
async fn prints_from_the_slicer() {
    let pool = test_db().await;
    let app = app(pool).await;
    let weight = |s: &Value| s["remaining_weight_g"].as_f64().unwrap();
    let (_, red) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Red", "#ff0000", 900.0)),
    )
    .await;
    let (_, blue) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Blue", "#0000ff", 500.0)),
    )
    .await;
    let red_id = red["id"].as_str().unwrap().to_string();
    let blue_id = blue["id"].as_str().unwrap().to_string();
    let red_filament = red["filament_id"].as_str().unwrap().to_string();
    let spool = |id: String| {
        let app = app.clone();
        async move {
            call(&app, Method::GET, &format!("/spools/{id}"), None)
                .await
                .1
        }
    };

    // Exporting a preset from Rollcall records which filament it is.
    let (status, _) = call(
        &app,
        Method::PUT,
        "/slicer-profiles",
        Some(json!({ "name": "Red PETG (Rollcall)", "filament_id": red_filament })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // A known preset is logged by itself; an unknown one waits for a spool.
    let gcode = orca_gcode(&[
        ("Red PETG (Rollcall)", "12.34"),
        ("Generic PETG @System", "1.26"),
    ]);
    let (status, print) = post_gcode(&app, "Benchy_PETG.gcode", &gcode).await;
    assert_eq!(status, StatusCode::CREATED, "{print}");
    assert_eq!(print["name"], "Benchy_PETG");
    assert_eq!(print["slicer"], "OrcaSlicer 2.3.1");
    assert_eq!(print["printer_preset"], "X1C 0.4");
    let id = print["id"].as_str().unwrap().to_string();
    let slots = print["slots"].as_array().unwrap();
    assert_eq!(slots.len(), 2);
    assert_eq!(slots[0]["status"], "logged");
    assert_eq!(slots[0]["spool_id"], red_id.as_str());
    assert_eq!(slots[0]["spool"]["color_name"], "Red");
    assert_eq!(slots[0]["profile_filament_id"], red_filament.as_str());
    assert_eq!(slots[1]["status"], "pending");
    assert_eq!(slots[1]["color_hex"], "#0000FF");
    let red_now = spool(red_id.clone()).await;
    assert_eq!(weight(&red_now), 887.66);
    assert_eq!(red_now["status"], "active");

    // The same upload again (a slicer can run its scripts twice) isn't logged twice.
    let (status, again) = post_gcode(&app, "Benchy_PETG.gcode", &gcode).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(again["id"], id.as_str());
    assert_eq!(weight(&spool(red_id.clone()).await), 887.66);

    // A whole file, moves and all, is read in passing: megabytes of G-code
    // around the same few lines log the same print.
    let moves = "G1 X10.123 Y20.456 E0.0312 F1800\n".repeat(200_000);
    let whole = format!("{moves}{gcode}{moves}");
    assert!(whole.len() > 12 * 1024 * 1024);
    let (status, big) = post_gcode(&app, "Benchy_PETG.gcode", &whole).await;
    assert_eq!(status, StatusCode::OK, "{big}");
    assert_eq!(big["id"], id.as_str());
    // A file made to fill memory doesn't: settings lines without end are
    // turned away with a plain answer, and one line that never ends is
    // passed over, which leaves a file that says nothing of a print.
    let endless = format!("; filament_settings_id = \"{}\"\n", "x".repeat(1000)).repeat(5000);
    let (status, refused) = post_gcode(&app, "Bomb.gcode", &endless).await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE, "{refused}");
    assert_eq!(refused["error"]["code"], "payload_too_large", "{refused}");
    let one_line = format!("; filament_type = {}", "PLA;".repeat(600_000));
    let (status, refused) = post_gcode(&app, "Bomb.gcode", &one_line).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{refused}");
    let (_, list) = call(&app, Method::GET, "/prints", None).await;
    assert_eq!(list.as_array().unwrap().len(), 1, "{list}");

    let (_, pending) = call(&app, Method::GET, "/prints?pending=true", None).await;
    assert_eq!(pending.as_array().unwrap().len(), 1);

    // Picking the spool logs it and remembers the preset.
    let (status, p) = call(
        &app,
        Method::PUT,
        &format!("/prints/{id}/slots/2"),
        Some(json!({ "spool_id": blue_id })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{p}");
    assert_eq!(p["slots"][1]["status"], "logged");
    assert_eq!(weight(&spool(blue_id.clone()).await), 498.74);
    let (_, pending) = call(&app, Method::GET, "/prints?pending=true", None).await;
    assert_eq!(pending.as_array().unwrap().len(), 0);
    let (status, _) = call(
        &app,
        Method::PUT,
        &format!("/prints/{id}/slots/2"),
        Some(json!({ "spool_id": blue_id })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    let (_, profiles) = call(&app, Method::GET, "/slicer-profiles", None).await;
    assert_eq!(profiles.as_array().unwrap().len(), 2);

    // Undo gives the filament back; skip and bad requests.
    let (status, p) = call(
        &app,
        Method::POST,
        &format!("/prints/{id}/slots/1/undo"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(p["slots"][0]["status"], "pending");
    assert_eq!(weight(&spool(red_id.clone()).await), 900.0);
    let (_, p) = call(
        &app,
        Method::PUT,
        &format!("/prints/{id}/slots/1"),
        Some(json!({ "skip": true })),
    )
    .await;
    assert_eq!(p["slots"][0]["status"], "skipped");
    let (status, _) = call(
        &app,
        Method::PUT,
        &format!("/prints/{id}/slots/1"),
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = call(
        &app,
        Method::PUT,
        &format!("/prints/{id}/slots/9"),
        Some(json!({ "skip": true })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // The next print with the remembered preset, in the same color, is
    // logged by itself.
    let (_, p2) = post_gcode(
        &app,
        "Cube.gcode",
        &preset_gcode("Generic PETG @System", "#0000FF", "5"),
    )
    .await;
    assert_eq!(p2["slots"][0]["status"], "logged");
    assert_eq!(weight(&spool(blue_id.clone()).await), 493.74);

    // Two open spools of the same filament: Rollcall can't tell, so it waits.
    let (_, _) = call(
        &app,
        Method::POST,
        "/spools",
        Some(json!({ "filament_id": red_filament, "initial_weight_g": 1000, "status": "active" })),
    )
    .await;
    let (_, p3) = post_gcode(
        &app,
        "Vase.gcode",
        &orca_gcode(&[("Red PETG (Rollcall)", "30")]),
    )
    .await;
    assert_eq!(p3["slots"][0]["status"], "pending");

    // Deleting a print gives back what it took.
    let (status, _) = call(&app, Method::DELETE, &format!("/prints/{id}"), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(weight(&spool(blue_id.clone()).await), 495.0);
    let (status, _) = call(&app, Method::GET, &format!("/prints/{id}"), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (_, all) = call(&app, Method::GET, "/prints", None).await;
    assert_eq!(all.as_array().unwrap().len(), 2);

    // Not slicer G-code.
    let (status, _) = post_gcode(&app, "x.gcode", "G1 X0\nG1 X1\n").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (_, mine) = call(
        &app,
        Method::GET,
        &format!("/slicer-profiles?filament_id={red_filament}"),
        None,
    )
    .await;
    assert_eq!(mine.as_array().unwrap().len(), 1);
    let (status, _) = call(
        &app,
        Method::DELETE,
        "/slicer-profiles/Red%20PETG%20(Rollcall)",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
}

/// A request with optional `Cookie` or `Authorization` header, returning the response headers too.
async fn send(
    app: &Router,
    method: Method,
    uri: &str,
    body: Option<Value>,
    auth: Option<(header::HeaderName, String)>,
) -> (StatusCode, HeaderMap, Value) {
    let mut req = Request::builder()
        .method(method)
        .uri(uri)
        .header("content-type", "application/json");
    if let Some((name, value)) = auth {
        req = req.header(name, value);
    }
    let req = req
        .body(body.map_or_else(Body::empty, |b| Body::from(b.to_string())))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let headers = resp.headers().clone();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let json = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, headers, json)
}

/// The `rollcall_session=...` pair from a response's Set-Cookie.
fn cookie(headers: &HeaderMap) -> (header::HeaderName, String) {
    let set = headers[header::SET_COOKIE].to_str().unwrap();
    (header::COOKIE, set.split(';').next().unwrap().to_string())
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
        creds("SAM", "another one"),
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

/// A request as it arrives from the address `peer`, with extra headers. A
/// body that is JSON goes as JSON, any other text as it is.
async fn send_from(
    app: &Router,
    peer: &str,
    method: Method,
    uri: &str,
    body: Option<Value>,
    headers: &[(&str, &str)],
) -> (StatusCode, HeaderMap, Value) {
    let peer: std::net::IpAddr = peer.parse().unwrap();
    let mut req = Request::builder().method(method).uri(uri);
    for (name, value) in headers {
        req = req.header(*name, *value);
    }
    let body = match body {
        None => Body::empty(),
        Some(Value::String(text)) => Body::from(text),
        Some(json) => {
            req = req.header("content-type", "application/json");
            Body::from(json.to_string())
        }
    };
    let mut req = req.body(body).unwrap();
    req.extensions_mut()
        .insert(axum::extract::ConnectInfo(std::net::SocketAddr::new(
            peer, 40000,
        )));
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let headers = resp.headers().clone();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let json = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, headers, json)
}

/// The API as served behind a reverse proxy at 172.18.0.2 that is named in
/// TRUSTED_PROXIES.
fn behind_proxy(pool: Db) -> Router {
    let trusted = rollcall::site::TrustedProxies::parse(Some("172.18.0.0/16")).unwrap();
    routes::api_at(
        state(pool),
        rollcall::site::Site::new(trusted, None, None, ""),
    )
}

const PROXY: &str = "172.18.0.2";

/// `X-Forwarded-For` and `X-Forwarded-Proto` count only from a proxy in
/// TRUSTED_PROXIES. From anyone else they are something the client made up.
#[tokio::test]
async fn forwarded_headers_need_a_trusted_proxy() {
    let app = behind_proxy(test_db().await);
    let creds = |p: &str| Some(json!({ "username": "chris", "password": p }));
    let (status, h, _) = send_from(
        &app,
        PROXY,
        Method::POST,
        "/auth/register",
        creds("correct horse"),
        &[
            ("x-forwarded-for", "203.0.113.7"),
            ("x-forwarded-proto", "https"),
        ],
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let set = h[header::SET_COOKIE].to_str().unwrap();
    assert!(set.contains("; Secure"), "the proxy says https: {set}");
    assert!(set.contains("Path=/;"), "{set}");

    // Through the proxy, each client is counted by the address the proxy saw.
    let via_proxy = |password: &'static str, client: &'static str| {
        let app = app.clone();
        async move {
            // The client can put anything in front; the proxy adds the truth.
            let forwarded = format!("10.9.9.9, {client}");
            send_from(
                &app,
                PROXY,
                Method::POST,
                "/auth/login",
                creds(password),
                &[("x-forwarded-for", &forwarded)],
            )
            .await
        }
    };
    for _ in 0..rollcall::ratelimit::LOGIN_FAILURES {
        let (status, _, _) = via_proxy("wrong password", "203.0.113.7").await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }
    let (status, _, _) = via_proxy("correct horse", "203.0.113.7").await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    let (status, h, _) = via_proxy("correct horse", "203.0.113.8").await;
    assert_eq!(status, StatusCode::OK, "another client isn't held up");
    let set = h[header::SET_COOKIE].to_str().unwrap();
    assert!(!set.contains("Secure"), "nothing said https: {set}");

    // Straight to Rollcall, past the proxy: a new made-up address for every
    // try buys nothing, and neither does claiming https.
    let direct = "192.168.1.50";
    for n in 0..rollcall::ratelimit::LOGIN_FAILURES {
        let made_up = format!("198.51.100.{n}");
        let (status, _, _) = send_from(
            &app,
            direct,
            Method::POST,
            "/auth/login",
            creds("wrong password"),
            &[("x-forwarded-for", &made_up), ("x-real-ip", &made_up)],
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "try {n}");
    }
    let (status, _, _) = send_from(
        &app,
        direct,
        Method::POST,
        "/auth/login",
        creds("correct horse"),
        &[("x-forwarded-for", "198.51.100.200")],
    )
    .await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    // Nor can it use up someone else's tries.
    let (status, _, _) = send_from(
        &app,
        "192.168.1.51",
        Method::POST,
        "/auth/login",
        creds("wrong password"),
        &[("x-forwarded-for", "203.0.113.8")],
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, h, _) = send_from(
        &app,
        "192.168.1.52",
        Method::POST,
        "/auth/login",
        creds("correct horse"),
        &[("x-forwarded-proto", "https")],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let set = h[header::SET_COOKIE].to_str().unwrap();
    assert!(!set.contains("Secure"), "not from the proxy: {set}");

    // A browser on an https page says so itself, whatever is in between.
    let (status, h, _) = send_from(
        &app,
        "192.168.1.53",
        Method::POST,
        "/auth/login",
        creds("correct horse"),
        &[
            ("origin", "https://rollcall.example.com"),
            ("host", "rollcall.example.com"),
        ],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let set = h[header::SET_COOKIE].to_str().unwrap();
    assert!(set.contains("; Secure"), "{set}");
}

/// Failed sign-ins are counted per account too, so a new address for every
/// guess doesn't give unlimited guesses. The account's owner still gets in
/// from where they have signed in before.
#[tokio::test]
async fn one_account_cannot_be_guessed_from_many_addresses() {
    let app = behind_proxy(test_db().await);
    let creds = |u: &str, p: &str| Some(json!({ "username": u, "password": p }));
    for name in ["chris", "sam"] {
        let app = with_registration(&app, name).await;
        assert_eq!(app, StatusCode::CREATED, "{name}");
    }
    let login = |user: &'static str, password: &'static str, client: String| {
        let app = app.clone();
        async move {
            send_from(
                &app,
                PROXY,
                Method::POST,
                "/auth/login",
                creds(user, password),
                &[("x-forwarded-for", &client)],
            )
            .await
        }
    };
    let home = "198.51.100.20".to_string();
    let (status, _, _) = login("chris", "correct horse", home.clone()).await;
    assert_eq!(status, StatusCode::OK);

    for n in 0..rollcall::ratelimit::USERNAME_FAILURES {
        let (status, _, _) = login("Chris", "wrong password", format!("203.0.113.{n}")).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "guess {n}");
    }
    // The next guess is turned away unchecked, even if it is right.
    let (status, h, body) = login("chris", "correct horse", "192.0.2.77".into()).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS, "{body}");
    assert_eq!(body["error"]["code"], "too_many_requests");
    assert!(h.contains_key(header::RETRY_AFTER));
    // Another account is not held up, and Chris still gets in from home.
    let (status, _, _) = login("sam", "correct horse", "192.0.2.77".into()).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _, _) = login("chris", "correct horse", home).await;
    assert_eq!(status, StatusCode::OK);
}

/// Registers `name` through the proxy; the first account turns registration
/// on for the next.
async fn with_registration(app: &Router, name: &str) -> StatusCode {
    let (status, h, _) = send_from(
        app,
        PROXY,
        Method::POST,
        "/auth/register",
        Some(json!({ "username": name, "password": "correct horse" })),
        &[("x-forwarded-for", "198.51.100.1")],
    )
    .await;
    if status == StatusCode::CREATED && name == "chris" {
        let (name, value) = cookie(&h);
        let (on, _, _) = send_from(
            app,
            PROXY,
            Method::PUT,
            "/admin/settings",
            Some(json!({ "registration_enabled": true })),
            &[(name.as_str(), &value)],
        )
        .await;
        assert_eq!(on, StatusCode::OK);
    }
    status
}

/// A page on another site (or another port or subdomain of this one) can't
/// make a signed-in browser change anything, even through the raw-body
/// routes that need no JSON content type. Rollcall's own pages, API tokens
/// and scripts are untouched.
#[tokio::test]
async fn writes_from_another_sites_page_are_refused() {
    let pool = test_db().await;
    let app = routes::api(state(pool));
    let host = ("host", "192.168.1.5:5757");
    let own = ("origin", "http://192.168.1.5:5757");
    let (status, h, _) = send_from(
        &app,
        "192.168.1.9",
        Method::POST,
        "/auth/register",
        Some(json!({ "username": "chris", "password": "correct horse" })),
        &[host, own],
    )
    .await;
    assert_eq!(
        status,
        StatusCode::CREATED,
        "a browser on a plain-HTTP install"
    );
    let (_, session) = cookie(&h);
    let session = ("cookie", session.as_str());
    let csv = "brand,material,color,initial_weight_g\nPolymaker,PLA,Teal,1000\n";

    // What another app on the same host, a sibling subdomain or a stranger's
    // page could make the browser send.
    let pages: [&[(&str, &str)]; 5] = [
        &[("origin", "http://192.168.1.5:8096")],
        &[
            ("origin", "http://evil.example"),
            ("sec-fetch-site", "same-site"),
        ],
        &[
            ("origin", "http://evil.example"),
            ("sec-fetch-site", "cross-site"),
        ],
        &[("sec-fetch-site", "cross-site")],
        &[("origin", "null")],
    ];
    for page in pages {
        for (method, uri, body) in [
            (Method::POST, "/admin/restore", json!("not a backup")),
            (Method::POST, "/spools/import", json!(csv)),
            (
                Method::POST,
                "/prints?name=benchy.gcode",
                json!("; filament used [g] = 12.5\n"),
            ),
            (Method::POST, "/admin/backups", Value::Null),
            (Method::POST, "/locations", json!({ "name": "Shelf" })),
            (
                Method::DELETE,
                "/account/tokens/00000000-0000-0000-0000-000000000000",
                Value::Null,
            ),
            (Method::POST, "/auth/logout", Value::Null),
        ] {
            let mut headers = vec![host, session, ("content-type", "text/plain")];
            headers.extend_from_slice(page);
            let body = (!body.is_null()).then_some(body);
            let (status, _, answer) =
                send_from(&app, "192.168.1.9", method.clone(), uri, body, &headers).await;
            assert_eq!(
                status,
                StatusCode::FORBIDDEN,
                "{method} {uri} {page:?}: {answer}"
            );
            assert_eq!(answer["error"]["code"], "forbidden", "{answer}");
        }
        // Reading is not refused: the browser keeps the answer from the page.
        let mut headers = vec![host, session];
        headers.extend_from_slice(page);
        let (status, _, _) =
            send_from(&app, "192.168.1.9", Method::GET, "/spools", None, &headers).await;
        assert_eq!(status, StatusCode::OK, "{page:?}");
    }
    let (_, _, me) = send_from(
        &app,
        "192.168.1.9",
        Method::GET,
        "/auth/status",
        None,
        &[session],
    )
    .await;
    assert_eq!(me["user"]["username"], "chris", "still signed in");
    let (_, _, spools) = send_from(
        &app,
        "192.168.1.9",
        Method::GET,
        "/spools",
        None,
        &[session],
    )
    .await;
    assert_eq!(spools.as_array().unwrap().len(), 0, "nothing was imported");
    let (_, _, prints) = send_from(
        &app,
        "192.168.1.9",
        Method::GET,
        "/prints",
        None,
        &[session],
    )
    .await;
    assert_eq!(prints.as_array().unwrap().len(), 0, "{prints}");

    // Rollcall's own pages: with Origin alone (plain HTTP), with the
    // browser's verdict (HTTPS and localhost), behind a proxy that changes
    // Host, and from a browser too old to send either.
    let pages: [&[(&str, &str)]; 4] = [
        &[host, own],
        &[host, own, ("sec-fetch-site", "same-origin")],
        &[
            ("host", "rollcall:8080"),
            ("origin", "https://rollcall.example.com"),
            ("sec-fetch-site", "same-origin"),
        ],
        &[host],
    ];
    for (n, page) in pages.into_iter().enumerate() {
        let mut headers = vec![session];
        headers.extend_from_slice(page);
        let (status, _, answer) = send_from(
            &app,
            "192.168.1.9",
            Method::POST,
            "/locations",
            Some(json!({ "name": format!("Shelf {n}") })),
            &headers,
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{page:?}: {answer}");
    }
    let mut headers = vec![host, own, session, ("content-type", "text/csv")];
    let (status, _, answer) = send_from(
        &app,
        "192.168.1.9",
        Method::POST,
        "/spools/import",
        Some(json!(csv)),
        &headers,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{answer}");

    // An API token is not something a browser sends by itself, so the
    // slicer script, an MCP client or the scale work from anywhere.
    headers.truncate(3);
    let (status, _, token) = send_from(
        &app,
        "192.168.1.9",
        Method::POST,
        "/account/tokens",
        Some(json!({ "name": "Slicer" })),
        &headers,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{token}");
    let bearer = format!("Bearer {}", token["secret"].as_str().unwrap());
    for extra in [
        vec![],
        vec![
            ("origin", "http://evil.example"),
            ("sec-fetch-site", "cross-site"),
        ],
    ] {
        let mut headers = vec![("authorization", bearer.as_str())];
        headers.extend(extra);
        let (status, _, answer) = send_from(
            &app,
            "203.0.113.50",
            Method::POST,
            "/prints?name=benchy.gcode",
            Some(json!("; filament used [g] = 12.5\n")),
            &headers,
        )
        .await;
        assert!(status.is_success(), "{headers:?}: {status} {answer}");
    }
    // Anything else in Authorization doesn't stand in for a token.
    let (status, _, _) = send_from(
        &app,
        "192.168.1.9",
        Method::POST,
        "/locations",
        Some(json!({ "name": "Basic" })),
        &[
            host,
            session,
            ("authorization", "Basic Y2hyaXM6eA=="),
            ("origin", "http://evil.example"),
        ],
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

/// With PUBLIC_URL and CORS_ORIGIN set, pages at those addresses are
/// Rollcall's own wherever the request seems to arrive.
#[tokio::test]
async fn the_public_address_is_always_rollcalls_own() {
    let pool = test_db().await;
    let site = rollcall::site::Site::new(
        Default::default(),
        Some("https://example.com/rollcall"),
        Some("http://localhost:5173"),
        "/rollcall",
    );
    let app = routes::api_at(state(pool), site);
    let old_browser = [("host", "rollcall:8080"), ("origin", "https://example.com")];
    let (status, h, _) = send_from(
        &app,
        "172.18.0.2",
        Method::POST,
        "/auth/register",
        Some(json!({ "username": "chris", "password": "correct horse" })),
        &old_browser,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    // The cookie stays under the base path, and one from before that is dropped.
    let set: Vec<&str> = h
        .get_all(header::SET_COOKIE)
        .iter()
        .map(|v| v.to_str().unwrap())
        .collect();
    assert_eq!(set.len(), 2, "{set:?}");
    assert!(
        set[0].contains("Path=/rollcall;") && set[0].contains("; Secure"),
        "{set:?}"
    );
    assert!(set[0].contains("Max-Age=2592000"), "{set:?}");
    assert!(
        set[1].starts_with("rollcall_session=;") && set[1].contains("Path=/;"),
        "{set:?}"
    );
    assert!(set[1].contains("Max-Age=0"), "{set:?}");
    let (_, session) = cookie(&h);
    let session = ("cookie", session.as_str());

    for (page, expected) in [
        (vec![("origin", "https://example.com")], StatusCode::CREATED),
        (
            vec![
                ("origin", "http://localhost:5173"),
                ("sec-fetch-site", "same-site"),
            ],
            StatusCode::CREATED,
        ),
        (
            vec![("origin", "https://example.org")],
            StatusCode::FORBIDDEN,
        ),
        (
            vec![("origin", "http://example.com")],
            StatusCode::FORBIDDEN,
        ),
    ] {
        let mut headers = vec![("host", "rollcall:8080"), session];
        headers.extend(page.clone());
        let (status, _, answer) = send_from(
            &app,
            "172.18.0.2",
            Method::POST,
            "/locations",
            Some(json!({ "name": format!("{page:?}") })),
            &headers,
        )
        .await;
        assert_eq!(status, expected, "{page:?}: {answer}");
    }
    // With an https public address, a client that says nothing gets a
    // Secure cookie; signing out clears both paths as well.
    let (status, h, _) = send_from(
        &app,
        "172.18.0.2",
        Method::POST,
        "/auth/login",
        Some(json!({ "username": "chris", "password": "correct horse" })),
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(h[header::SET_COOKIE].to_str().unwrap().contains("; Secure"));
    let (status, h, _) = send_from(
        &app,
        "172.18.0.2",
        Method::POST,
        "/auth/logout",
        None,
        &[session],
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let cleared: Vec<&str> = h
        .get_all(header::SET_COOKIE)
        .iter()
        .map(|v| v.to_str().unwrap())
        .collect();
    assert_eq!(cleared.len(), 2, "{cleared:?}");
    assert!(
        cleared.iter().all(|c| c.contains("Max-Age=0")),
        "{cleared:?}"
    );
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

#[tokio::test]
async fn local_network_addresses_for_non_admins() {
    let pool = test_db().await;
    let shared = state(pool.clone());
    let (admin, _) = as_user_in(shared.clone(), "admin").await;
    let (sam, _) = as_user_in(shared, "sam").await;
    let ntfy = |url: &str| Some(json!({ "kind": "ntfy", "name": "Phone", "url": url }));

    // On by default: anyone can use the local network.
    let (_, settings) = call(&admin, Method::GET, "/admin/settings", None).await;
    assert_eq!(settings["local_network_for_all"], true);
    let (status, local) = call(
        &sam,
        Method::POST,
        "/notifications/channels",
        ntfy("http://192.168.1.5/rollcall"),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{local}");

    // The machine Rollcall runs on and link-local addresses (where cloud
    // metadata lives) are an admin's only, whatever that setting says.
    let (_, printer) = call(
        &sam,
        Method::POST,
        "/printers",
        Some(json!({ "name": "Voron" })),
    )
    .await;
    let connection = format!("/printers/{}/connection", printer["id"].as_str().unwrap());
    let moonraker =
        |host: &str| Some(json!({ "kind": "moonraker", "host": host, "enabled": false }));
    for own in [
        "http://127.0.0.1:8080/x",
        "http://localhost/x",
        "http://[::1]:8080/x",
        "http://169.254.169.254/latest/meta-data/",
        "http://[fe80::1]/x",
        "http://0.0.0.0:8080/x",
        "http://[::ffff:127.0.0.1]/x",
        "http://2130706433/x",
    ] {
        let (status, body) = call(&sam, Method::POST, "/notifications/channels", ntfy(own)).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{own}: {body}");
        assert!(
            body["error"]["message"]
                .as_str()
                .unwrap()
                .contains("Only an admin"),
            "{own}: {body}"
        );
        let id = local["id"].as_str().unwrap();
        let (status, _) = call(
            &sam,
            Method::PUT,
            &format!("/notifications/channels/{id}"),
            ntfy(own),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{own}");
    }
    for own in [
        "127.0.0.1",
        "localhost:7125",
        "::1",
        "169.254.169.254",
        "[fe80::1]:7125",
    ] {
        let (status, body) = call(&sam, Method::PUT, &connection, moonraker(own)).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{own}: {body}");
    }
    let (status, body) = call(&sam, Method::PUT, &connection, moonraker("192.168.1.50")).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = call(
        &admin,
        Method::POST,
        "/notifications/channels",
        ntfy("http://127.0.0.1:8080/x"),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "admins can: {body}");
    // One saved before this was refused doesn't send either.
    let own = rollcall::db::new_id();
    pool.run(
        rollcall::db::q(
            "INSERT INTO notification_channels \
                 (id, owner_id, kind, name, url, on_low_stock, on_print_pending, \
                  on_drying_due, enabled, created_at) \
             SELECT $1, owner_id, 'webhook', 'Old', 'http://127.0.0.1:9/hook', \
                    on_low_stock, on_print_pending, on_drying_due, enabled, created_at \
             FROM notification_channels WHERE id = $2",
        )
        .bind(own)
        .bind(local["id"].as_str().unwrap().parse::<uuid::Uuid>().unwrap()),
    )
    .await
    .unwrap();
    let (status, body) = call(
        &sam,
        Method::POST,
        &format!("/notifications/channels/{own}/test"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
    assert!(
        body["error"]["message"]
            .as_str()
            .unwrap()
            .contains("only an admin"),
        "{body}"
    );

    // Turned off, only for that: registration stays as it was.
    let (status, settings) = call(
        &admin,
        Method::PUT,
        "/admin/settings",
        Some(json!({ "local_network_for_all": false })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(settings["local_network_for_all"], false);
    assert_eq!(settings["registration_enabled"], false);
    let (status, _) = call(
        &sam,
        Method::POST,
        "/notifications/channels",
        ntfy("http://printer.lan/x"),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = call(
        &sam,
        Method::POST,
        "/notifications/channels",
        ntfy("http://[::1]:8080/x"),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = call(
        &sam,
        Method::POST,
        "/notifications/channels",
        ntfy("https://8.8.8.8/x"),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let (status, _) = call(
        &admin,
        Method::POST,
        "/notifications/channels",
        ntfy("http://192.168.1.5/x"),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "admins always can");

    // The channel saved before doesn't send any more.
    let id = local["id"].as_str().unwrap();
    let (status, body) = call(
        &sam,
        Method::POST,
        &format!("/notifications/channels/{id}/test"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert!(
        body["error"]["message"]
            .as_str()
            .unwrap()
            .contains("local network"),
        "{body}"
    );
}

/// The API signed in as a new account (the first one made is the admin).
async fn as_user(pool: &Db, username: &str) -> (Router, String) {
    as_user_in(state(pool.clone()), username).await
}

/// Like `as_user`, sharing `state` (and its live updates) with other accounts.
async fn as_user_in(state: AppState, username: &str) -> (Router, String) {
    let pool = &state.pool;
    let hash = rollcall::auth::hash_password("test password")
        .await
        .unwrap();
    let user = rollcall::repo::accounts::create_user(pool, username, &hash, true)
        .await
        .unwrap();
    let secret = rollcall::auth::new_secret();
    rollcall::repo::accounts::create_token(
        pool,
        user.id,
        "tests",
        &rollcall::auth::hash_secret(&secret),
    )
    .await
    .unwrap();
    let bearer = HeaderValue::from_str(&format!("Bearer {secret}")).unwrap();
    let id = user.id.to_string();
    let app = routes::api(state).layer(axum::middleware::map_request(
        move |mut req: Request<Body>| {
            let bearer = bearer.clone();
            async move {
                req.headers_mut().insert(header::AUTHORIZATION, bearer);
                req
            }
        },
    ));
    (app, id)
}

#[tokio::test]
async fn update_status_for_admins() {
    let pool = test_db().await;
    let (admin, _) = as_user(&pool, "alice").await;
    let (other, _) = as_user(&pool, "bob").await;
    let (status, update) = call(&admin, Method::GET, "/update", None).await;
    assert_eq!(status, StatusCode::OK, "{update}");
    // A test build doesn't know its commit, so it doesn't check.
    assert_eq!(update["checking"], false);
    assert!(update["newer"].is_null());
    let (status, _) = call(&other, Method::GET, "/update", None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn nested_locations_and_activity() {
    let pool = test_db().await;
    let (alice, _) = as_user(&pool, "alice").await;
    let (bob, _) = as_user(&pool, "bob").await;
    let post = |name: &str, extra: Value| {
        let mut body = json!({ "name": name, "kind": "shelf" });
        body.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        body
    };
    let (_, garage) = call(
        &alice,
        Method::POST,
        "/locations",
        Some(post("Garage", json!({}))),
    )
    .await;
    let garage_id = garage["id"].as_str().unwrap().to_string();
    let (status, bx) = call(
        &alice,
        Method::POST,
        "/locations",
        Some(post(
            "Dry box",
            json!({ "parent_id": garage_id, "capacity": 2 }),
        )),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{bx}");
    assert_eq!(bx["parent_id"], garage_id.as_str());
    assert_eq!(bx["capacity"], 2);
    assert_eq!(bx["spools_here"], 0);
    let box_id = bx["id"].as_str().unwrap().to_string();
    // No loops, no zero capacity, and only your own locations as parents.
    let (status, _) = call(
        &alice,
        Method::PUT,
        &format!("/locations/{garage_id}"),
        Some(post("Garage", json!({ "parent_id": box_id }))),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = call(
        &alice,
        Method::POST,
        "/locations",
        Some(post("Bin", json!({ "capacity": 0 }))),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = call(
        &bob,
        Method::POST,
        "/locations",
        Some(post("Mine", json!({ "parent_id": garage_id }))),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // Two rolls in the box fill it.
    let mut body = new_spool("Red", "#ff0000", 0.0);
    body.as_object_mut().unwrap().remove("remaining_weight_g");
    body["initial_weight_g"] = json!(2000);
    body["spool_count"] = json!(2);
    body["location_id"] = json!(box_id);
    let (_, red) = call(&alice, Method::POST, "/spools", Some(body)).await;
    let red_id = red["id"].as_str().unwrap().to_string();
    let (_, locs) = call(&alice, Method::GET, "/locations", None).await;
    let find = |locs: &Value, id: &str| {
        locs.as_array()
            .unwrap()
            .iter()
            .find(|l| l["id"] == id)
            .unwrap()
            .clone()
    };
    assert_eq!(find(&locs, &box_id)["spools_here"], 2);
    assert_eq!(find(&locs, &garage_id)["spools_here"], 0);
    // Filtering by the garage finds what's in the box on it.
    let (_, list) = call(
        &alice,
        Method::GET,
        &format!("/spools?location_id={garage_id}"),
        None,
    )
    .await;
    assert_eq!(list.as_array().unwrap().len(), 1, "{list}");

    // Moving, weighing and deleting all show in the feed, with who did it.
    let edit = json!({
        "filament_id": red["filament_id"], "status": "sealed", "initial_weight_g": 2000,
        "currency": "USD", "spool_count": 2, "location_id": garage_id
    });
    let (status, moved) = call(
        &alice,
        Method::PUT,
        &format!("/spools/{red_id}"),
        Some(edit),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{moved}");
    call(
        &alice,
        Method::POST,
        &format!("/spools/{red_id}/weight"),
        Some(json!({ "kind": "quick_adjust", "delta_g": -25 })),
    )
    .await;
    let (_, feed) = call(&alice, Method::GET, "/activity", None).await;
    let feed = feed.as_array().unwrap().clone();
    let actions: Vec<&str> = feed.iter().map(|a| a["action"].as_str().unwrap()).collect();
    assert_eq!(actions, ["weight", "moved", "added"], "{feed:?}");
    assert_eq!(feed[0]["actor_username"], "alice");
    assert_eq!(feed[0]["by_me"], true);
    assert_eq!(feed[0]["spool_id"], red_id.as_str());
    assert!(
        feed[0]["detail"].as_str().unwrap().contains("−25 g"),
        "{}",
        feed[0]
    );
    assert_eq!(feed[1]["detail"], "Dry box → Garage");
    // Paging back.
    let (_, older) = call(
        &alice,
        Method::GET,
        &format!(
            "/activity?before={}&limit=1",
            feed[0]["id"].as_str().unwrap()
        ),
        None,
    )
    .await;
    assert_eq!(older.as_array().unwrap().len(), 1);
    assert_eq!(older[0]["action"], "moved");
    // Bob sees none of it until the garage is shared with him.
    let (_, none) = call(&bob, Method::GET, "/activity", None).await;
    assert_eq!(none, json!([]));
    call(
        &alice,
        Method::PUT,
        &format!("/locations/{garage_id}/shares"),
        Some(json!({ "username": "bob", "access": "edit" })),
    )
    .await;
    call(
        &bob,
        Method::POST,
        &format!("/spools/{red_id}/weight"),
        Some(json!({ "kind": "quick_adjust", "delta_g": -5 })),
    )
    .await;
    let (_, feed) = call(&alice, Method::GET, "/activity?limit=1", None).await;
    assert_eq!(feed[0]["actor_username"], "bob");
    assert_eq!(feed[0]["by_me"], false);
    let (_, feed) = call(&bob, Method::GET, "/activity", None).await;
    assert_eq!(feed.as_array().unwrap().len(), 4, "{feed}");
    assert_eq!(feed[1]["owner_username"], "alice");
    // The box's parent isn't shared with Bob... the garage is, and has no parent.
    let (_, locs) = call(&bob, Method::GET, "/locations", None).await;
    assert_eq!(locs.as_array().unwrap().len(), 1);

    // Deleting the garage lifts the box to the top.
    let (status, _) = call(&alice, Method::DELETE, &format!("/spools/{red_id}"), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, feed) = call(&alice, Method::GET, "/activity?limit=1", None).await;
    assert_eq!(feed[0]["action"], "deleted");
    assert!(feed[0]["spool_id"].is_null());
    let (status, _) = call(
        &alice,
        Method::DELETE,
        &format!("/locations/{garage_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, locs) = call(&alice, Method::GET, "/locations", None).await;
    assert!(find(&locs, &box_id)["parent_id"].is_null());
}

#[tokio::test]
async fn separate_inventories_and_shared_locations() {
    let pool = test_db().await;
    // Data from before accounts belongs to the first account.
    pool.run(
        rollcall::db::q(
            "INSERT INTO locations (id, name, kind, created_at, updated_at) \
             VALUES ($1, 'Old shelf', 'shelf', $2, $2)",
        )
        .bind(rollcall::db::new_id())
        .bind(rollcall::db::now()),
    )
    .await
    .unwrap();
    let (alice, _) = as_user(&pool, "alice").await;
    let (bob, bob_id) = as_user(&pool, "bob").await;
    let (_, locs) = call(&alice, Method::GET, "/locations", None).await;
    assert_eq!(locs[0]["name"], "Old shelf");
    assert_eq!(locs[0]["access"], "owner");
    let (_, locs) = call(&bob, Method::GET, "/locations", None).await;
    assert_eq!(locs.as_array().unwrap().len(), 0);

    // Alice's spool in her location is invisible to Bob.
    let (_, shelf) = call(
        &alice,
        Method::POST,
        "/locations",
        Some(json!({ "name": "Shelf", "kind": "shelf" })),
    )
    .await;
    let shelf_id = shelf["id"].as_str().unwrap().to_string();
    let mut body = new_spool("Black", "000", 800.0);
    body["location_id"] = json!(shelf_id);
    body["label_code"] = json!("R-1");
    let (status, spool) = call(&alice, Method::POST, "/spools", Some(body)).await;
    assert_eq!(status, StatusCode::CREATED, "{spool}");
    assert_eq!(spool["access"], "owner");
    assert!(spool["owner_username"].is_null());
    let spool_uri = format!("/spools/{}", spool["id"].as_str().unwrap());
    let filament_id = spool["filament_id"].as_str().unwrap().to_string();

    let (_, list) = call(&bob, Method::GET, "/spools", None).await;
    assert_eq!(list.as_array().unwrap().len(), 0);
    let (status, _) = call(&bob, Method::GET, &spool_uri, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = call(
        &bob,
        Method::GET,
        &format!("/filaments/{filament_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (_, stats) = call(&bob, Method::GET, "/stats", None).await;
    assert_eq!(stats["spools_in_stock"], 0);

    // Bob's own copy of the same filament and label code is his own.
    let mut body = new_spool("Black", "000", 500.0);
    body["label_code"] = json!("R-1");
    let (status, bobs) = call(&bob, Method::POST, "/spools", Some(body)).await;
    assert_eq!(status, StatusCode::CREATED, "{bobs}");
    assert_ne!(bobs["filament_id"].as_str().unwrap(), filament_id);
    let (status, _) = call(
        &bob,
        Method::PUT,
        &format!("/filaments/{filament_id}"),
        Some(json!({ "brand_name": "x", "material_code": "PLA", "color_name": "x" })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let mut body = new_spool("White", "fff", 500.0);
    body["location_id"] = json!(shelf_id);
    let (status, _) = call(&bob, Method::POST, "/spools", Some(body)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "not his location");

    // Shared to view: Bob sees the spool but can't change it.
    let shares = format!("/locations/{shelf_id}/shares");
    let (status, _) = call(
        &alice,
        Method::PUT,
        &shares,
        Some(json!({ "username": "nobody", "access": "view" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, list) = call(
        &alice,
        Method::PUT,
        &shares,
        Some(json!({ "username": "BOB", "access": "view" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{list}");
    assert_eq!(list[0]["username"], "bob");
    let (status, _) = call(&bob, Method::GET, &shares, None).await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "only the owner sees the shares"
    );
    let (_, locs) = call(&bob, Method::GET, "/locations", None).await;
    assert_eq!(locs[0]["name"], "Shelf");
    assert_eq!(locs[0]["access"], "view");
    assert_eq!(locs[0]["owner_username"], "alice");
    let (_, locs) = call(&alice, Method::GET, "/locations", None).await;
    let shelf = locs
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["name"] == "Shelf")
        .unwrap();
    assert_eq!(shelf["share_count"], 1);

    let (status, seen) = call(&bob, Method::GET, &spool_uri, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(seen["access"], "view");
    assert_eq!(seen["owner_username"], "alice");
    let (_, list) = call(&bob, Method::GET, "/spools", None).await;
    assert_eq!(list.as_array().unwrap().len(), 2);
    let (_, stats) = call(&bob, Method::GET, "/stats", None).await;
    assert_eq!(stats["spools_in_stock"], 2);
    let (status, _) = call(
        &bob,
        Method::GET,
        &format!("/filaments/{filament_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = call(
        &bob,
        Method::GET,
        &format!("/filaments/{filament_id}/tuned"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let deduct = json!({ "kind": "quick_adjust", "delta_g": -10 });
    let (status, _) = call(
        &bob,
        Method::POST,
        &format!("{spool_uri}/weight"),
        Some(deduct.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = call(
        &bob,
        Method::POST,
        &format!("{spool_uri}/humidity"),
        Some(json!({ "humidity_pct": 30 })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = call(
        &bob,
        Method::GET,
        &format!("/photos?spool_id={}", spool["id"].as_str().unwrap()),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // Shared to edit: Bob can use and add spools there; they stay Alice's.
    call(
        &alice,
        Method::PUT,
        &shares,
        Some(json!({ "username": "bob", "access": "edit" })),
    )
    .await;
    let (status, change) = call(
        &bob,
        Method::POST,
        &format!("{spool_uri}/weight"),
        Some(deduct),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{change}");
    assert_eq!(change["spool"]["remaining_weight_g"], 790.0);
    let mut body = new_spool("White", "fff", 500.0);
    body["location_id"] = json!(shelf_id);
    let (status, added) = call(&bob, Method::POST, "/spools", Some(body)).await;
    assert_eq!(status, StatusCode::CREATED, "{added}");
    assert_eq!(added["access"], "edit");
    assert_eq!(added["owner_username"], "alice");
    let (status, mine) = call(
        &alice,
        Method::GET,
        &format!("/spools/{}", added["id"].as_str().unwrap()),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(mine["access"], "owner");

    let (_, current) = call(&bob, Method::GET, &spool_uri, None).await;
    let mut edit = current.clone();
    edit["location_id"] = Value::Null;
    let (status, _) = call(&bob, Method::PUT, &spool_uri, Some(edit)).await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "can't take it out of the share"
    );
    let mut edit = current.clone();
    let (_, bob_box) = call(
        &bob,
        Method::POST,
        "/locations",
        Some(json!({ "name": "Bob's box" })),
    )
    .await;
    edit["location_id"] = bob_box["id"].clone();
    edit["notes"] = json!("used by Bob");
    let (status, saved) = call(&bob, Method::PUT, &spool_uri, Some(edit)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{saved}");
    let mut edit = current.clone();
    edit["notes"] = json!("used by Bob");
    let (status, saved) = call(&bob, Method::PUT, &spool_uri, Some(edit)).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["notes"], "used by Bob");
    let (status, _) = call(&bob, Method::DELETE, &spool_uri, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Settings are per account.
    call(
        &bob,
        Method::PUT,
        "/settings",
        Some(json!({ "low_stock_threshold_g": 900, "default_currency": "EUR" })),
    )
    .await;
    let (_, a) = call(&alice, Method::GET, "/settings", None).await;
    assert_eq!(a["low_stock_threshold_g"], 200.0);
    assert_eq!(a["default_currency"], "USD");

    // Bob can leave; Alice can stop sharing.
    let (status, _) = call(&bob, Method::DELETE, &format!("{shares}/{bob_id}"), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = call(&bob, Method::GET, &spool_uri, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    call(
        &alice,
        Method::PUT,
        &shares,
        Some(json!({ "username": "bob", "access": "view" })),
    )
    .await;
    let (status, _) = call(&alice, Method::DELETE, &format!("{shares}/{bob_id}"), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, list) = call(&bob, Method::GET, "/spools", None).await;
    assert_eq!(list.as_array().unwrap().len(), 1);
}

/// A share on one location says nothing about the owner's other spools:
/// with an edit share on the dry box, a spool on the unshared shelf can be
/// neither read nor changed.
#[tokio::test]
async fn a_share_reaches_only_its_own_location() {
    let pool = test_db().await;
    let (alice, _) = as_user(&pool, "alice").await;
    let (bob, _) = as_user(&pool, "bob").await;
    let mut places = Vec::new();
    for name in ["Dry box", "Shelf"] {
        let (status, l) = call(
            &alice,
            Method::POST,
            "/locations",
            Some(json!({ "name": name })),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{l}");
        places.push(l["id"].as_str().unwrap().to_string());
    }
    let (dry_box, shelf) = (&places[0], &places[1]);
    let mut body = new_spool("Black", "000", 570.0);
    body["location_id"] = json!(shelf);
    body["label_code"] = json!("PRIVATE-1");
    let (status, private) = call(&alice, Method::POST, "/spools", Some(body)).await;
    assert_eq!(status, StatusCode::CREATED, "{private}");
    let private_id = private["id"].as_str().unwrap().to_string();
    let uri = format!("/spools/{private_id}");
    // One with no location at all, and one Bob may really use.
    let (_, loose) = call(
        &alice,
        Method::POST,
        "/spools",
        Some(new_spool("Grey", "888", 400.0)),
    )
    .await;
    let loose_uri = format!("/spools/{}", loose["id"].as_str().unwrap());
    let mut body = new_spool("White", "fff", 900.0);
    body["location_id"] = json!(dry_box);
    let (_, lent) = call(&alice, Method::POST, "/spools", Some(body)).await;
    let lent_uri = format!("/spools/{}", lent["id"].as_str().unwrap());
    let (_, field) = call(
        &alice,
        Method::POST,
        "/custom-fields",
        Some(json!({ "name": "Shelf row", "kind": "text" })),
    )
    .await;
    let field_id = field["id"].as_str().unwrap().to_string();

    let (status, _) = call(
        &alice,
        Method::PUT,
        &format!("/locations/{dry_box}/shares"),
        Some(json!({ "username": "bob", "access": "edit" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // The share works where it was given.
    let deduct = json!({ "kind": "quick_adjust", "delta_g": -1 });
    let (status, change) = call(
        &bob,
        Method::POST,
        &format!("{lent_uri}/weight"),
        Some(deduct.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{change}");
    let (_, list) = call(&bob, Method::GET, "/spools", None).await;
    assert_eq!(list.as_array().unwrap().len(), 1, "{list}");

    // Everything else of Alice's is not there for Bob: reads first.
    for path in [
        uri.clone(),
        format!("{uri}/weight-events"),
        format!("{uri}/humidity"),
        format!("{uri}/duplicates"),
        format!("/photos?spool_id={private_id}"),
        loose_uri.clone(),
    ] {
        let (status, body) = call(&bob, Method::GET, &path, None).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "GET {path}: {body}");
    }

    // ... then every way of changing a spool.
    let mut edit = private.clone();
    edit["notes"] = json!("Bob was here");
    let writes = [
        (Method::POST, format!("{uri}/weight"), Some(deduct.clone())),
        (
            Method::POST,
            format!("{uri}/weight"),
            Some(json!({ "kind": "print", "delta_g": -5, "print_name": "Benchy" })),
        ),
        (
            Method::POST,
            format!("{uri}/weight"),
            Some(json!({ "kind": "weigh_in", "gross_reading_g": 300 })),
        ),
        (Method::PUT, uri.clone(), Some(edit)),
        (
            Method::PUT,
            format!("{uri}/favorite"),
            Some(json!({ "favorite": true })),
        ),
        (
            Method::POST,
            format!("{uri}/humidity"),
            Some(json!({ "humidity_pct": 30 })),
        ),
        (
            Method::PUT,
            format!("{uri}/custom"),
            Some(json!({ field_id.as_str(): "B2" })),
        ),
        (Method::POST, format!("{uri}/split"), None),
        (
            Method::POST,
            format!("{uri}/merge"),
            Some(json!({ "spool_ids": [loose["id"]] })),
        ),
        (Method::DELETE, format!("{uri}/printer-tag"), None),
        (
            Method::POST,
            "/spools/scale".to_string(),
            Some(json!({ "spool": private_id, "weight_g": 300 })),
        ),
        (
            Method::POST,
            "/spools/scale".to_string(),
            Some(json!({ "spool": "PRIVATE-1", "weight_g": 300 })),
        ),
        (Method::DELETE, uri.clone(), None),
        (
            Method::POST,
            format!("{loose_uri}/weight"),
            Some(deduct.clone()),
        ),
        (Method::DELETE, loose_uri.clone(), None),
    ];
    for (method, path, body) in writes {
        let (status, answer) = call(&bob, method.clone(), &path, body).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{method} {path}: {answer}");
    }
    let png: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR fake png body";
    let (status, answer) =
        upload(&bob, &[("spool_id", &private_id)], Some(("mine.png", png))).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{answer}");
    let (status, answer) = call(
        &bob,
        Method::POST,
        "/spools/batch",
        Some(json!({ "ids": [private_id], "action": "favorite", "favorite": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    assert_eq!(answer["changed"], 0, "{answer}");

    // Nothing moved: same weight, no history, no star, no notes, no photo.
    let (status, now) = call(&alice, Method::GET, &uri, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(now["remaining_weight_g"], 570.0);
    assert_eq!(now["favorite"], false);
    assert_eq!(now["updated_at"], private["updated_at"]);
    assert!(now["notes"].is_null(), "{now}");
    let (_, events) = call(&alice, Method::GET, &format!("{uri}/weight-events"), None).await;
    assert!(
        events
            .as_array()
            .unwrap()
            .iter()
            .all(|e| e["kind"] == "initial"),
        "{events}"
    );
    let (_, readings) = call(&alice, Method::GET, &format!("{uri}/humidity"), None).await;
    assert_eq!(readings.as_array().unwrap().len(), 0);
    let (_, photos) = call(
        &alice,
        Method::GET,
        &format!("/photos?spool_id={private_id}"),
        None,
    )
    .await;
    assert_eq!(photos.as_array().unwrap().len(), 0);
    let (_, still) = call(&alice, Method::GET, &loose_uri, None).await;
    assert_eq!(still["remaining_weight_g"], 400.0);
}

#[tokio::test]
async fn a_viewer_gets_no_prices_and_stats_tell_shared_from_own() {
    let pool = test_db().await;
    let (alice, _) = as_user(&pool, "alice").await;
    let (bob, _) = as_user(&pool, "bob").await;
    let (carol, _) = as_user(&pool, "carol").await;
    let (_, shelf) = call(
        &alice,
        Method::POST,
        "/locations",
        Some(json!({ "name": "Shelf", "kind": "shelf" })),
    )
    .await;
    let shelf_id = shelf["id"].as_str().unwrap().to_string();
    let mut body = new_spool("Black", "000", 800.0);
    body["location_id"] = json!(shelf_id);
    body["discounted"] = json!(true);
    body["discount_note"] = json!("Black Friday");
    body["vendor"] = json!("the shop");
    // Two spools in one entry: both count.
    body["spool_count"] = json!(2);
    body["initial_weight_g"] = json!(2000);
    body["remaining_weight_g"] = json!(1800);
    let (status, spool) = call(&alice, Method::POST, "/spools", Some(body)).await;
    assert_eq!(status, StatusCode::CREATED, "{spool}");
    assert_eq!(spool["purchase_price"], 19.99);
    let uri = format!("/spools/{}", spool["id"].as_str().unwrap());
    let shares = format!("/locations/{shelf_id}/shares");
    for (who, access) in [("bob", "view"), ("carol", "edit")] {
        let (status, _) = call(
            &alice,
            Method::PUT,
            &shares,
            Some(json!({ "username": who, "access": access })),
        )
        .await;
        assert!(status.is_success());
    }

    // Looking only: what Alice paid is not Bob's to see, in the list or alone.
    let (_, seen) = call(&bob, Method::GET, &uri, None).await;
    assert_eq!(seen["access"], "view");
    assert_eq!(seen["owner_username"], "alice");
    assert!(seen["purchase_price"].is_null(), "{seen}");
    assert_eq!(seen["discounted"], false);
    assert!(seen["discount_note"].is_null());
    assert_eq!(seen["remaining_weight_g"], 1800.0);
    let (_, list) = call(&bob, Method::GET, "/spools", None).await;
    assert!(list[0]["purchase_price"].is_null(), "{list}");
    // Someone who may edit it sends the whole spool back, price included.
    let (_, seen) = call(&carol, Method::GET, &uri, None).await;
    assert_eq!(seen["access"], "edit");
    assert_eq!(seen["purchase_price"], 19.99);
    assert_eq!(seen["discount_note"], "Black Friday");
    // And Alice still sees her own.
    let (_, own) = call(&alice, Method::GET, &uri, None).await;
    assert_eq!(own["purchase_price"], 19.99);

    // The totals say how much of what Bob sees is someone else's.
    let (_, stats) = call(&bob, Method::GET, "/stats", None).await;
    assert_eq!(stats["spools_in_stock"], 2);
    assert_eq!(stats["shared_spools_in_stock"], 2);
    assert_eq!(stats["remaining_kg"], 1.8);
    assert_eq!(stats["shared_remaining_kg"], 1.8);
    call(
        &bob,
        Method::POST,
        "/spools",
        Some(new_spool("White", "fff", 500.0)),
    )
    .await;
    let (_, stats) = call(&bob, Method::GET, "/stats", None).await;
    assert_eq!(stats["spools_in_stock"], 3);
    assert_eq!(stats["shared_spools_in_stock"], 2);
    assert_eq!(stats["remaining_kg"], 2.3);
    assert_eq!(stats["shared_remaining_kg"], 1.8);
    let (_, stats) = call(&alice, Method::GET, "/stats", None).await;
    assert_eq!(stats["spools_in_stock"], 2);
    assert_eq!(stats["shared_spools_in_stock"], 0);
    assert_eq!(stats["shared_remaining_kg"], 0.0);
}

/// Several shares at different levels: each spool is judged by the share on
/// its own location, whichever was made first.
#[tokio::test]
async fn each_share_keeps_its_own_level() {
    let pool = test_db().await;
    let (alice, _) = as_user(&pool, "alice").await;
    let (carol, _) = as_user(&pool, "carol").await;
    let (bob, _) = as_user(&pool, "bob").await;
    let deduct = json!({ "kind": "quick_adjust", "delta_g": -10 });

    // In both orders: view then edit from Alice, edit then view from Carol.
    for (owner, levels) in [(&alice, ["view", "edit"]), (&carol, ["edit", "view"])] {
        let mut spools = Vec::new();
        for (i, level) in levels.iter().enumerate() {
            let (_, place) = call(
                owner,
                Method::POST,
                "/locations",
                Some(json!({ "name": format!("Box {i}") })),
            )
            .await;
            let place_id = place["id"].as_str().unwrap();
            let mut body = new_spool("Black", "000", 800.0);
            body["location_id"] = json!(place_id);
            let (status, spool) = call(owner, Method::POST, "/spools", Some(body)).await;
            assert_eq!(status, StatusCode::CREATED, "{spool}");
            let (status, _) = call(
                owner,
                Method::PUT,
                &format!("/locations/{place_id}/shares"),
                Some(json!({ "username": "bob", "access": level })),
            )
            .await;
            assert_eq!(status, StatusCode::OK);
            spools.push((format!("/spools/{}", spool["id"].as_str().unwrap()), *level));
        }
        for (uri, level) in spools {
            let (status, seen) = call(&bob, Method::GET, &uri, None).await;
            assert_eq!(status, StatusCode::OK, "{seen}");
            assert_eq!(seen["access"], level);
            let (status, change) = call(
                &bob,
                Method::POST,
                &format!("{uri}/weight"),
                Some(deduct.clone()),
            )
            .await;
            let (status_fav, _) = call(
                &bob,
                Method::PUT,
                &format!("{uri}/favorite"),
                Some(json!({ "favorite": true })),
            )
            .await;
            let (_, after) = call(owner, Method::GET, &uri, None).await;
            if level == "edit" {
                assert_eq!(status, StatusCode::OK, "{change}");
                assert_eq!(status_fav, StatusCode::OK);
                assert_eq!(after["remaining_weight_g"], 790.0);
                assert_eq!(after["favorite"], true);
            } else {
                assert_eq!(status, StatusCode::FORBIDDEN, "{change}");
                assert_eq!(status_fav, StatusCode::FORBIDDEN);
                assert_eq!(after["remaining_weight_g"], 800.0);
                assert_eq!(after["favorite"], false);
            }
        }
    }
    let (_, list) = call(&bob, Method::GET, "/spools", None).await;
    assert_eq!(list.as_array().unwrap().len(), 4, "{list}");
}

/// SQLite keeps NUMERIC values as floating point; the numbers the API shows
/// must still round like PostgreSQL's NUMERIC on every backend.
#[tokio::test]
async fn numbers_round_the_same_on_every_database() {
    let pool = test_db().await;
    let app = app(pool).await;
    for (color, weight) in [("Black", 1000.0), ("White", 5.0)] {
        let mut body = new_spool(color, "#000000", weight);
        body["initial_weight_g"] = json!(1000);
        let (status, _) = call(&app, Method::POST, "/spools", Some(body)).await;
        assert_eq!(status, StatusCode::CREATED);
    }
    let (_, stats) = call(&app, Method::GET, "/stats", None).await;
    // 1005 g is 1.005 kg, which rounds up.
    assert_eq!(stats["remaining_kg"], 1.01);

    let mut body = new_spool("Grey", "#808080", 100.0);
    body["initial_weight_g"] = json!(300);
    let (_, spool) = call(&app, Method::POST, "/spools", Some(body)).await;
    assert_eq!(spool["remaining_pct"], 33.3);
    let id = spool["id"].as_str().unwrap();
    // 0.1 + 0.2 is not 0.3 in floating point.
    for delta in [-0.1, -0.2] {
        call(
            &app,
            Method::POST,
            &format!("/spools/{id}/weight"),
            Some(json!({ "kind": "quick_adjust", "delta_g": delta })),
        )
        .await;
    }
    let (_, spool) = call(&app, Method::GET, &format!("/spools/{id}"), None).await;
    assert_eq!(spool["remaining_weight_g"], 99.7);
    assert_eq!(spool["remaining_pct"], 33.2);
}

/// Panics listing where two JSON values differ.
fn assert_same(a: &Value, b: &Value) {
    fn walk(path: String, a: &Value, b: &Value, out: &mut Vec<String>) {
        match (a, b) {
            (Value::Object(x), Value::Object(y)) => {
                for k in x.keys().chain(y.keys().filter(|k| !x.contains_key(*k))) {
                    let n = Value::Null;
                    walk(
                        format!("{path}.{k}"),
                        x.get(k).unwrap_or(&n),
                        y.get(k).unwrap_or(&n),
                        out,
                    );
                }
            }
            (Value::Array(x), Value::Array(y)) if x.len() == y.len() => {
                for (i, (p, q)) in x.iter().zip(y).enumerate() {
                    walk(format!("{path}[{i}]"), p, q, out);
                }
            }
            _ if a != b => out.push(format!("{path}: {a} != {b}")),
            _ => {}
        }
    }
    let mut out = Vec::new();
    walk(String::new(), a, b, &mut out);
    assert!(out.is_empty(), "differences:\n{}", out.join("\n"));
}

/// Everything an account sees, for comparing before and after a restore.
async fn snapshot(app: &Router) -> Value {
    let mut out = serde_json::Map::new();
    for path in [
        "/spools",
        "/locations",
        "/printers",
        "/settings",
        "/equipment",
        "/brands",
        "/materials",
        "/stats",
        "/users",
        "/admin/settings",
        "/custom-fields",
        "/label-templates",
    ] {
        let (status, mut body) = call(app, Method::GET, path, None).await;
        assert_eq!(status, StatusCode::OK, "{path}: {body}");
        // Shared lists sort by name, and collations differ between databases.
        if let ("/brands" | "/materials", Some(list)) = (path, body.as_array_mut()) {
            list.sort_by(|a, b| a["id"].as_str().cmp(&b["id"].as_str()));
        }
        out.insert(path.into(), body);
    }
    let spools = out["/spools"].as_array().unwrap().clone();
    for s in spools {
        let id = s["id"].as_str().unwrap();
        for sub in ["weight-events", "humidity"] {
            let path = format!("/spools/{id}/{sub}");
            let (status, body) = call(app, Method::GET, &path, None).await;
            assert_eq!(status, StatusCode::OK, "{path}");
            out.insert(path, body);
        }
        let fil = s["filament_id"].as_str().unwrap();
        let path = format!("/filaments/{fil}/tuned");
        out.insert(path.clone(), call(app, Method::GET, &path, None).await.1);
        let path = format!("/photos?spool_id={id}");
        out.insert(path.clone(), call(app, Method::GET, &path, None).await.1);
    }
    Value::Object(out)
}

/// A backup holds every table and photo; restoring it puts back exactly
/// what was there, after later changes, and the weight-event ids carry on.
#[tokio::test]
async fn backup_and_restore() {
    let pool = test_db().await;
    let mut st = state(pool.clone());
    let uploads = test_upload_dir();
    st.uploads = Arc::new(uploads.clone());
    let backups = test_upload_dir();
    st.backups = Arc::new(backups.clone());
    let app = signed_in(st).await;

    // Some of everything.
    let (_, loc) = call(
        &app,
        Method::POST,
        "/locations",
        Some(json!({ "name": "Dry box", "kind": "dry_box" })),
    )
    .await;
    let mut spool = new_spool("Galaxy Black", "#101010", 1000.0);
    spool["location_id"] = loc["id"].clone();
    spool["purchase_price"] = json!(24.99);
    spool["purchase_date"] = json!("2026-10-01");
    // A finish, several colors and a material of its own, which the
    // comparison below finds again after the restore.
    spool["filament"]["material_code"] = json!("PETG-GALAXY");
    spool["filament"]["color_hexes"] = json!(["#101010", "#3D3E3D", "#7A7A7A"]);
    spool["filament"]["multi_color"] = json!("gradient");
    let (status, s1) = call(&app, Method::POST, "/spools", Some(spool)).await;
    assert_eq!(status, StatusCode::CREATED, "{s1}");
    assert_eq!(s1["finish"], "sparkle");
    assert_eq!(s1["color_hexes"].as_array().unwrap().len(), 3);
    let id = s1["id"].as_str().unwrap().to_string();
    let (_, _) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("White", "#ffffff", 750.0)),
    )
    .await;
    call(
        &app,
        Method::POST,
        &format!("/spools/{id}/weight"),
        Some(json!({ "kind": "quick_adjust", "delta_g": -12.5 })),
    )
    .await;
    call(
        &app,
        Method::POST,
        &format!("/spools/{id}/humidity"),
        Some(json!({ "humidity_pct": 23.5, "temperature_c": 21.2 })),
    )
    .await;
    let (_, printer) = call(
        &app,
        Method::POST,
        "/printers",
        Some(json!({ "name": "X1C", "is_default": true })),
    )
    .await;
    let fil = s1["filament_id"].as_str().unwrap();
    let (status, t) = call(&app, Method::PUT, &format!("/filaments/{fil}/tuned"), Some(json!({ "printer_id": printer["id"], "nozzle_temp_c": 215, "flow_ratio": 0.98, "verified": true }))).await;
    assert_eq!(status, StatusCode::OK, "{t}");
    let png: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR fake png body";
    let (_, field) = call(
        &app,
        Method::POST,
        "/custom-fields",
        Some(json!({ "name": "Dryer", "kind": "text" })),
    )
    .await;
    let field_id = field["id"].as_str().unwrap();
    let (status, _) = call(
        &app,
        Method::PUT,
        &format!("/spools/{id}/custom"),
        Some(json!({ field_id: "Sunlu" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = call(
        &app,
        Method::POST,
        "/label-templates",
        Some(json!({ "name": "Small", "design": { "width_mm": 40, "lines": [] } })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let (status, photo) = upload(
        &app,
        &[("spool_id", &id), ("caption", "Top")],
        Some(("a.png", png)),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{photo}");

    let before = snapshot(&app).await;

    // Back up, then change things.
    let (status, file) = call(&app, Method::POST, "/admin/backups", None).await;
    assert_eq!(status, StatusCode::CREATED, "{file}");
    let name = file["name"].as_str().unwrap().to_string();
    let (_, overview) = call(&app, Method::GET, "/admin/backups", None).await;
    assert_eq!(overview["backups"][0]["name"], name);
    assert!(overview["settings"]["last_backup_at"].is_string());

    call(&app, Method::DELETE, &format!("/spools/{id}"), None).await;
    call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Red", "#ff0000", 500.0)),
    )
    .await;
    assert_ne!(snapshot(&app).await, before);

    // Restore from the list.
    let (status, r) = call(
        &app,
        Method::POST,
        &format!("/admin/backups/{name}/restore"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{r}");
    assert_eq!(r["spools"], 2);
    assert_eq!(r["photos"], 1);
    assert_eq!(snapshot(&app).await, before);
    let photo_file = format!("/photos/{}/file", photo["id"].as_str().unwrap());
    let req = Request::builder()
        .uri(&photo_file)
        .body(Body::empty())
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(
        &resp.into_body().collect().await.unwrap().to_bytes()[..],
        png
    );

    // New weight events get new ids after a restore.
    let (status, w) = call(
        &app,
        Method::POST,
        &format!("/spools/{id}/weight"),
        Some(json!({ "kind": "quick_adjust", "delta_g": -1 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{w}");

    // Restore by upload, too; a file that isn't a backup changes nothing.
    let zip = std::fs::read(backups.join(&name)).unwrap();
    for (body, expected) in [
        (b"not a zip".to_vec(), StatusCode::BAD_REQUEST),
        (zip, StatusCode::OK),
    ] {
        let req = Request::builder()
            .method(Method::POST)
            .uri("/admin/restore")
            .header("content-type", "application/zip")
            .body(Body::from(body))
            .unwrap();
        let resp = app.clone().oneshot(req).await.unwrap();
        assert_eq!(resp.status(), expected);
    }
    assert_eq!(snapshot(&app).await, before);

    // Download and delete.
    let req = Request::builder()
        .uri(format!("/admin/backups/{name}"))
        .body(Body::empty())
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(resp.headers()["content-type"], "application/zip");
    let (status, _) = call(&app, Method::GET, "/admin/backups/..%2Fsecret.zip", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = call(
        &app,
        Method::DELETE,
        &format!("/admin/backups/{name}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    // The schedule's settings.
    let (status, s) = call(
        &app,
        Method::PUT,
        "/admin/backups/settings",
        Some(json!({ "enabled": false, "interval_hours": 12, "keep": 3 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{s}");
    assert_eq!(s["keep"], 3);
    let (status, _) = call(
        &app,
        Method::PUT,
        "/admin/backups/settings",
        Some(json!({ "enabled": true, "interval_hours": 0, "keep": 3 })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    std::fs::remove_dir_all(uploads).ok();
    std::fs::remove_dir_all(backups).ok();
}

/// A backup reads every table as of one moment: what's written while it
/// reads isn't in one table and missing from another.
#[tokio::test]
async fn a_backup_reads_one_moment() {
    use rollcall::db::q;
    let pool = test_db().await;
    let app = app(pool.clone()).await;
    let mut snapshot = pool.begin_snapshot().await.unwrap();
    // Its first read, where every database has settled on the moment.
    let users: i64 = snapshot
        .scalar(q("SELECT count(*) FROM users"))
        .await
        .unwrap();
    assert_eq!(users, 1);

    // A spool added meanwhile, with its filament and its first weight event.
    let (status, spool) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Black", "#000000", 1000.0)),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{spool}");
    for table in ["filaments", "spools", "spool_weight_events"] {
        let count = q(format!("SELECT count(*) FROM {table}"));
        let then: i64 = snapshot.scalar(count.clone()).await.unwrap();
        assert_eq!(then, 0, "{table} as the backup sees it");
        let now: i64 = pool.scalar(count).await.unwrap();
        assert_eq!(now, 1, "{table} as it is");
    }
    drop(snapshot);

    // And a whole backup made after it has all three.
    let (uploads, dir) = (test_upload_dir(), test_upload_dir());
    let file = rollcall::backup::create(&pool, &uploads, &dir)
        .await
        .unwrap();
    assert!(file.size_bytes > 0);
    std::fs::remove_dir_all(uploads).ok();
    std::fs::remove_dir_all(dir).ok();
}

/// With `SECRET_KEY`, saved secrets are encrypted in the database and
/// travel encrypted in backups; a restore needs the same key, or goes
/// without them when asked to.
#[tokio::test]
async fn saved_secrets_are_encrypted_with_a_key() {
    use rollcall::db::q;
    use rollcall::secrets::{self, Key};
    let pool = test_db().await;
    let st = state(pool.clone());
    let (app, _) = as_user_in(st.clone(), "alice").await;
    let (url, got) = webhook_receiver().await;
    let key = || Some(Key::raw(&[7; 32]));
    let stored = |sql: &'static str| {
        let pool = pool.clone();
        async move { pool.scalar::<String>(q(sql)).await.unwrap() }
    };
    const SECRETS: [&str; 4] = [
        "SELECT token FROM notification_channels",
        "SELECT secret FROM printer_connections",
        "SELECT smtp_password FROM app_settings",
        "SELECT mqtt_password FROM app_settings",
    ];
    let test_message = |cid: String| {
        let app = app.clone();
        async move {
            call(
                &app,
                Method::POST,
                &format!("/notifications/channels/{cid}/test"),
                None,
            )
            .await
        }
    };

    // The keys are set for this test only: the others run without.
    let (cid, pid, backup) = secrets::scoped(key(), None, async {
        let (status, channel) = call(
            &app,
            Method::POST,
            "/notifications/channels",
            Some(json!({ "kind": "webhook", "name": "Hook", "url": url, "token": "tok3n-value" })),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{channel}");
        let cid = channel["id"].as_str().unwrap().to_string();
        let (_, printer) = call(
            &app,
            Method::POST,
            "/printers",
            Some(json!({ "name": "Mini" })),
        )
        .await;
        let pid = printer["id"].as_str().unwrap().to_string();
        let (status, c) = call(
            &app,
            Method::PUT,
            &format!("/printers/{pid}/connection"),
            Some(json!({
                "kind": "prusalink", "host": "192.0.2.7", "secret": "printer-pass", "enabled": false
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{c}");
        assert_eq!(c["has_secret"], true);
        let (status, i) = call(
            &app,
            Method::PUT,
            "/admin/integrations",
            Some(json!({
                "smtp_host": "mail.example.com", "smtp_from": "rollcall@example.com",
                "smtp_password": "mail-pass", "mqtt_host": "broker.local", "mqtt_password": "mqtt-pass"
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{i}");
        assert_eq!(i["secrets_encrypted"], true);
        assert_eq!(i["secrets_unreadable"], 0);

        // Not one of them is in the database as it was typed.
        for sql in SECRETS {
            let value = stored(sql).await;
            assert!(value.starts_with("enc:v1:"), "{sql}: {value}");
            assert!(!value.contains("pass") && !value.contains("tok3n"), "{sql}");
        }
        // And each still works: the webhook gets its token.
        let (status, tested) = test_message(cid.clone()).await;
        assert_eq!(status, StatusCode::OK, "{tested}");
        assert_eq!(got.lock().unwrap()[0].0["authorization"], "Bearer tok3n-value");
        // Saved again without the secret, the one there stays.
        let (_, c) = call(
            &app,
            Method::PUT,
            &format!("/printers/{pid}/connection"),
            Some(json!({ "kind": "prusalink", "host": "192.0.2.7", "enabled": false })),
        )
        .await;
        assert_eq!(c["has_secret"], true);

        // One saved before there was a key is encrypted at the next start.
        pool.run(q("UPDATE app_settings SET ai_api_key = 'sk-plain'"))
            .await
            .unwrap();
        let report = secrets::migrate(&pool).await.unwrap();
        assert_eq!((report.changed, report.unreadable), (1, 0));
        let ai = stored("SELECT ai_api_key FROM app_settings").await;
        assert!(ai.starts_with("enc:v1:"));
        assert_eq!(secrets::open(&ai).as_deref(), Some("sk-plain"));
        assert_eq!(secrets::migrate(&pool).await.unwrap().changed, 0);

        // A backup carries them, encrypted.
        let (status, made) = call(&app, Method::POST, "/admin/backups", None).await;
        assert_eq!(status, StatusCode::CREATED, "{made}");
        let backup = made["name"].as_str().unwrap().to_string();
        let mut zip =
            zip::ZipArchive::new(std::fs::File::open(st.backups.join(&backup)).unwrap()).unwrap();
        let mut text = String::new();
        std::io::Read::read_to_string(&mut zip.by_name("rollcall.json").unwrap(), &mut text).unwrap();
        for plain in ["tok3n-value", "printer-pass", "mail-pass", "mqtt-pass", "sk-plain"] {
            assert!(!text.contains(plain), "{plain} is in the backup");
        }
        let data: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(data["secrets"].as_array().unwrap().len(), 5, "{}", data["secrets"]);
        assert!(data["secrets"][0]["value"].as_str().unwrap().starts_with("enc:v1:"));
        (cid, pid, backup)
    })
    .await;

    // Without the key nothing reads them, and the admin is told how many.
    let (_, i) = call(&app, Method::GET, "/admin/integrations", None).await;
    assert_eq!(i["secrets_encrypted"], false);
    assert_eq!(i["secrets_unreadable"], 5);
    assert_eq!(i["smtp_password_set"], false);
    let (_, connections) = call(&app, Method::GET, "/printer-connections", None).await;
    assert_eq!(connections[0]["has_secret"], false);
    let (status, _) = test_message(cid.clone()).await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        got.lock().unwrap()[1].0.get("authorization").is_none(),
        "what can't be read isn't sent, least of all as it's stored"
    );
    assert_eq!(secrets::migrate(&pool).await.unwrap().unreadable, 5);

    // A new key next to the old one: everything is encrypted again.
    let new = || Some(Key::raw(&[8; 32]));
    secrets::scoped(new(), key(), async {
        let report = secrets::migrate(&pool).await.unwrap();
        assert_eq!((report.changed, report.unreadable), (5, 0));
    })
    .await;
    secrets::scoped(new(), None, async {
        assert_eq!(secrets::migrate(&pool).await.unwrap(), Default::default());
        let (status, _) = test_message(cid.clone()).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            got.lock().unwrap()[2].0["authorization"],
            "Bearer tok3n-value"
        );

        // The backup was made with the old key: restoring it is refused,
        // and nothing changes.
        let (status, refused) = call(
            &app,
            Method::POST,
            &format!("/admin/backups/{backup}/restore"),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT, "{refused}");
        let message = refused["error"]["message"].as_str().unwrap();
        assert!(
            message.contains("5 saved secrets") && message.contains("SECRET_KEY"),
            "{message}"
        );
        let (_, channels) = call(&app, Method::GET, "/notifications/channels", None).await;
        assert_eq!(channels[0]["token_set"], true);
    })
    .await;

    // With the key it was made with, the secrets come back with the rest.
    secrets::scoped(key(), None, async {
        pool.run(q("UPDATE notification_channels SET token = NULL"))
            .await
            .unwrap();
        let (status, restored) = call(
            &app,
            Method::POST,
            &format!("/admin/backups/{backup}/restore"),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{restored}");
        let (status, _) = test_message(cid.clone()).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            got.lock().unwrap()[3].0["authorization"],
            "Bearer tok3n-value"
        );
        let (_, connections) = call(&app, Method::GET, "/printer-connections", None).await;
        assert_eq!(connections[0]["printer_id"], pid.as_str());
        assert_eq!(connections[0]["has_secret"], true);
    })
    .await;

    // Asked to, a restore goes without the secrets it can't read.
    secrets::scoped(new(), None, async {
        let (status, restored) = call(
            &app,
            Method::POST,
            &format!("/admin/backups/{backup}/restore?without_secrets=true"),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{restored}");
        let (_, channels) = call(&app, Method::GET, "/notifications/channels", None).await;
        assert_eq!(channels[0]["name"], "Hook");
        assert_eq!(channels[0]["token_set"], false);
        let (_, connections) = call(&app, Method::GET, "/printer-connections", None).await;
        assert_eq!(connections[0]["has_secret"], false);
    })
    .await;

    // The old key alone, as the one from before: stored plain again.
    pool.run(
        q("UPDATE app_settings SET smtp_password = $1").bind(Key::raw(&[7; 32]).seal("mail-pass")),
    )
    .await
    .unwrap();
    secrets::scoped(None, key(), async {
        secrets::migrate(&pool).await.unwrap();
    })
    .await;
    assert_eq!(
        stored("SELECT smtp_password FROM app_settings").await,
        "mail-pass"
    );
}

/// Every table and column of the live schema is in a backup, or is left
/// out on purpose (`backup::NOT_BACKED_UP`), so a column added by a
/// migration can't go missing from backups unnoticed. And the lists name
/// nothing the schema doesn't have.
#[tokio::test]
async fn backups_cover_the_schema() {
    use rollcall::backup::{NOT_BACKED_UP, TABLES};
    use rollcall::db::{Backend, q};
    use std::collections::BTreeSet;
    let pool = test_db().await;
    // The tables (not views) of this database and their columns. MySQL's
    // generated columns, which only back its indexes, hold no data.
    let sql = match pool.backend() {
        Backend::Postgres => {
            "SELECT c.table_name::text, c.column_name::text FROM information_schema.columns c \
             JOIN information_schema.tables t \
               ON t.table_schema = c.table_schema AND t.table_name = c.table_name \
             WHERE c.table_schema = current_schema() AND t.table_type = 'BASE TABLE'"
        }
        Backend::MySql => {
            "SELECT CAST(c.table_name AS CHAR), CAST(c.column_name AS CHAR) \
             FROM information_schema.columns c \
             JOIN information_schema.tables t \
               ON t.table_schema = c.table_schema AND t.table_name = c.table_name \
             WHERE c.table_schema = database() AND t.table_type = 'BASE TABLE' \
               AND coalesce(c.generation_expression, '') = ''"
        }
        Backend::Sqlite => {
            "SELECT m.name, p.name FROM sqlite_master m JOIN pragma_table_info(m.name) p \
             WHERE m.type = 'table' AND m.name NOT LIKE 'sqlite!_%' ESCAPE '!'"
        }
    };
    let live: Vec<(String, String)> = pool.all(q(sql)).await.unwrap();
    let live: BTreeSet<(String, String)> = live
        .into_iter()
        .map(|(t, c)| (t.to_lowercase(), c.to_lowercase()))
        .collect();
    assert!(live.len() > 100, "{live:?}");

    let listed: BTreeSet<(String, String)> = TABLES
        .iter()
        .flat_map(|t| t.columns.iter().map(|(c, _)| (t.name.into(), (*c).into())))
        .collect();
    // A whole table left out is `(table, "*")`; else one column of a table.
    let left_out = |table: &str, column: &str| {
        NOT_BACKED_UP
            .iter()
            .any(|(t, c)| *t == table && (*c == "*" || *c == column))
    };

    let missing: Vec<_> = live
        .iter()
        .filter(|(t, c)| !listed.contains(&(t.clone(), c.clone())) && !left_out(t, c))
        .collect();
    assert!(
        missing.is_empty(),
        "in the schema but not in backups: add them to TABLES in backup.rs, or to \
         NOT_BACKED_UP with the reason: {missing:?}"
    );
    let gone: Vec<_> = listed.iter().filter(|x| !live.contains(*x)).collect();
    assert!(gone.is_empty(), "in TABLES but not in the schema: {gone:?}");
    for (table, column) in NOT_BACKED_UP {
        let real = live
            .iter()
            .any(|(t, c)| t == table && (*column == "*" || c == column));
        assert!(
            real,
            "NOT_BACKED_UP names {table}.{column}, which isn't there"
        );
        let both = listed
            .iter()
            .any(|(t, c)| t == table && (*column == "*" || c == column));
        assert!(!both, "{table}.{column} is in TABLES and in NOT_BACKED_UP");
    }
}

/// Only the newest backups are kept.
#[tokio::test]
async fn backups_are_pruned() {
    let pool = test_db().await;
    let uploads = test_upload_dir();
    let dir = test_upload_dir();
    for _ in 0..3 {
        rollcall::backup::run_now(&pool, &uploads, &dir)
            .await
            .unwrap();
    }
    rollcall::backup::update_settings(
        &pool,
        &rollcall::backup::BackupSettings {
            enabled: true,
            interval_hours: 24,
            keep: 2,
            check_after: None,
            password_set: false,
            last_backup_at: None,
            last_error: None,
            last_error_at: None,
        },
    )
    .await
    .unwrap();
    rollcall::backup::run_now(&pool, &uploads, &dir)
        .await
        .unwrap();
    assert_eq!(rollcall::backup::list(&dir).await.unwrap().len(), 2);
    std::fs::remove_dir_all(uploads).ok();
    std::fs::remove_dir_all(dir).ok();
}

/// A backup from one database restores into another: here between the
/// server under test and SQLite, both ways.
#[tokio::test]
async fn backup_moves_between_databases() {
    let source = test_db().await;
    let sqlite_path =
        std::env::temp_dir().join(format!("rc_move_{}.db", uuid::Uuid::new_v4().simple()));
    let target = rollcall::db::connect(&format!("sqlite://{}", sqlite_path.display()))
        .await
        .unwrap();
    rollcall::db::migrate(&target).await.unwrap();

    let hash = rollcall::auth::hash_password("test password")
        .await
        .unwrap();
    let user = rollcall::repo::accounts::create_user(&source, "mover", &hash, false)
        .await
        .unwrap();
    let secret = rollcall::auth::new_secret();
    rollcall::repo::accounts::create_token(
        &source,
        user.id,
        "tests",
        &rollcall::auth::hash_secret(&secret),
    )
    .await
    .unwrap();

    let uploads = test_upload_dir();
    let dir = test_upload_dir();
    let mut st = state(source.clone());
    st.uploads = Arc::new(uploads.clone());
    let a = with_token(st, &secret);
    let mut spool = new_spool("Galaxy Black", "#101010", 1000.0);
    spool["purchase_price"] = json!(19.99);
    let (_, s1) = call(&a, Method::POST, "/spools", Some(spool)).await;
    let id = s1["id"].as_str().unwrap();
    call(
        &a,
        Method::POST,
        &format!("/spools/{id}/weight"),
        Some(json!({ "kind": "quick_adjust", "delta_g": -12.5 })),
    )
    .await;
    call(
        &a,
        Method::POST,
        &format!("/spools/{id}/humidity"),
        Some(json!({ "humidity_pct": 41.5 })),
    )
    .await;
    let before = snapshot(&a).await;

    let file = rollcall::backup::create(&source, &uploads, &dir)
        .await
        .unwrap();
    rollcall::backup::restore(&target, &uploads, &dir.join(&file.name))
        .await
        .unwrap();
    let mut st = state(target.clone());
    st.uploads = Arc::new(uploads.clone());
    let b = with_token(st, &secret);
    assert_same(&snapshot(&b).await, &before);

    // And back again, over the original.
    call(&a, Method::DELETE, &format!("/spools/{id}"), None).await;
    let file = rollcall::backup::create(&target, &uploads, &dir)
        .await
        .unwrap();
    rollcall::backup::restore(&source, &uploads, &dir.join(&file.name))
        .await
        .unwrap();
    assert_eq!(snapshot(&a).await, before);

    target.close().await;
    std::fs::remove_file(sqlite_path).ok();
    std::fs::remove_dir_all(uploads).ok();
    std::fs::remove_dir_all(dir).ok();
}

/// Sends a CSV file as the body.
async fn post_text(app: &Router, uri: &str, text: &str) -> (StatusCode, Value) {
    let req = Request::builder()
        .method(Method::POST)
        .uri(uri)
        .header("content-type", "text/csv")
        .body(Body::from(text.to_string()))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn get_text(app: &Router, uri: &str) -> (StatusCode, String) {
    let req = Request::builder().uri(uri).body(Body::empty()).unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    (status, String::from_utf8(bytes.to_vec()).unwrap())
}

/// Spools in from a spreadsheet and back out; a bad row adds nothing.
#[tokio::test]
async fn spools_csv_import_and_export() {
    let pool = test_db().await;
    let app = app(pool).await;

    // A problem on any line adds nothing, and says where.
    let bad = "Brand,Material,Color,Initial weight g\nPolymaker,PLA,Black,1000\nEsun,N/A?,Red,1000\nEsun,PETG,Blue,-5\n";
    let (status, body) = post_text(&app, "/spools/import", bad).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    let msg = body["error"]["message"].as_str().unwrap();
    assert!(msg.contains("Line 3") && msg.contains("Line 4"), "{msg}");
    let (_, list) = call(&app, Method::GET, "/spools", None).await;
    assert_eq!(list.as_array().unwrap().len(), 0);
    // A finish, a color or a color kind that isn't one is a problem too.
    for (cells, word) in [
        ("shiny,,", "finish"),
        (",#12345 #000000,", "color_hexes"),
        (",,striped", "multi_color"),
    ] {
        let bad = format!(
            "brand,material,color,initial_weight_g,finish,color_hexes,multi_color\n\
             Esun,PLA,Red,1000,{cells}\n"
        );
        let (status, body) = post_text(&app, "/spools/import", &bad).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        let msg = body["error"]["message"].as_str().unwrap();
        assert!(msg.contains("Line 2") && msg.contains(word), "{msg}");
    }

    // A row that reads well but that the database then refuses (more left
    // than the spool holds) takes the rows before it back out with it, and
    // the location the file named: still nothing added, and the line named.
    let refused = "brand,material,color,location,spool_count,initial_weight_g,remaining_weight_g\n\
        Polymaker,PLA,Black,Shelf 9,1,1000,900\n\
        Polymaker,PLA,White,Shelf 9,1,1000,\n\
        Esun,PETG,Blue,,2,1000,1500\n\
        Esun,PETG,Green,,1,1000,\n";
    let (status, body) = post_text(&app, "/spools/import", refused).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    let msg = body["error"]["message"].as_str().unwrap();
    assert!(
        msg.contains("nothing was added") && msg.contains("Line 4"),
        "{msg}"
    );
    let (_, list) = call(&app, Method::GET, "/spools?include_empty=true", None).await;
    assert_eq!(list.as_array().unwrap().len(), 0, "{list}");
    let (_, locations) = call(&app, Method::GET, "/locations", None).await;
    assert_eq!(locations.as_array().unwrap().len(), 0, "{locations}");
    let (_, filaments) = call(&app, Method::GET, "/filaments", None).await;
    assert_eq!(filaments.as_array().unwrap().len(), 0, "{filaments}");

    // A label code can't be on two rows, whatever its case.
    let twice = "label_code,brand,material,color,initial_weight_g\n\
        A-1,Polymaker,PLA,Black,1000\n\
        B-2,Polymaker,PLA,White,1000\n\
        a-1,Esun,PETG,Blue,1000\n";
    let (status, body) = post_text(&app, "/spools/import", twice).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    let msg = body["error"]["message"].as_str().unwrap();
    assert!(
        msg.contains("Line 4: label_code a-1 is also on line 2"),
        "{msg}"
    );
    let (_, list) = call(&app, Method::GET, "/spools?include_empty=true", None).await;
    assert_eq!(list.as_array().unwrap().len(), 0, "{list}");

    let (status, body) = post_text(&app, "/spools/import", "brand,colour\nX,Y\n").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(
        body["error"]["message"]
            .as_str()
            .unwrap()
            .contains("colour")
    );

    let good = "\u{feff}brand,material,product,color,color_hex,status,location,initial_weight_g,remaining_weight_g,purchase_price,currency,purchase_date,discounted,discount_note,notes,refill\n\
        polymaker,pla,PolyTerra,Charcoal Black,222,active,Dry box 1,1000,640.5,19.99,usd,2026-10-01,yes,Black Friday,\"Note, with a comma\",yes\n\
        Esun,PETG,,Blue,,,,\"1,000\",,,,,,,,\n\
        ,,,,,,,,,,,,,,,\n";
    let (status, body) = post_text(&app, "/spools/import", good).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(body["created"], 2);

    let (_, list) = call(&app, Method::GET, "/spools?include_empty=true", None).await;
    let list = list.as_array().unwrap();
    let pt = list
        .iter()
        .find(|s| s["color_name"] == "Charcoal Black")
        .unwrap();
    assert_eq!(pt["brand_name"], "Polymaker");
    assert_eq!(pt["color_hex"], "#222222");
    assert_eq!(pt["status"], "active");
    assert_eq!(pt["location_name"], "Dry box 1");
    assert_eq!(pt["remaining_weight_g"], 640.5);
    assert_eq!(pt["currency"], "USD");
    assert_eq!(pt["discounted"], true);
    assert_eq!(pt["is_refill"], true);
    assert_eq!(pt["notes"], "Note, with a comma");
    let blue = list.iter().find(|s| s["color_name"] == "Blue").unwrap();
    assert_eq!(blue["initial_weight_g"], 1000.0);
    assert_eq!(blue["status"], "sealed");
    assert_eq!(blue["is_refill"], false);

    // Out again: a header and one line per spool, which imports as it is.
    let (status, csv) = get_text(&app, "/spools/export.csv").await;
    assert_eq!(status, StatusCode::OK);
    let lines: Vec<&str> = csv.lines().collect();
    assert_eq!(lines.len(), 3, "{csv}");
    assert!(lines[0].starts_with("label_code,brand,material,product,color,"));
    assert!(csv.contains("Polymaker,PLA,PolyTerra,Charcoal Black,#222222,1.75,active,Dry box 1,1,1000,640.5,,true,19.99,USD,2026-10-01,,bought,true,Black Friday,,\"Note, with a comma\""), "{csv}");

    let (status, body) = post_text(&app, "/spools/import", &csv).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let (_, list) = call(&app, Method::GET, "/spools?include_empty=true", None).await;
    assert_eq!(list.as_array().unwrap().len(), 4);
    let (_, again) = get_text(&app, "/spools/export.csv").await;
    let mut a: Vec<&str> = again.lines().skip(1).collect();
    a.sort();
    a.dedup();
    let mut b: Vec<&str> = lines[1..].to_vec();
    b.sort();
    assert_eq!(a, b);

    // A material the list doesn't have is added with its spool; the finish
    // is what the file says, or else what the names say; and a filament of
    // several colors has them all. (They're taken out again so the counts
    // below stay as they were.)
    let looks = "brand,material,product,color,color_hex,initial_weight_g,finish,color_hexes,multi_color\n\
        Extrudr,pctg cf,,Black,#111111,1000,,,\n\
        Esun,PLA,ePLA-Silk,Rainbow,,1000,,#ff0000 #00FF00;0000ff,gradient\n\
        Esun,PLA,,Silk Gold,#d4af37,1000,none,,\n\
        Esun,Nylon,,Natural,,1000,matte,,\n";
    let (status, body) = post_text(&app, "/spools/import", looks).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let (_, list) = call(&app, Method::GET, "/spools?q=extrudr", None).await;
    assert_eq!(list[0]["material_code"], "PCTG-CF");
    assert_eq!(list[0]["finish"], "carbon", "from the material's code");
    assert_eq!(list[0]["is_abrasive"], true);
    let (_, materials) = call(&app, Method::GET, "/materials", None).await;
    let new = materials
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["code"] == "PCTG-CF")
        .expect("added by the import");
    assert_eq!(new["family"], "PETG");
    let (_, list) = call(&app, Method::GET, "/spools?q=rainbow", None).await;
    assert_eq!(list[0]["finish"], "silk", "from the product line");
    assert_eq!(list[0]["color_hex"], "#FF0000");
    assert_eq!(list[0]["color_hex_secondary"], "#00FF00");
    assert_eq!(
        list[0]["color_hexes"],
        json!(["#FF0000", "#00FF00", "#0000FF"])
    );
    assert_eq!(list[0]["multi_color"], "gradient");
    let (_, list) = call(&app, Method::GET, "/spools?q=silk%20gold", None).await;
    assert_eq!(list[0]["finish"], Value::Null, "the file said none");
    let (_, list) = call(&app, Method::GET, "/spools?q=natural", None).await;
    assert_eq!(list[0]["material_code"], "PA", "a plain name is its code");
    assert_eq!(list[0]["finish"], "matte");
    let (_, csv) = get_text(&app, "/spools/export.csv").await;
    assert!(
        csv.lines()
            .next()
            .unwrap()
            .ends_with(",lot_number,notes,finish,color_hexes,multi_color"),
        "{csv}"
    );
    let line = csv.lines().find(|l| l.contains("Rainbow")).unwrap();
    assert!(
        line.ends_with(",silk,#FF0000 #00FF00 #0000FF,gradient"),
        "{line}"
    );
    let line = csv.lines().find(|l| l.contains("Extrudr")).unwrap();
    assert!(line.ends_with(",carbon,,"), "{line}");
    for q in ["extrudr", "rainbow", "silk%20gold", "natural"] {
        let (_, list) = call(&app, Method::GET, &format!("/spools?q={q}"), None).await;
        let uri = format!("/spools/{}", list[0]["id"].as_str().unwrap());
        let (status, _) = call(&app, Method::DELETE, &uri, None).await;
        assert_eq!(status, StatusCode::NO_CONTENT);
    }

    // Nor on a row and a spool you already have.
    let labelled = "label_code,brand,material,color,initial_weight_g\nC-3,Esun,PETG,Red,1000\n";
    let (status, body) = post_text(&app, "/spools/import", labelled).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let again = "label_code,brand,material,color,initial_weight_g\n\
        D-4,Esun,PETG,Orange,1000\nc-3,Esun,PETG,Red,1000\n";
    let (status, body) = post_text(&app, "/spools/import", again).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    let msg = body["error"]["message"].as_str().unwrap();
    assert!(
        msg.contains("Line 3: label_code c-3 is already on"),
        "{msg}"
    );
    let (_, list) = call(&app, Method::GET, "/spools?include_empty=true", None).await;
    assert_eq!(list.as_array().unwrap().len(), 5);

    // Text a spreadsheet would run as a formula is written with a ' in
    // front, and reads back as it was. Numbers aren't touched.
    let mut risky = new_spool("-Blue-", "#0000ff", 250.5);
    risky["filament"]["brand_name"] = json!("=Evil Corp");
    risky["filament"]["product_name"] = json!("+PLA");
    risky["vendor"] = json!("@shop");
    risky["discounted"] = json!(true);
    risky["discount_note"] = json!("-20% Black Friday");
    risky["notes"] = json!("=HYPERLINK(A1)");
    risky["lot_number"] = json!("'=kept");
    let (status, made) = call(&app, Method::POST, "/spools", Some(risky)).await;
    assert_eq!(status, StatusCode::CREATED, "{made}");
    let (_, csv) = get_text(&app, "/spools/export.csv").await;
    let line = csv.lines().find(|l| l.contains("Evil Corp")).unwrap();
    assert_eq!(
        line,
        ",'=Evil Corp,PETG,'+PLA,'-Blue-,#0000FF,1.75,sealed,,1,1000,250.5,250,false,19.99,USD,,\
         '@shop,bought,true,'-20% Black Friday,''=kept,'=HYPERLINK(A1),,,"
    );
    let only = format!("{}\n{line}\n", csv.lines().next().unwrap());
    let (status, body) = post_text(&app, "/spools/import", &only).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let (_, list) = call(&app, Method::GET, "/spools?q=evil", None).await;
    let list = list.as_array().unwrap();
    assert_eq!(list.len(), 2, "{list:?}");
    for s in list {
        assert_eq!(s["brand_name"], "=Evil Corp");
        assert_eq!(s["product_name"], "+PLA");
        assert_eq!(s["color_name"], "-Blue-");
        assert_eq!(s["vendor"], "@shop");
        assert_eq!(s["discount_note"], "-20% Black Friday");
        assert_eq!(s["lot_number"], "'=kept");
        assert_eq!(s["notes"], "=HYPERLINK(A1)");
        assert_eq!(s["remaining_weight_g"], 250.5);
    }
}

/// Custom fields: define them, set values on spools, filter by them, and
/// they come back from a backup.
#[tokio::test]
async fn custom_fields() {
    let pool = test_db().await;
    let app = app(pool).await;

    let (status, dryer) = call(&app, Method::POST, "/custom-fields", Some(json!({ "name": "Dryer", "kind": "choice", "choices": ["Sunlu S4", "Polymaker PolyDryer", "sunlu s4", " "] }))).await;
    assert_eq!(status, StatusCode::CREATED, "{dryer}");
    assert_eq!(dryer["choices"], json!(["Sunlu S4", "Polymaker PolyDryer"]));
    let (_, hours) = call(
        &app,
        Method::POST,
        "/custom-fields",
        Some(json!({ "name": "Print hours", "kind": "number", "sort_order": 1 })),
    )
    .await;
    let (_, shop) = call(
        &app,
        Method::POST,
        "/custom-fields",
        Some(json!({ "name": "Shop note", "kind": "text", "sort_order": 2 })),
    )
    .await;
    let (status, _) = call(
        &app,
        Method::POST,
        "/custom-fields",
        Some(json!({ "name": "dryer", "kind": "text" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    let (status, _) = call(
        &app,
        Method::POST,
        "/custom-fields",
        Some(json!({ "name": "Empty", "kind": "choice" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (_, a) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Black", "#000000", 1000.0)),
    )
    .await;
    let (_, b) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("White", "#ffffff", 1000.0)),
    )
    .await;
    let (a, b) = (
        a["id"].as_str().unwrap().to_string(),
        b["id"].as_str().unwrap().to_string(),
    );
    let (dryer_id, hours_id, shop_id) = (
        dryer["id"].as_str().unwrap(),
        hours["id"].as_str().unwrap(),
        shop["id"].as_str().unwrap(),
    );

    let (status, s) = call(
        &app,
        Method::PUT,
        &format!("/spools/{a}/custom"),
        Some(json!({ dryer_id: "sunlu s4", hours_id: "12.50", shop_id: "Bought at the Fair" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{s}");
    let custom = s["custom"].as_array().unwrap();
    assert_eq!(custom.len(), 3);
    assert_eq!(custom[0]["name"], "Dryer");
    assert_eq!(custom[0]["value"], "Sunlu S4");
    assert_eq!(custom[1]["value"], "12.5");
    let (_, s) = call(
        &app,
        Method::PUT,
        &format!("/spools/{b}/custom"),
        Some(json!({ dryer_id: "Polymaker PolyDryer", hours_id: 3 })),
    )
    .await;
    assert_eq!(s["custom"][2]["value"], Value::Null);

    let (status, e) = call(
        &app,
        Method::PUT,
        &format!("/spools/{a}/custom"),
        Some(json!({ dryer_id: "Oven" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{e}");
    let (status, _) = call(
        &app,
        Method::PUT,
        &format!("/spools/{a}/custom"),
        Some(json!({ hours_id: "lots" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // Filters.
    let ids = |v: &Value| {
        v.as_array()
            .unwrap()
            .iter()
            .map(|s| s["id"].as_str().unwrap().to_string())
            .collect::<Vec<_>>()
    };
    let (_, l) = call(
        &app,
        Method::GET,
        &format!("/spools?field.{dryer_id}=SUNLU%20S4"),
        None,
    )
    .await;
    assert_eq!(ids(&l), vec![a.clone()]);
    let (_, l) = call(
        &app,
        Method::GET,
        &format!("/spools?field.{hours_id}=3.0"),
        None,
    )
    .await;
    assert_eq!(ids(&l), vec![b.clone()]);
    let (_, l) = call(
        &app,
        Method::GET,
        &format!("/spools?field.{shop_id}=fair&field.{hours_id}=12.5"),
        None,
    )
    .await;
    assert_eq!(ids(&l), vec![a.clone()]);
    let (_, l) = call(
        &app,
        Method::GET,
        &format!("/spools?field.{shop_id}=nope"),
        None,
    )
    .await;
    assert_eq!(ids(&l).len(), 0);
    // Together with a search of several words.
    for (words, found) in [("black%20bambu", 1), ("white%20bambu", 0)] {
        let (status, l) = call(
            &app,
            Method::GET,
            &format!("/spools?q={words}&field.{shop_id}=fair&field.{hours_id}=12.5"),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{l}");
        assert_eq!(ids(&l).len(), found, "{words}");
    }
    let (status, _) = call(&app, Method::GET, "/spools?field.not-an-id=1", None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // Clearing a value, renaming, and deleting a field.
    let (_, s) = call(
        &app,
        Method::PUT,
        &format!("/spools/{a}/custom"),
        Some(json!({ shop_id: null })),
    )
    .await;
    assert_eq!(s["custom"][2]["value"], Value::Null);
    let (status, f) = call(
        &app,
        Method::PUT,
        &format!("/custom-fields/{hours_id}"),
        Some(json!({ "name": "Hours printed", "sort_order": 5 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{f}");
    let (status, _) = call(
        &app,
        Method::PUT,
        &format!("/custom-fields/{hours_id}"),
        Some(json!({ "name": "Hours", "kind": "text" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = call(
        &app,
        Method::DELETE,
        &format!("/custom-fields/{dryer_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, s) = call(&app, Method::GET, &format!("/spools/{a}"), None).await;
    let names: Vec<&str> = s["custom"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, vec!["Shop note", "Hours printed"]);
    let (_, list) = call(&app, Method::GET, "/custom-fields", None).await;
    assert_eq!(list.as_array().unwrap().len(), 2);
}

/// The next live update on an `/events` stream, skipping keep-alives, or
/// None if nothing comes within half a second.
async fn next_change(body: &mut Body) -> Option<Value> {
    let read = async {
        loop {
            let frame = body.frame().await?.unwrap();
            let Ok(data) = frame.into_data() else {
                continue;
            };
            let text = String::from_utf8(data.to_vec()).unwrap();
            if let Some(json) = text
                .lines()
                .find_map(|l| l.strip_prefix("data: "))
                .map(|d| serde_json::from_str::<Value>(d).unwrap())
            {
                assert!(text.contains("event: change"), "{text}");
                return Some(json);
            }
        }
    };
    tokio::time::timeout(std::time::Duration::from_millis(500), read)
        .await
        .ok()
        .flatten()
}

async fn open_events(app: &Router) -> Body {
    let req = Request::builder()
        .uri("/events")
        .body(Body::empty())
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(resp.headers()["content-type"], "text/event-stream");
    resp.into_body()
}

#[tokio::test]
async fn live_updates() {
    let pool = test_db().await;
    let st = state(pool);
    let (alice, _) = as_user_in(st.clone(), "alice").await;
    let (bob, bob_id) = as_user_in(st.clone(), "bob").await;
    let (carol, _) = as_user_in(st.clone(), "carol").await;

    let anyone = Request::builder()
        .uri("/events")
        .body(Body::empty())
        .unwrap();
    let resp = routes::api(st.clone()).oneshot(anyone).await.unwrap();
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);

    let mut to_alice = open_events(&alice).await;
    let mut to_bob = open_events(&bob).await;
    let mut to_carol = open_events(&carol).await;

    // Alice's change reaches her, with the tab that made it.
    let req = Request::builder()
        .method(Method::POST)
        .uri("/locations")
        .header("content-type", "application/json")
        .header("x-rollcall-client", "tab-1")
        .body(Body::from(
            json!({ "name": "Shelf", "kind": "shelf" }).to_string(),
        ))
        .unwrap();
    let resp = alice.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::CREATED);
    let shelf: Value =
        serde_json::from_slice(&resp.into_body().collect().await.unwrap().to_bytes()).unwrap();
    let shelf_id = shelf["id"].as_str().unwrap().to_string();
    assert_eq!(
        next_change(&mut to_alice).await,
        Some(json!({ "topic": "locations", "client": "tab-1" }))
    );
    assert_eq!(next_change(&mut to_bob).await, None);

    // Once she shares a location with Bob, he hears about her changes too.
    let shares = format!("/locations/{shelf_id}/shares");
    let (status, _) = call(
        &alice,
        Method::PUT,
        &shares,
        Some(json!({ "username": "bob", "access": "view" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let change = json!({ "topic": "locations", "client": null });
    assert_eq!(next_change(&mut to_alice).await, Some(change.clone()));
    assert_eq!(next_change(&mut to_bob).await, Some(change));
    let (status, _) = call(
        &alice,
        Method::POST,
        "/spools",
        Some(new_spool("Red", "f00", 900.0)),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let change = json!({ "topic": "spools", "client": null });
    assert_eq!(next_change(&mut to_alice).await, Some(change.clone()));
    assert_eq!(next_change(&mut to_bob).await, Some(change));

    // A failed change, a read, or signing in tells no one.
    let (status, _) = call(
        &alice,
        Method::DELETE,
        &format!("/spools/{}", uuid::Uuid::new_v4()),
        None,
    )
    .await;
    assert!(status.is_client_error());
    let (status, _) = call(&alice, Method::GET, "/spools", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(next_change(&mut to_alice).await, None);

    // Unsharing still reaches Bob, so his page drops her spools; after that he
    // hears nothing more from her.
    let (status, _) = call(
        &alice,
        Method::DELETE,
        &format!("{shares}/{}", bob_id),
        None,
    )
    .await;
    assert!(status.is_success(), "{status}");
    assert!(next_change(&mut to_bob).await.is_some());
    let (status, _) = call(
        &alice,
        Method::POST,
        "/spools",
        Some(new_spool("Blue", "00f", 900.0)),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    assert!(next_change(&mut to_alice).await.is_some());
    assert_eq!(next_change(&mut to_bob).await, None);
    assert_eq!(next_change(&mut to_carol).await, None);

    // The server shutting down ends every stream, so a page left open
    // doesn't keep it up. One opened after that ends at once.
    st.events.close();
    let mut late = open_events(&alice).await;
    for body in [&mut to_alice, &mut to_bob, &mut to_carol, &mut late] {
        let ended = tokio::time::timeout(std::time::Duration::from_secs(2), async {
            while let Some(frame) = body.frame().await {
                frame.unwrap();
            }
        })
        .await;
        assert!(ended.is_ok(), "a stream stayed open");
    }
}

#[tokio::test]
async fn label_templates() {
    let pool = test_db().await;
    let st = state(pool);
    let (alice, _) = as_user_in(st.clone(), "alice").await;
    let (bob, _) = as_user_in(st.clone(), "bob").await;

    let design = json!({ "width_mm": 50, "height_mm": 30, "qr": "left", "lines": [{ "field": "color", "size": "lg", "bold": true }] });
    let (status, t) = call(
        &alice,
        Method::POST,
        "/label-templates",
        Some(json!({ "name": " Shelf ", "design": design })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{t}");
    assert_eq!(t["name"], "Shelf");
    assert_eq!(t["design"], design);
    let uri = format!("/label-templates/{}", t["id"].as_str().unwrap());

    for (body, want) in [
        (
            json!({ "name": "shelf", "design": {} }),
            StatusCode::CONFLICT,
        ),
        (
            json!({ "name": " ", "design": {} }),
            StatusCode::BAD_REQUEST,
        ),
        (
            json!({ "name": "List", "design": [1, 2] }),
            StatusCode::BAD_REQUEST,
        ),
        (
            json!({ "name": "Big", "design": { "x": "y".repeat(20_000) } }),
            StatusCode::BAD_REQUEST,
        ),
    ] {
        let (status, err) = call(&alice, Method::POST, "/label-templates", Some(body)).await;
        assert_eq!(status, want, "{err}");
    }

    // Each account has its own.
    let (_, list) = call(&bob, Method::GET, "/label-templates", None).await;
    assert_eq!(list, json!([]));
    let (status, _) = call(
        &bob,
        Method::PUT,
        &uri,
        Some(json!({ "name": "Mine", "design": {} })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = call(
        &bob,
        Method::POST,
        "/label-templates",
        Some(json!({ "name": "Shelf", "design": {} })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    let (status, t) = call(
        &alice,
        Method::PUT,
        &uri,
        Some(json!({ "name": "Drawer", "design": { "qr": "none" } })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{t}");
    let (_, list) = call(&alice, Method::GET, "/label-templates", None).await;
    assert_eq!(list.as_array().unwrap().len(), 1);
    assert_eq!(list[0]["name"], "Drawer");
    assert_eq!(list[0]["design"], json!({ "qr": "none" }));
    let (status, _) = call(&alice, Method::DELETE, &uri, None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, list) = call(&alice, Method::GET, "/label-templates", None).await;
    assert_eq!(list, json!([]));
}

#[tokio::test]
async fn filament_catalog() {
    let pool = test_db().await;
    let app = app(pool).await;

    let (status, r) = call(&app, Method::GET, "/catalog?q=galaxy%20black", None).await;
    assert_eq!(status, StatusCode::OK, "{r}");
    assert_eq!(r["status"]["version"], "2026.11.28");
    assert_eq!(
        r["status"]["entries"], 6,
        "the color with no filament is left out"
    );
    let found = r["results"].as_array().unwrap();
    assert_eq!(found.len(), 2);
    let e = &found[0];
    assert_eq!(
        e["color_name"], "Galaxy Black",
        "discontinued colors come last"
    );
    assert_eq!(e["brand_name"], "Prusament");
    assert_eq!(e["source"], "ofd", "the Open Filament Database comes first");
    assert_eq!(e["material_code"], "PLA");
    assert_eq!(e["product_name"], "PLA");
    assert_eq!(e["color_hex"], "#3D3E3D");
    assert_eq!(e["td_value"], 0.3, "filled in from SpoolmanDB");
    assert_eq!(e["color_hexes"], json!(["#3D3E3D"]));
    assert_eq!(e["multi_color"], Value::Null);
    assert_eq!(e["finish"], "sparkle", "the name says so");
    assert_eq!(e["nozzle_temp_min_c"], 205);
    assert_eq!(e["bed_temp_max_c"], 60);
    assert_eq!(e["drying_time_min"], 240);
    assert_eq!(e["density_g_cm3"], 1.24);
    assert_eq!(
        e["sizes"],
        json!([
            { "weight_g": 1000.0, "diameter_mm": 1.75, "tare_g": 193.0, "discontinued": false },
            { "weight_g": 750.0, "diameter_mm": 1.75, "tare_g": 180.0, "discontinued": false },
            { "weight_g": 2000.0, "diameter_mm": 1.75, "tare_g": null, "discontinued": false },
            { "weight_g": 1000.0, "diameter_mm": 2.85, "tare_g": null, "discontinued": false }
        ])
    );
    assert_eq!(found[1]["discontinued"], true);
    let names: Vec<_> = r["sources"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| (s["name"].as_str().unwrap(), s["entries"].as_u64().unwrap()))
        .collect();
    assert_eq!(
        names,
        [("Open Filament Database", 6), ("SpoolmanDB", 5)],
        "the row with no brand is left out"
    );

    // Colors only SpoolmanDB has.
    let (_, r) = call(&app, Method::GET, "/catalog?q=jade%20white", None).await;
    let e = &r["results"][0];
    assert_eq!(e["source"], "spoolmandb");
    assert_eq!(e["id"], "spoolmandb:bambulab_pla_jadewhite");
    assert_eq!(e["brand_name"], "Bambu Lab");
    assert_eq!(e["color_name"], "Jade White");
    assert_eq!(e["color_hex"], "#FFFFFF");
    assert_eq!(e["nozzle_temp_min_c"], 190);
    assert_eq!(e["nozzle_temp_max_c"], 230);
    assert_eq!(e["bed_temp_min_c"], 60);
    assert_eq!(e["bed_temp_max_c"], 60);
    assert_eq!(
        e["sizes"],
        json!([
            { "weight_g": 1000.0, "diameter_mm": 1.75, "tare_g": 250.0, "discontinued": false },
            { "weight_g": 500.0, "diameter_mm": 1.75, "tare_g": null, "discontinued": false }
        ])
    );
    let (_, r) = call(&app, Method::GET, "/catalog?q=polymaker%20tpu", None).await;
    let e = &r["results"][0];
    assert_eq!(e["material_code"], "TPU");
    assert_eq!(e["product_name"], "Flexible (TPU)");
    assert_eq!(e["color_hex"], "#0000FF", "the first of several colors");
    assert_eq!(e["color_hexes"], json!(["#0000FF", "#00FF00"]));
    assert_eq!(e["multi_color"], "coextruded", "side by side in the strand");
    assert_eq!(e["finish"], Value::Null);

    // What a source says about the finish and the colors comes along:
    // SpoolmanDB's flags and color list, and a material Rollcall ships
    // under the same code.
    let (_, r) = call(&app, Method::GET, "/catalog?q=extrudr%20neon", None).await;
    let e = &r["results"][0];
    assert_eq!(e["material_code"], "PCTG");
    assert_eq!(e["finish"], "translucent", "which says more than glossy");
    assert_eq!(e["td_value"], 6.5);
    assert_eq!(e["color_hexes"], json!(["#39FF14"]));
    let (_, r) = call(&app, Method::GET, "/catalog?q=esun%20rainbow", None).await;
    let e = &r["results"][0];
    assert_eq!(e["finish"], "matte");
    assert_eq!(e["multi_color"], "gradient", "one after another along it");
    assert_eq!(
        e["color_hexes"],
        json!(["#FF0000", "#FFFF00", "#00FF00", "#0000FF"])
    );
    assert_eq!(e["color_hex"], "#FF0000");
    // The Open Filament Database's traits, and a list where it has one.
    let (_, r) = call(&app, Method::GET, "/catalog?q=esun%20gold-silver", None).await;
    let e = &r["results"][0];
    assert_eq!(e["source"], "ofd");
    assert_eq!(e["finish"], "silk");
    assert_eq!(e["multi_color"], "coextruded");
    assert_eq!(e["color_hexes"], json!(["#D4AF37", "#C0C0C0"]));
    let (_, r) = call(&app, Method::GET, "/catalog?q=prusament%20clear", None).await;
    let e = &r["results"][0];
    assert_eq!(e["finish"], "translucent");
    assert_eq!(e["color_hex"], "#F2F2F2");
    assert_eq!(e["multi_color"], Value::Null);

    let (_, r) = call(&app, Method::GET, "/catalog?q=ESUN%20pla%2B", None).await;
    let e = &r["results"][0];
    assert_eq!(e["material_code"], "PLA");
    assert_eq!(e["product_name"], "PLA+");
    assert_eq!(e["color_hex"], Value::Null, "not a hex color");
    assert_eq!(e["bed_temp_min_c"], 0);
    assert_eq!(e["print_speed_max_mm_s"], 100);
    let (_, r) = call(&app, Method::GET, "/catalog?q=", None).await;
    assert_eq!(r["results"], json!([]));
    let (_, r) = call(&app, Method::GET, "/catalog?q=nothing%20like%20this", None).await;
    assert_eq!(r["results"], json!([]));
    let long = "x".repeat(201);
    let (status, _) = call(&app, Method::GET, &format!("/catalog?q={long}"), None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(r["enabled"], true);

    // Turned off, it says so with a normal answer rather than an error, so
    // the page that asks on every load leaves nothing in the console.
    let mut off = state(test_db().await);
    off.catalog = Arc::new(
        rollcall::catalog::Catalog::new(rollcall::config::CatalogConfig {
            urls: Vec::new(),
            cache: test_upload_dir().join("catalog.json.gz"),
            spoolmandb_urls: Vec::new(),
            spoolmandb_cache: test_upload_dir().join("spoolmandb.json"),
        })
        .unwrap(),
    );
    let app = signed_in(off).await;
    for uri in ["/catalog?limit=1", "/catalog?q=galaxy%20black"] {
        let (status, r) = call(&app, Method::GET, uri, None).await;
        assert_eq!(status, StatusCode::OK, "{r}");
        assert_eq!(
            r,
            json!({ "enabled": false, "results": [], "status": null, "sources": [] })
        );
    }
}

/// A download is kept, so the catalog works when no address answers.
#[tokio::test]
async fn filament_catalog_keeps_a_copy() {
    use rollcall::{catalog::Catalog, config::CatalogConfig};
    let cache = test_upload_dir().join("sub").join("catalog.json.gz");
    let fixture = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/ofd-all.json");
    let first = Arc::new(
        Catalog::new(CatalogConfig {
            urls: vec!["/no/such/file.json.gz".into(), fixture.into()],
            cache: cache.clone(),
            spoolmandb_urls: Vec::new(),
            spoolmandb_cache: cache.with_file_name("spoolmandb.json"),
        })
        .unwrap(),
    );
    assert_eq!(first.search("orange", 5).await.unwrap().results.len(), 1);
    assert!(cache.exists());

    let offline = Arc::new(
        Catalog::new(CatalogConfig {
            urls: vec!["/no/such/file.json.gz".into()],
            cache: cache.clone(),
            spoolmandb_urls: Vec::new(),
            spoolmandb_cache: cache.with_file_name("spoolmandb.json"),
        })
        .unwrap(),
    );
    assert_eq!(offline.search("orange", 5).await.unwrap().results.len(), 1);

    let nothing = Arc::new(
        Catalog::new(CatalogConfig {
            urls: vec!["/no/such/file.json.gz".into()],
            cache: test_upload_dir().join("none.json.gz"),
            spoolmandb_urls: Vec::new(),
            spoolmandb_cache: test_upload_dir().join("none.json"),
        })
        .unwrap(),
    );
    assert!(nothing.search("orange", 5).await.is_err());

    // One source that answers is enough.
    let half = Arc::new(
        Catalog::new(CatalogConfig {
            urls: vec!["/no/such/file.json.gz".into()],
            cache: test_upload_dir().join("none.json.gz"),
            spoolmandb_urls: vec![
                concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/tests/fixtures/spoolmandb-filaments.json"
                )
                .into(),
            ],
            spoolmandb_cache: test_upload_dir().join("spoolmandb.json"),
        })
        .unwrap(),
    );
    let r = half.search("jade", 5).await.unwrap();
    assert_eq!(r.results.len(), 1);
    assert_eq!(r.status.name, "SpoolmanDB");
}

/// A stand-in for a local model server (Ollama and others) speaking the
/// OpenAI chat API. It reads everything as the same eSUN spool.
type Seen = Arc<std::sync::Mutex<Vec<(Option<String>, Value)>>>;

async fn local_model() -> (String, Seen) {
    use axum::{Json, routing::post};
    let seen: Seen = Default::default();
    let log = seen.clone();
    let app = Router::new().route(
        "/v1/chat/completions",
        post(move |headers: HeaderMap, Json(body): Json<Value>| async move {
            let auth = headers
                .get(header::AUTHORIZATION)
                .map(|v| v.to_str().unwrap().to_string());
            log.lock().unwrap().push((auth, body));
            let draft = json!({
                "title": "eSUN PLA+ Cold White", "brand_name": "eSUN", "material_code": "PLA+",
                "color_name": "Cold White", "nozzle_temp_min_c": 205, "nozzle_temp_max_c": 225,
                "bed_temp_min_c": 60, "bed_temp_max_c": 80
            });
            Json(json!({
                "choices": [{
                    "finish_reason": "stop",
                    "message": { "role": "assistant", "content": format!("```json\n{draft}\n```") }
                }]
            }))
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (format!("http://{addr}"), seen)
}

#[tokio::test]
async fn choosing_the_ai_step() {
    let pool = test_db().await;
    let (base, seen) = local_model().await;
    let st = state(pool.clone());
    let (admin, _) = as_user_in(st.clone(), "chris").await;
    let (bob, _) = as_user_in(st.clone(), "bob").await;

    // Nothing chosen and no ANTHROPIC_API_KEY: no AI step.
    let (status, r) = call(&admin, Method::GET, "/admin/ai", None).await;
    assert_eq!(status, StatusCode::OK, "{r}");
    assert_eq!(r["provider"], "none");
    assert_eq!(r["from_environment"], true);
    assert_eq!(r["environment_key"], false);
    let (status, _) = call(&bob, Method::GET, "/admin/ai", None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Claude needs a key; a local model needs an address and a name.
    for (body, why) in [
        (json!({ "provider": "claude" }), "no key"),
        (
            json!({ "provider": "local", "model": "qwen2.5" }),
            "no address",
        ),
        (
            json!({ "provider": "local", "url": "ftp://x", "model": "m" }),
            "not http",
        ),
        (json!({ "provider": "local", "url": base }), "no model"),
        (json!({ "provider": "openai" }), "unknown"),
    ] {
        let (status, _) = call(&admin, Method::PUT, "/admin/ai", Some(body)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{why}");
    }
    let (status, _) = call(
        &bob,
        Method::PUT,
        "/admin/ai",
        Some(json!({ "provider": "none" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // A local model, with a key for the server.
    let (status, r) = call(
        &admin,
        Method::PUT,
        "/admin/ai",
        Some(json!({ "provider": "local", "url": format!("{base}/"), "model": "qwen2.5:7b", "api_key": "sk-local" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{r}");
    assert_eq!(r["provider"], "local");
    assert_eq!(r["from_environment"], false);
    assert_eq!(r["api_key_set"], true);
    assert_eq!(r["url"], format!("{base}/"));
    assert!(r.get("api_key").is_none(), "the key isn't sent back");

    let (status, r) = call(&admin, Method::POST, "/admin/ai/test", None).await;
    assert_eq!(status, StatusCode::OK, "{r}");
    assert_eq!(r["draft"]["brand_name"], "eSUN");
    // The local server's key isn't Claude's.
    let (status, _) = call(
        &admin,
        Method::PUT,
        "/admin/ai",
        Some(json!({ "provider": "claude" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (auth, body) = seen.lock().unwrap().pop().unwrap();
    assert_eq!(auth.as_deref(), Some("Bearer sk-local"));
    assert_eq!(body["model"], "qwen2.5:7b");
    assert_eq!(body["response_format"]["type"], "json_schema");

    // Saving without a key keeps it; an empty one removes it.
    let (_, r) = call(
        &admin,
        Method::PUT,
        "/admin/ai",
        Some(json!({ "provider": "local", "url": base, "model": "llava" })),
    )
    .await;
    assert_eq!(r["api_key_set"], true);
    let (_, r) = call(
        &admin,
        Method::PUT,
        "/admin/ai",
        Some(json!({ "provider": "local", "url": base, "model": "llava", "api_key": "" })),
    )
    .await;
    assert_eq!(r["api_key_set"], false);
    call(&admin, Method::POST, "/admin/ai/test", None).await;
    let (auth, _) = seen.lock().unwrap().pop().unwrap();
    assert_eq!(auth, None);

    // Claude with a key of its own.
    let (status, r) = call(
        &admin,
        Method::PUT,
        "/admin/ai",
        Some(json!({ "provider": "claude", "api_key": "sk-ant-test" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{r}");
    assert_eq!(r["provider"], "claude");

    // Turned off, and the choice is kept for the next start.
    let (_, r) = call(
        &admin,
        Method::PUT,
        "/admin/ai",
        Some(json!({ "provider": "none" })),
    )
    .await;
    assert_eq!(r["provider"], "none");
    let (status, _) = call(&admin, Method::POST, "/admin/ai/test", None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let restarted = ScraperService::new(&ScraperConfig::default(), None).unwrap();
    rollcall::repo::ai::apply(&pool, &restarted).await.unwrap();
    assert!(restarted.ai().is_none());
    call(
        &admin,
        Method::PUT,
        "/admin/ai",
        Some(json!({ "provider": "local", "url": base, "model": "llava" })),
    )
    .await;
    rollcall::repo::ai::apply(&pool, &restarted).await.unwrap();
    assert!(restarted.ai().is_some());
}

/// A simulated Bambu Lab printer: an MQTT broker and an FTPS server, both
/// over TLS with a self-signed certificate, as on the real thing.
mod sim_bambu {
    use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
    use serde_json::Value;
    use std::{collections::HashMap, sync::Arc};
    use tokio::{
        io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
        net::TcpListener,
        sync::{Mutex, mpsc},
    };
    use tokio_rustls::TlsAcceptor;

    pub struct Printer {
        pub mqtt_port: u16,
        pub ftps_port: u16,
        pub reports: mpsc::UnboundedSender<Value>,
    }

    /// Like the printers, FTPS data connections must resume a session from
    /// a control connection: sessions made on data connections are handed
    /// out but never kept, so they can't be resumed.
    #[derive(Debug)]
    struct ControlSessionsOnly(Arc<dyn rustls::server::StoresServerSessions>);

    impl rustls::server::StoresServerSessions for ControlSessionsOnly {
        fn put(&self, _: Vec<u8>, _: Vec<u8>) -> bool {
            true
        }
        fn get(&self, key: &[u8]) -> Option<Vec<u8>> {
            self.0.get(key)
        }
        fn take(&self, key: &[u8]) -> Option<Vec<u8>> {
            self.0.take(key)
        }
        fn can_cache(&self) -> bool {
            true
        }
    }

    /// For control connections (and MQTT), and for FTPS data connections.
    fn acceptor() -> (TlsAcceptor, TlsAcceptor) {
        let cert = rcgen::generate_simple_self_signed(vec!["bambu-printer".into()]).unwrap();
        let der = CertificateDer::from(cert.cert.der().to_vec());
        let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(cert.signing_key.serialize_der()));
        let config = rustls::ServerConfig::builder_with_provider(Arc::new(
            rustls::crypto::ring::default_provider(),
        ))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![der], key)
        .unwrap();
        let mut data = config.clone();
        data.session_storage = Arc::new(ControlSessionsOnly(config.session_storage.clone()));
        (
            TlsAcceptor::from(Arc::new(config)),
            TlsAcceptor::from(Arc::new(data)),
        )
    }

    /// Whether a data connection resumed a control connection's session.
    fn resumed(d: &tokio_rustls::server::TlsStream<tokio::net::TcpStream>) -> bool {
        d.get_ref().1.handshake_kind() == Some(rustls::HandshakeKind::Resumed)
    }

    async fn read_packet<R: AsyncReadExt + Unpin>(r: &mut R) -> Option<(u8, Vec<u8>)> {
        let kind = r.read_u8().await.ok()?;
        let (mut len, mut mult) = (0usize, 1usize);
        loop {
            let b = r.read_u8().await.ok()?;
            len += (b & 0x7f) as usize * mult;
            mult *= 128;
            if b & 0x80 == 0 {
                break;
            }
        }
        let mut body = vec![0; len];
        r.read_exact(&mut body).await.ok()?;
        Some((kind, body))
    }

    fn publish(topic: &str, payload: &[u8]) -> Vec<u8> {
        let mut body = (topic.len() as u16).to_be_bytes().to_vec();
        body.extend_from_slice(topic.as_bytes());
        body.extend_from_slice(payload);
        let mut out = vec![0x30];
        let mut len = body.len();
        loop {
            let mut b = (len % 128) as u8;
            len /= 128;
            if len > 0 {
                b |= 0x80;
            }
            out.push(b);
            if len == 0 {
                break;
            }
        }
        out.extend_from_slice(&body);
        out
    }

    pub async fn start(serial: &str, code: &str, files: HashMap<String, Vec<u8>>) -> Printer {
        let (tls, data_tls) = acceptor();
        let (tx, rx) = mpsc::unbounded_channel::<Value>();
        let rx = Arc::new(Mutex::new(rx));

        let mqtt = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mqtt_port = mqtt.local_addr().unwrap().port();
        let (acc, topic, code_m) = (
            tls.clone(),
            format!("device/{serial}/report"),
            code.to_string(),
        );
        tokio::spawn(async move {
            loop {
                let (tcp, _) = mqtt.accept().await.unwrap();
                let Ok(mut s) = acc.accept(tcp).await else {
                    continue;
                };
                let Some((0x10, connect)) = read_packet(&mut s).await else {
                    continue;
                };
                let ok = connect
                    .windows(code_m.len())
                    .any(|w| w == code_m.as_bytes());
                s.write_all(&[0x20, 2, 0, if ok { 0 } else { 5 }])
                    .await
                    .unwrap();
                if !ok {
                    continue;
                }
                let rx = rx.clone();
                let topic = topic.clone();
                let mut rx = rx.lock().await;
                loop {
                    tokio::select! {
                        p = read_packet(&mut s) => match p {
                            Some((0x82, body)) => {
                                s.write_all(&[0x90, 3, body[0], body[1], 0]).await.unwrap();
                            }
                            Some((0xc0, _)) => s.write_all(&[0xd0, 0]).await.unwrap(),
                            Some(_) => {}
                            None => break,
                        },
                        r = rx.recv() => match r {
                            Some(v) => s.write_all(&publish(&topic, v.to_string().as_bytes())).await.unwrap(),
                            None => return,
                        },
                    }
                }
            }
        });

        let ftps = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let ftps_port = ftps.local_addr().unwrap().port();
        let (control_acc, code_f, files) = (tls, code.to_string(), Arc::new(files));
        tokio::spawn(async move {
            loop {
                let (tcp, _) = ftps.accept().await.unwrap();
                let Ok(s) = control_acc.accept(tcp).await else {
                    continue;
                };
                let (acc, code, files) = (data_tls.clone(), code_f.clone(), files.clone());
                tokio::spawn(async move {
                    let mut s = BufReader::new(s);
                    s.get_mut().write_all(b"220 Bambu\r\n").await.unwrap();
                    let mut data: Option<TcpListener> = None;
                    loop {
                        let mut line = String::new();
                        if s.read_line(&mut line).await.unwrap_or(0) == 0 {
                            return;
                        }
                        let line = line.trim_end();
                        let (cmd, arg) = line.split_once(' ').unwrap_or((line, ""));
                        let reply: String = match cmd {
                            "USER" => "331 password\r\n".into(),
                            "PASS" if arg == code => "230 in\r\n".into(),
                            "PASS" => "530 no\r\n".into(),
                            "PBSZ" | "PROT" | "TYPE" => "200 ok\r\n".into(),
                            "PASV" => {
                                let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
                                let p = l.local_addr().unwrap().port();
                                data = Some(l);
                                format!(
                                    "227 Entering Passive Mode (10,0,0,9,{},{}).\r\n",
                                    p / 256,
                                    p % 256
                                )
                            }
                            "RETR" => match (files.get(arg), data.take()) {
                                (Some(bytes), Some(l)) => {
                                    s.get_mut().write_all(b"150 sending\r\n").await.unwrap();
                                    let (tcp, _) = l.accept().await.unwrap();
                                    let mut d = acc.accept(tcp).await.unwrap();
                                    if !resumed(&d) {
                                        "522 SSL connection failed: session reuse required\r\n"
                                            .into()
                                    } else {
                                        d.write_all(bytes).await.unwrap();
                                        d.shutdown().await.unwrap();
                                        "226 done\r\n".into()
                                    }
                                }
                                _ => "550 no such file\r\n".into(),
                            },
                            // The names in a folder; the later in the alphabet, the newer.
                            "NLST" => match data.take() {
                                Some(l) => {
                                    let dir = format!("{}/", arg.trim_end_matches('/'));
                                    // Files, and the folders that hold the rest.
                                    let names: String = files
                                        .keys()
                                        .filter_map(|k| k.strip_prefix(&dir))
                                        .filter_map(|n| n.split('/').next())
                                        .collect::<std::collections::BTreeSet<_>>()
                                        .into_iter()
                                        .map(|n| format!("{n}\r\n"))
                                        .collect();
                                    s.get_mut().write_all(b"150 listing\r\n").await.unwrap();
                                    let (tcp, _) = l.accept().await.unwrap();
                                    let mut d = acc.accept(tcp).await.unwrap();
                                    if !resumed(&d) {
                                        "522 SSL connection failed: session reuse required\r\n"
                                            .into()
                                    } else {
                                        d.write_all(names.as_bytes()).await.unwrap();
                                        d.shutdown().await.unwrap();
                                        "226 done\r\n".into()
                                    }
                                }
                                None => "425 no data connection\r\n".into(),
                            },
                            "MDTM" => {
                                let mut keys: Vec<_> = files.keys().collect();
                                keys.sort();
                                match keys.iter().position(|k| *k == arg) {
                                    Some(i) => format!("213 202612010000{i:02}\r\n"),
                                    None => "550 no such file\r\n".into(),
                                }
                            }
                            "QUIT" => {
                                let _ = s.get_mut().write_all(b"221 bye\r\n").await;
                                return;
                            }
                            _ => "502 no\r\n".into(),
                        };
                        s.get_mut().write_all(reply.as_bytes()).await.unwrap();
                    }
                });
            }
        });
        Printer {
            mqtt_port,
            ftps_port,
            reports: tx,
        }
    }

    /// A 3MF as Bambu Studio sends it, with one plate's G-code.
    pub fn three_mf(filament_type: &str, color: &str, profile: &str, grams: &str) -> Vec<u8> {
        use std::io::Write;
        let gcode = format!(
            "; BambuStudio 02.04.00.70\n; filament: 1\n; total filament weight [g] : {grams}\n\
             ; CONFIG_BLOCK_START\n; filament_settings_id = \"{profile}\"\n; filament_type = {filament_type}\n\
             ; filament_colour = {color}\n; printer_settings_id = \"Bambu Lab X1 Carbon 0.4 nozzle\"\n; CONFIG_BLOCK_END\n"
        );
        let mut out = std::io::Cursor::new(Vec::new());
        let mut z = zip::ZipWriter::new(&mut out);
        z.start_file(
            "Metadata/plate_1.gcode",
            zip::write::SimpleFileOptions::default(),
        )
        .unwrap();
        z.write_all(gcode.as_bytes()).unwrap();
        z.finish().unwrap();
        out.into_inner()
    }
}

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
        Some(json!({"kind": "bambu", "host": "127.0.0.1", "serial": "01S00A"})),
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
            json!({"kind": "bambu", "host": "127.0.0.1", "serial": "01S00A",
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
            reach: rollcall::net::Reach::Anywhere,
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
            reach: rollcall::net::Reach::Anywhere,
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
    for _ in 0..40 {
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
    // matched by name: a newer temp-named slice replaces it, and the next
    // print the printer reports is taken as it, under the printer's name.
    let (_, first) = post_slice(&app, ".111.0", &orca_gcode(&[("Generic PETG", "3")])).await;
    let (status, slice) = post_slice(&app, ".222.0", &orca_gcode(&[("Generic PETG", "4")])).await;
    assert_eq!(status, StatusCode::CREATED, "{slice}");
    let (status, _) = call(
        &app,
        Method::GET,
        &format!("/prints/{}", first["id"].as_str().unwrap()),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "the older temp slice stayed");
    send(
        json!({"print": {"gcode_state": "PREPARE", "subtask_name": "Star Ornament_plate_1", "task_id": "0",
        "gcode_file": "/data/Metadata/plate_1.gcode", "gcode_start_time": "1764518000"}}),
    );
    send(json!({"print": {"gcode_state": "RUNNING", "mc_percent": 50, "ams": {"tray_now": "2"}}}));
    send(json!({"print": {"gcode_state": "FINISH", "mc_percent": 100}}));
    let mut done = Value::Null;
    for _ in 0..40 {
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
    // No second "needs grams" print for the same job.
    let list = prints().await;
    assert_eq!(list.as_array().unwrap().len(), 6, "{list}");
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
            json!({"kind": "bambu", "host": "127.0.0.1", "serial": "01P00A",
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
            reach: rollcall::net::Reach::Anywhere,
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
    let (seen, _) = match_tags(&pool, owner, pid, &tags, &seen).await.unwrap();
    let (_, changed) = match_tags(&pool, owner, pid, &tags, &seen).await.unwrap();
    assert!(!changed);
    assert_eq!(
        seen.get(&1),
        Some(&TagSeen {
            tag: uuid_red.into(),
            spool_id: Some(red.parse().unwrap())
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

/// A Moonraker that serves a print history the test changes as it goes.
mod sim_moonraker {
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
                        Json(json!({"result": {"eventtime": 1.0, "status": {
                            "print_stats": {"state": state, "filename": "Gear.gcode"},
                            "virtual_sdcard": {"progress": 0.5}}}}))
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
        Some(json!({"kind": "moonraker", "host": "127.0.0.1", "enabled": false})),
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
        public_only: false,
    };

    // A wrong key is turned away, in words the person can act on.
    let wrong = moonraker::Client::new(target("nope")).status().await;
    assert!(matches!(wrong, Err(moonraker::Error::Denied)));
    // An owner who may not reach the local network doesn't get through by
    // name: the address is checked as the client connects.
    let refused = moonraker::Client::new(moonraker::Target {
        base: moonraker::base_url(&format!("localhost:{port}")),
        public_only: true,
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
            "filament_colors": ["#FF0000", "#0000FF"], "filament_total": 5000.0}});
    sim.jobs.lock().unwrap().insert(0, gear.clone());
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    assert_eq!(live.read().await.progress, Some(50));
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
    for _ in 0..100 {
        if prints().await.as_array().unwrap().len() >= 3 {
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
    sim.jobs.lock().unwrap().insert(
        0,
        json!({"job_id": "000006", "filename": "Gear.gcode", "exists": true,
            "status": "completed", "filament_used": 900.0,
            "metadata": {"filament_weights": [3.0], "filament_total": 900.0}}),
    );
    for _ in 0..100 {
        if prints().await.as_array().unwrap().len() >= 4 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    let list = prints().await;
    assert_eq!(list.as_array().unwrap().len(), 4, "{list}");
    assert_eq!(list[0]["name"], "Gear");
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
        json!({"kind": "moonraker", "host": "voron.local", "secret": "k",
        "enabled": false}),
    )
    .await;
    assert_eq!(body["has_secret"], true);
    let (_, body) =
        save(json!({"kind": "moonraker", "host": "voron.local", "enabled": false})).await;
    assert_eq!(body["has_secret"], true);
    let (status, _) = save(json!({"kind": "bambu", "host": "10.0.0.2", "serial": "01S",
        "enabled": false}))
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (_, body) = save(json!({"kind": "bambu", "host": "10.0.0.2", "serial": "01S",
        "secret": "12345678", "enabled": false}))
    .await;
    assert_eq!(body["kind"], "bambu");
    let (_, body) =
        save(json!({"kind": "moonraker", "host": "voron.local", "enabled": false})).await;
    assert_eq!(body["has_secret"], false);

    // Nor is it sent to a new address: changing the address drops the key
    // unless it is entered again with it.
    let (_, body) = save(
        json!({"kind": "moonraker", "host": "voron.local", "secret": "k",
        "enabled": false}),
    )
    .await;
    assert_eq!(body["has_secret"], true);
    let (_, body) =
        save(json!({"kind": "moonraker", "host": " VORON.local ", "enabled": false})).await;
    assert_eq!(
        body["has_secret"], true,
        "the same address, written differently"
    );
    let (_, body) =
        save(json!({"kind": "moonraker", "host": "elsewhere.example", "enabled": false})).await;
    assert_eq!(body["host"], "elsewhere.example");
    assert_eq!(body["has_secret"], false, "{body}");
    let (_, body) = save(
        json!({"kind": "moonraker", "host": "voron.local:7125", "secret": "k2",
        "enabled": false}),
    )
    .await;
    assert_eq!(body["has_secret"], true);
    // A printer that needs its secret says so when the address changes.
    let (_, body) = save(
        json!({"kind": "prusalink", "host": "mk4.local", "secret": "pw",
        "enabled": false}),
    )
    .await;
    assert_eq!(body["has_secret"], true);
    let (status, body) =
        save(json!({"kind": "prusalink", "host": "10.0.0.9", "enabled": false})).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    let (_, body) = save(json!({"kind": "prusalink", "host": "mk4.local", "enabled": false})).await;
    assert_eq!(body["has_secret"], true, "refused, so nothing changed");
}

/// A Prusa printer's PrusaLink, behind HTTP Digest sign-in.
mod sim_prusalink {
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
        Some(json!({"kind": "prusalink", "host": "127.0.0.1", "username": "maker"})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, body) = call(
        &app,
        Method::PUT,
        &path,
        Some(
            json!({"kind": "prusalink", "host": "127.0.0.1", "username": "maker",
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
        public_only: false,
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

#[tokio::test]
async fn power_costs_and_planned_filaments() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "alice").await;
    let (bob, _) = as_user(&pool, "bob").await;

    // Electricity at 0.30 a kWh, and a default printer drawing 200 W.
    let (_, settings) = call(&app, Method::GET, "/settings", None).await;
    assert_eq!(settings["electricity_rate"], Value::Null);
    let mut body = settings.clone();
    body["electricity_rate"] = json!(-1);
    let (status, _) = call(&app, Method::PUT, "/settings", Some(body.clone())).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    // Five decimal places, as a bill gives them, are kept.
    body["electricity_rate"] = json!(0.10263);
    let (status, kept) = call(&app, Method::PUT, "/settings", Some(body.clone())).await;
    assert_eq!(status, StatusCode::OK, "{kept}");
    assert_eq!(kept["electricity_rate"], 0.10263);
    body["electricity_rate"] = json!(0.3);
    let (status, settings) = call(&app, Method::PUT, "/settings", Some(body)).await;
    assert_eq!(status, StatusCode::OK, "{settings}");
    assert_eq!(settings["electricity_rate"], 0.3);
    let (status, printer) = call(
        &app,
        Method::POST,
        "/printers",
        Some(json!({ "name": "X1C", "is_default": true, "power_w": 200 })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{printer}");
    assert_eq!(printer["power_w"], 200);

    let (_, red) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Red", "#ff0000", 900.0)),
    )
    .await;
    let red_filament = red["filament_id"].as_str().unwrap().to_string();
    call(
        &app,
        Method::PUT,
        "/slicer-profiles",
        Some(json!({ "name": "Red PETG (Rollcall)", "filament_id": red_filament })),
    )
    .await;

    // The slicer's estimate is the print's time: 1.5 h at 200 W = 0.3 kWh = 0.09.
    let gcode = orca_gcode(&[("Red PETG (Rollcall)", "100")])
        + "; estimated printing time (normal mode) = 1h 30m\n";
    let (status, print) = post_gcode(&app, "Gear.gcode", &gcode).await;
    assert_eq!(status, StatusCode::CREATED, "{print}");
    assert_eq!(print["duration_s"], 5400);
    assert_eq!(print["power_cost"], 0.09);
    assert_eq!(print["power_currency"], "USD");
    let id = print["id"].as_str().unwrap().to_string();

    // A project; the print is in it and ran 3 h by hand.
    let (_, project) = call(
        &app,
        Method::POST,
        "/projects",
        Some(json!({ "name": "Clock" })),
    )
    .await;
    let pid = project["id"].as_str().unwrap().to_string();
    let (status, p) = call(
        &app,
        Method::PUT,
        &format!("/prints/{id}"),
        Some(json!({ "project_id": pid, "outcome": "success", "duration_s": 10800 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{p}");
    assert_eq!(p["power_cost"], 0.18);
    // Left out, the time stays.
    let (_, p) = call(
        &app,
        Method::PUT,
        &format!("/prints/{id}"),
        Some(json!({ "project_id": pid, "outcome": "success" })),
    )
    .await;
    assert_eq!(p["duration_s"], 10800);
    let (status, _) = call(
        &app,
        Method::PUT,
        &format!("/prints/{id}"),
        Some(json!({ "project_id": pid, "outcome": "success", "duration_s": -5 })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (_, project) = call(&app, Method::GET, &format!("/projects/{pid}"), None).await;
    assert_eq!(project["hours"], 3.0);
    assert_eq!(project["power_cost"], 0.18);
    assert_eq!(project["power_currency"], "USD");
    let (_, usage) = call(&app, Method::GET, "/stats/usage", None).await;
    assert_eq!(usage["totals"]["hours"], 3.0);
    assert_eq!(usage["totals"]["power_cost"], 0.18);

    // Plan 1 kg of red for the project: 100 g used, 800 g left, 100 g short.
    let plan = format!("/projects/{pid}/filaments");
    let (status, planned) = call(&app, Method::GET, &plan, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(planned, json!([]));
    let (status, planned) = call(
        &app,
        Method::PUT,
        &plan,
        Some(json!([{ "filament_id": red_filament, "grams": 1000 }])),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{planned}");
    assert_eq!(planned[0]["color_name"], "Red");
    assert_eq!(planned[0]["grams"], 1000.0);
    assert_eq!(planned[0]["used_g"], 100.0);
    assert_eq!(planned[0]["in_stock_g"], 800.0);
    assert_eq!(planned[0]["short_g"], 100.0);
    // Listed twice, no grams, or someone else's project: refused.
    let (status, _) = call(
        &app,
        Method::PUT,
        &plan,
        Some(json!([
            { "filament_id": red_filament, "grams": 10 },
            { "filament_id": red_filament, "grams": 20 }
        ])),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = call(
        &app,
        Method::PUT,
        &plan,
        Some(json!([{ "filament_id": red_filament, "grams": 0 }])),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = call(&bob, Method::GET, &plan, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = call(&bob, Method::PUT, &plan, Some(json!([]))).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    // Enough of it planned away: nothing short.
    let (_, planned) = call(
        &app,
        Method::PUT,
        &plan,
        Some(json!([{ "filament_id": red_filament, "grams": 500 }])),
    )
    .await;
    assert_eq!(planned[0]["short_g"], 0.0);
    // An empty list clears it.
    let (_, planned) = call(&app, Method::PUT, &plan, Some(json!([]))).await;
    assert_eq!(planned, json!([]));

    // Taking the rate away changes no print already priced: it keeps what
    // it cost at the rate it was logged at. A print logged now has no cost.
    let (_, mut body) = call(&app, Method::GET, "/settings", None).await;
    body["electricity_rate"] = Value::Null;
    call(&app, Method::PUT, "/settings", Some(body)).await;
    let (_, p) = call(&app, Method::GET, &format!("/prints/{id}"), None).await;
    assert_eq!(p["duration_s"], 10800);
    assert_eq!(p["power_cost"], 0.18);
    let gcode = orca_gcode(&[("Red PETG (Rollcall)", "10")])
        + "; estimated printing time (normal mode) = 1h 0m\n";
    let (status, unpriced) = post_gcode(&app, "Washer.gcode", &gcode).await;
    assert_eq!(status, StatusCode::CREATED, "{unpriced}");
    assert_eq!(unpriced["duration_s"], 3600);
    assert_eq!(unpriced["power_cost"], Value::Null);
    assert_eq!(unpriced["power_wh"], 200.0);

    // Two default printers can't break the prints list. PostgreSQL and
    // SQLite refuse the second one outright; MySQL and MariaDB have no rule
    // against it, so there it really happens here.
    let (status, second) = call(
        &app,
        Method::POST,
        "/printers",
        Some(json!({ "name": "A1", "power_w": 100 })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{second}");
    let _ = pool
        .run(rollcall::db::q("UPDATE printers SET is_default = true"))
        .await;
    let (status, list) = call(&app, Method::GET, "/prints", None).await;
    assert_eq!(status, StatusCode::OK, "{list}");
}

#[tokio::test]
async fn projects_failed_prints_and_usage() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "alice").await;
    let (bob, _) = as_user(&pool, "bob").await;
    let (_, spool) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Green", "#00ff00", 800.0)),
    )
    .await;
    let id = spool["id"].as_str().unwrap().to_string();
    let weight = format!("/spools/{id}/weight");
    for (name, grams) in [("Bracket", -42.5), ("Hinge", -20.0)] {
        let (status, _) = call(
            &app,
            Method::POST,
            &weight,
            Some(json!({ "kind": "print", "delta_g": grams, "print_name": name })),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
    }
    let (_, list) = call(&app, Method::GET, "/prints", None).await;
    let hinge = list[0]["id"].as_str().unwrap().to_string();
    let bracket = list[1]["id"].as_str().unwrap().to_string();
    assert_eq!(list[0]["outcome"], "success");
    assert_eq!(list[0]["project_id"], Value::Null);

    // A project; names are unique per account, ignoring case.
    let (status, project) = call(
        &app,
        Method::POST,
        "/projects",
        Some(json!({ "name": "Shelf", "notes": "  " })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{project}");
    assert_eq!(project["notes"], Value::Null);
    assert_eq!(project["print_count"], 0);
    let pid = project["id"].as_str().unwrap().to_string();
    let (status, _) = call(
        &app,
        Method::POST,
        "/projects",
        Some(json!({ "name": "shelf" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    let (status, _) = call(
        &bob,
        Method::POST,
        "/projects",
        Some(json!({ "name": "Shelf" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let (status, _) = call(
        &app,
        Method::POST,
        "/projects",
        Some(json!({ "name": " " })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // Put both prints in it; one failed.
    let (status, p) = call(
        &app,
        Method::PUT,
        &format!("/prints/{bracket}"),
        Some(json!({ "project_id": pid, "outcome": "success" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{p}");
    assert_eq!(p["project_name"], "Shelf");
    let (_, p) = call(
        &app,
        Method::PUT,
        &format!("/prints/{hinge}"),
        Some(json!({ "project_id": pid, "outcome": "failed" })),
    )
    .await;
    assert_eq!(p["outcome"], "failed");
    // Setting the same again is fine (MySQL calls that no change).
    let (status, _) = call(
        &app,
        Method::PUT,
        &format!("/prints/{hinge}"),
        Some(json!({ "project_id": pid, "outcome": "failed" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    // Someone else's print, or a project that isn't yours, can't be used.
    let (status, _) = call(
        &bob,
        Method::PUT,
        &format!("/prints/{hinge}"),
        Some(json!({ "project_id": null, "outcome": "success" })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (_, bobs) = call(&bob, Method::GET, "/projects", None).await;
    let bobs = bobs[0]["id"].as_str().unwrap().to_string();
    let (status, _) = call(
        &app,
        Method::PUT,
        &format!("/prints/{hinge}"),
        Some(json!({ "project_id": bobs, "outcome": "failed" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // The project adds up its prints.
    let (_, project) = call(&app, Method::GET, &format!("/projects/{pid}"), None).await;
    assert_eq!(project["print_count"], 2);
    assert_eq!(project["failed_count"], 1);
    assert_eq!(project["grams"], 62.5);
    // 62.5 g of a 1000 g spool at 19.99.
    assert_eq!(project["costs"]["USD"], 1.25);
    let (_, only) = call(
        &app,
        Method::GET,
        &format!("/prints?project_id={pid}"),
        None,
    )
    .await;
    assert_eq!(only.as_array().unwrap().len(), 2);

    // Usage: totals, this month, by material and brand, failed waste.
    let (status, usage) = call(&app, Method::GET, "/stats/usage?months=3", None).await;
    assert_eq!(status, StatusCode::OK, "{usage}");
    assert_eq!(usage["totals"]["prints"], 2);
    assert_eq!(usage["totals"]["failed_prints"], 1);
    assert_eq!(usage["totals"]["grams"], 62.5);
    assert_eq!(usage["totals"]["failed_grams"], 20.0);
    assert_eq!(usage["totals"]["failed_costs"]["USD"], 0.4);
    let months = usage["months"].as_array().unwrap();
    assert_eq!(months.len(), 3);
    assert_eq!(months[2]["grams"], 62.5);
    assert_eq!(months[0]["grams"], 0.0);
    assert_eq!(usage["by_material"][0]["name"], "PETG");
    assert_eq!(usage["by_brand"][0]["prints"], 2);
    assert_eq!(usage["top_projects"][0]["name"], "Shelf");
    let (_, theirs) = call(&bob, Method::GET, "/stats/usage", None).await;
    assert_eq!(theirs["totals"]["prints"], 0);
    assert_eq!(theirs["months"].as_array().unwrap().len(), 12);

    // A month is a month on the reader's clock, which the page sends as
    // minutes ahead of UTC. Half past midnight UTC on the first is this
    // month in UTC and still last month an hour to the west.
    use chrono::Datelike;
    let now = chrono::Utc::now();
    let first = now
        .date_naive()
        .with_day(1)
        .unwrap()
        .and_hms_opt(0, 30, 0)
        .unwrap()
        .and_utc();
    pool.run(rollcall::db::q("UPDATE prints SET finished_at = $1").bind(first))
        .await
        .unwrap();
    let (_, utc) = call(&app, Method::GET, "/stats/usage?months=3", None).await;
    assert_eq!(utc["months"][2]["grams"], 62.5, "{utc}");
    let (_, same) = call(&app, Method::GET, "/stats/usage?months=3&tz=0", None).await;
    assert_eq!(same["months"], utc["months"]);
    let (status, west) = call(&app, Method::GET, "/stats/usage?months=3&tz=-60", None).await;
    assert_eq!(status, StatusCode::OK, "{west}");
    // In the first hour of a UTC month, "this month" out west is last month too.
    let wests_month = (now - chrono::Duration::hours(1)).month();
    let at = if wests_month == now.month() { 1 } else { 2 };
    assert_eq!(west["months"][at]["grams"], 62.5, "{west}");
    assert_eq!(west["totals"]["grams"], 62.5, "{west}");
    let (_, east) = call(&app, Method::GET, "/stats/usage?months=3&tz=600", None).await;
    assert_eq!(east["months"][2]["grams"], 62.5, "{east}");
    for bad in ["841", "-900", "east"] {
        let uri = format!("/stats/usage?tz={bad}");
        let (status, body) = call(&app, Method::GET, &uri, None).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}: {body}");
    }

    // Renaming and archiving; deleting keeps the prints.
    let (status, renamed) = call(
        &app,
        Method::PUT,
        &format!("/projects/{pid}"),
        Some(json!({ "name": "Wall shelf", "archived": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{renamed}");
    assert_eq!(renamed["archived"], true);
    let (status, _) = call(&bob, Method::DELETE, &format!("/projects/{pid}"), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = call(&app, Method::DELETE, &format!("/projects/{pid}"), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, list) = call(&app, Method::GET, "/prints", None).await;
    assert_eq!(list.as_array().unwrap().len(), 2);
    assert_eq!(list[0]["project_id"], Value::Null);
    assert_eq!(list[0]["outcome"], "failed");
}

/// A webhook receiver on a random local port: what it got, as JSON.
async fn webhook_receiver() -> (String, Arc<std::sync::Mutex<Vec<(HeaderMap, Value)>>>) {
    let got: Arc<std::sync::Mutex<Vec<(HeaderMap, Value)>>> = Default::default();
    let keep = got.clone();
    let app = Router::new().route(
        "/hook",
        axum::routing::post(move |headers: HeaderMap, body: String| {
            let keep = keep.clone();
            async move {
                let v = serde_json::from_str(&body).unwrap_or(Value::String(body));
                keep.lock().unwrap().push((headers, v));
                StatusCode::NO_CONTENT
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (format!("http://{addr}/hook"), got)
}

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

    // A spool that has dried for as long as its filament takes.
    let wet_uuid: uuid::Uuid = wet_id.parse().unwrap();
    pool.run(
        q("UPDATE filaments SET drying_time_min = 240 \
           WHERE id = (SELECT filament_id FROM spools WHERE id = $1)")
        .bind(wet_uuid),
    )
    .await
    .unwrap();
    pool.run(
        q("UPDATE spools SET status = 'drying', updated_at = $1 WHERE id = $2")
            .bind(rollcall::db::now() - chrono::Duration::hours(3))
            .bind(wet_uuid),
    )
    .await
    .unwrap();
    st.notify.scan(me).await.unwrap();
    assert_eq!(got.lock().unwrap().len(), 5, "an hour to go");
    // The time it went to dry is kept, whatever changes on the spool after.
    pool.run(
        q("UPDATE notification_state SET created_at = $1 WHERE owner_id = $2 AND event_key = $3")
            .bind(rollcall::db::now() - chrono::Duration::hours(5))
            .bind(me)
            .bind(format!("drying:{wet_uuid}")),
    )
    .await
    .unwrap();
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
                .ends_with(": 4 h are up")
        );
    }
    // Out of the dryer, the mark goes.
    pool.run(q("UPDATE spools SET status = 'active' WHERE id = $1").bind(wet_uuid))
        .await
        .unwrap();
    st.notify.scan(me).await.unwrap();
    let marks: i64 = pool
        .scalar(
            q("SELECT count(*) FROM notification_state WHERE owner_id = $1 AND event_key LIKE 'dr%'")
                .bind(me),
        )
        .await
        .unwrap();
    assert_eq!(marks, 0);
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
        Some(json!({ "kind": "moonraker", "host": "192.0.2.1", "enabled": true })),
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
async fn a_scale_weighs_by_tag() {
    let pool = test_db().await;
    let app = app(pool).await;
    let (_, spool) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Green", "#00ff00", 800.0)),
    )
    .await;
    let id = spool["id"].as_str().unwrap().to_string();

    // The first time, with what an OpenSpool tag holds and its serial number.
    let open = format!(r#"{{"protocol":"openspool","type":"PETG","rollcall_id":"{id}"}}"#);
    let (status, r) = call(
        &app,
        Method::POST,
        "/spools/scale",
        Some(json!({ "spool": open, "tag_uid": "04:a2:3b:4c", "weight_g": 1000 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{r}");
    assert_eq!(r["changed"], true);
    assert_eq!(r["spool"]["remaining_weight_g"], 750.0);
    // Then by the serial number alone; the same reading again logs nothing.
    let (_, r) = call(
        &app,
        Method::POST,
        "/spools/scale",
        Some(json!({ "tag_uid": "04A23B4C", "weight_g": 1000.4 })),
    )
    .await;
    assert_eq!(r["changed"], false);
    let (_, r) = call(
        &app,
        Method::POST,
        "/spools/scale",
        Some(json!({ "tag_uid": "04a23b4c", "weight_g": 900 })),
    )
    .await;
    assert_eq!(r["spool"]["remaining_weight_g"], 650.0);
    let (_, history) = call(
        &app,
        Method::GET,
        &format!("/spools/{id}/weight-events"),
        None,
    )
    .await;
    assert_eq!(history[0]["kind"], "weigh_in");
    assert_eq!(history[0]["note"], "From the scale");

    // A link tag's address works too; unknown tags don't.
    let (status, _) = call(
        &app,
        Method::POST,
        "/spools/scale",
        Some(json!({ "spool": format!("https://r.example/spools/{id}"), "weight_g": 880 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = call(
        &app,
        Method::POST,
        "/spools/scale",
        Some(json!({ "tag_uid": "DEADBEEF", "weight_g": 880 })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = call(
        &app,
        Method::POST,
        "/spools/scale",
        Some(json!({ "weight_g": 880 })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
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

/// Waits until `check` holds, for a few seconds at most.
async fn until<F, Fut>(what: &str, mut check: F)
where
    F: FnMut() -> Fut,
    Fut: Future<Output = bool>,
{
    for _ in 0..400 {
        if check().await {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    panic!("waited too long for {what}");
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
        let config = rustls::ServerConfig::builder_with_provider(Arc::new(
            rustls::crypto::ring::default_provider(),
        ))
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

#[tokio::test]
async fn ai_assistants_over_mcp() {
    let pool = test_db().await;
    let app = app(pool).await;
    let rpc = |method: &str, params: Value| json!({ "jsonrpc": "2.0", "id": 7, "method": method, "params": params });
    let (status, init) = call(
        &app,
        Method::POST,
        "/mcp",
        Some(rpc("initialize", json!({ "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "t", "version": "1" } }))),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{init}");
    assert_eq!(init["id"], 7);
    assert_eq!(init["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(init["result"]["serverInfo"]["name"], "rollcall");
    // A notification gets no answer.
    let (status, _) = call(
        &app,
        Method::POST,
        "/mcp",
        Some(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" })),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED);

    // Looking only, until changes are allowed.
    let (_, list) = call(
        &app,
        Method::POST,
        "/mcp",
        Some(rpc("tools/list", json!({}))),
    )
    .await;
    let names: Vec<&str> = list["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert!(names.contains(&"search_spools"));
    assert!(!names.contains(&"log_print"));

    let (_, spool) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Green", "#00ff00", 800.0)),
    )
    .await;
    let id = spool["id"].as_str().unwrap().to_string();
    let (_, found) = call(
        &app,
        Method::POST,
        "/mcp",
        Some(rpc(
            "tools/call",
            json!({ "name": "search_spools", "arguments": { "material": "petg" } }),
        )),
    )
    .await;
    assert_eq!(found["result"]["isError"], false, "{found}");
    assert_eq!(found["result"]["structuredContent"]["count"], 1);
    assert_eq!(
        found["result"]["structuredContent"]["spools"][0]["color"],
        "Green"
    );
    // By finish, which a spool's summary has with all its colors.
    let mut silk = new_spool("Silk Copper", "#b87333", 1000.0);
    silk["filament"]["color_hexes"] = json!(["#b87333", "#ffd700"]);
    let (_, silk) = call(&app, Method::POST, "/spools", Some(silk)).await;
    let search = |finish: &str| {
        rpc(
            "tools/call",
            json!({ "name": "search_spools", "arguments": { "finish": finish } }),
        )
    };
    let (_, found) = call(&app, Method::POST, "/mcp", Some(search("silk"))).await;
    let content = &found["result"]["structuredContent"];
    assert_eq!(content["count"], 1, "{found}");
    assert_eq!(content["spools"][0]["finish"], "silk");
    assert_eq!(
        content["spools"][0]["color_hexes"],
        json!(["#B87333", "#FFD700"])
    );
    let (_, found) = call(&app, Method::POST, "/mcp", Some(search("shiny"))).await;
    assert_eq!(found["result"]["isError"], true, "{found}");
    let silk = format!("/spools/{}", silk["id"].as_str().unwrap());
    call(&app, Method::DELETE, &silk, None).await;

    let log = rpc(
        "tools/call",
        json!({ "name": "log_print", "arguments": { "spool": id, "grams": 25, "name": "Clip" } }),
    );
    let (_, refused) = call(&app, Method::POST, "/mcp", Some(log.clone())).await;
    assert_eq!(refused["result"]["isError"], true);
    let (_, after) = call(&app, Method::GET, &format!("/spools/{id}"), None).await;
    assert_eq!(after["remaining_weight_g"], 800.0);

    // Allowed: it logs the print.
    let (_, s) = call(&app, Method::GET, "/mcp/settings", None).await;
    assert_eq!(s["write"], false);
    let (status, _) = call(
        &app,
        Method::PUT,
        "/mcp/settings",
        Some(json!({ "write": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, done) = call(&app, Method::POST, "/mcp", Some(log)).await;
    assert_eq!(done["result"]["isError"], false, "{done}");
    assert_eq!(
        done["result"]["structuredContent"]["spool"]["remaining_g"],
        775.0
    );
    let (_, prints) = call(&app, Method::GET, "/prints", None).await;
    assert_eq!(prints[0]["name"], "Clip");
    let (_, set) = call(
        &app,
        Method::POST,
        "/mcp",
        Some(rpc(
            "tools/call",
            json!({ "name": "set_remaining", "arguments": { "spool": id, "grams": 500 } }),
        )),
    )
    .await;
    assert_eq!(
        set["result"]["structuredContent"]["spool"]["remaining_g"], 500.0,
        "{set}"
    );

    let (_, summary) = call(
        &app,
        Method::POST,
        "/mcp",
        Some(rpc(
            "tools/call",
            json!({ "name": "inventory_summary", "arguments": {} }),
        )),
    )
    .await;
    assert_eq!(
        summary["result"]["structuredContent"]["stats"]["spools_in_stock"],
        1
    );
    let (_, unknown) = call(
        &app,
        Method::POST,
        "/mcp",
        Some(rpc(
            "tools/call",
            json!({ "name": "nope", "arguments": {} }),
        )),
    )
    .await;
    assert_eq!(unknown["error"]["code"], -32602);
    let (_, missing) = call(&app, Method::POST, "/mcp", Some(rpc("nope", json!({})))).await;
    assert_eq!(missing["error"]["code"], -32601);
}

#[tokio::test]
async fn several_spools_fill_several_slots() {
    let pool = test_db().await;
    let app = app(pool).await;
    let mut three = new_spool("Red", "c00", 0.0);
    three.as_object_mut().unwrap().remove("remaining_weight_g");
    three["initial_weight_g"] = json!(3000);
    three["spool_count"] = json!(3);
    three["purchase_price"] = json!(60);
    let (_, three) = call(&app, Method::POST, "/spools", Some(three)).await;
    let three = three["id"].as_str().unwrap().to_string();
    let (_, one) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Blue", "00c", 900.0)),
    )
    .await;
    let one = one["id"].as_str().unwrap().to_string();
    let mut printers = Vec::new();
    for name in ["X1C", "P1S"] {
        let (status, p) = call(
            &app,
            Method::POST,
            "/printers",
            Some(json!({ "name": name })),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{p}");
        printers.push(p["id"].as_str().unwrap().to_string());
    }
    let put = |printer: &str, slot: i32, spool: &str| {
        let app = app.clone();
        let uri = format!("/printers/{printer}/slots/{slot}");
        let body = json!({ "spool_id": spool });
        async move { call(&app, Method::PUT, &uri, Some(body)).await }
    };
    let get = |id: &str| {
        let app = app.clone();
        let uri = format!("/spools/{id}");
        async move { call(&app, Method::GET, &uri, None).await.1 }
    };

    // Picking an entry of three for a slot takes one spool out, opened, into
    // its own entry; the other two stay sealed.
    let (status, a) = put(&printers[0], 0, &three).await;
    assert_eq!(status, StatusCode::OK, "{a}");
    let first = a[0]["spool_id"].as_str().unwrap().to_string();
    assert_ne!(first, three);
    let f = get(&first).await;
    assert_eq!(f["spool_count"], 1, "{f}");
    assert_eq!(f["status"], "active");
    assert_eq!(f["remaining_weight_g"], 1000.0);
    assert_eq!(f["purchase_price"], 20.0);
    let rest = get(&three).await;
    assert_eq!(rest["spool_count"], 2, "{rest}");
    assert_eq!(rest["initial_weight_g"], 2000.0);
    assert_eq!(rest["remaining_weight_g"], 2000.0);
    assert_eq!(rest["status"], "sealed");
    assert_eq!(rest["purchase_price"], 40.0);

    // Picking the same spool for its slot again changes nothing.
    let (_, again) = put(&printers[0], 0, &first).await;
    assert_eq!(again, json!([{"slot": 0, "spool_id": first}]));

    // Another printer takes another; then the last one is a single spool.
    let (_, b) = put(&printers[1], 2, &three).await;
    let second = b[0]["spool_id"].as_str().unwrap().to_string();
    assert!(second != three && second != first);
    assert_eq!(get(&three).await["spool_count"], 1);
    let (_, a) = put(&printers[0], 1, &three).await;
    assert_eq!(
        a,
        json!([{"slot": 0, "spool_id": first}, {"slot": 1, "spool_id": three}])
    );

    // A single spool moves.
    let (_, b) = put(&printers[1], 0, &one).await;
    assert_eq!(
        b,
        json!([{"slot": 0, "spool_id": one}, {"slot": 2, "spool_id": second}])
    );
    let (_, a) = put(&printers[0], 0, &one).await;
    assert_eq!(
        a,
        json!([{"slot": 0, "spool_id": one}, {"slot": 1, "spool_id": three}])
    );
}

#[tokio::test]
async fn taking_one_spool_out() {
    let pool = test_db().await;
    let app = app(pool).await;
    let mut four = new_spool("Pine green", "2e5", 0.0);
    four.as_object_mut().unwrap().remove("remaining_weight_g");
    four["initial_weight_g"] = json!(4000);
    four["spool_count"] = json!(4);
    let (_, four) = call(&app, Method::POST, "/spools", Some(four)).await;
    let id = four["id"].as_str().unwrap().to_string();

    // Opening one of a sealed entry takes it out, with the changes made.
    let open = json!({
        "filament_id": four["filament_id"], "status": "drying", "initial_weight_g": 4000,
        "tare_weight_g": 255, "is_refill": true, "currency": "USD", "spool_count": 4
    });
    let (status, opened) = call(&app, Method::PUT, &format!("/spools/{id}"), Some(open)).await;
    assert_eq!(status, StatusCode::OK, "{opened}");
    let opened_id = opened["id"].as_str().unwrap().to_string();
    assert_ne!(opened_id, id);
    assert_eq!(opened["spool_count"], 1);
    assert_eq!(opened["status"], "drying");
    assert_eq!(opened["is_refill"], true);
    assert_eq!(opened["tare_weight_g"], 255.0);
    assert_eq!(opened["initial_weight_g"], 1000.0);
    assert_eq!(opened["remaining_weight_g"], 1000.0);
    let (_, rest) = call(&app, Method::GET, &format!("/spools/{id}"), None).await;
    assert_eq!(rest["spool_count"], 3, "{rest}");
    assert_eq!(rest["status"], "sealed");
    assert_eq!(rest["is_refill"], false);
    assert_eq!(rest["remaining_weight_g"], 3000.0);
    let (_, history) = call(
        &app,
        Method::GET,
        &format!("/spools/{id}/weight-events"),
        None,
    )
    .await;
    assert_eq!(history[0]["delta_g"], -1000.0, "{history}");
    assert_eq!(history[0]["note"], "Took one spool out into its own entry");

    // When the changes are refused, nothing is taken out: no stray entry,
    // and the three are still together with their history as it was.
    let refused = json!({
        "filament_id": four["filament_id"], "status": "active", "initial_weight_g": 3000,
        "tare_weight_g": 255, "currency": "U$D", "spool_count": 3
    });
    let (status, body) = call(&app, Method::PUT, &format!("/spools/{id}"), Some(refused)).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    let (_, all) = call(&app, Method::GET, "/spools?include_empty=true", None).await;
    assert_eq!(all.as_array().unwrap().len(), 2, "{all}");
    let (_, rest) = call(&app, Method::GET, &format!("/spools/{id}"), None).await;
    assert_eq!(rest["spool_count"], 3, "{rest}");
    assert_eq!(rest["status"], "sealed");
    assert_eq!(rest["remaining_weight_g"], 3000.0);
    let (_, after) = call(
        &app,
        Method::GET,
        &format!("/spools/{id}/weight-events"),
        None,
    )
    .await;
    assert_eq!(after, history);

    // Take one out by hand: of an entry with one in use, that one goes, with
    // what's left of it, and the rest are sealed.
    let mut two = new_spool("Black", "000", 1600.0);
    two["initial_weight_g"] = json!(2000);
    two["spool_count"] = json!(2);
    two["status"] = json!("active");
    let (_, two) = call(&app, Method::POST, "/spools", Some(two)).await;
    let two_id = two["id"].as_str().unwrap().to_string();
    let (status, taken) = call(&app, Method::POST, &format!("/spools/{two_id}/split"), None).await;
    assert_eq!(status, StatusCode::CREATED, "{taken}");
    assert_eq!(taken["remaining_weight_g"], 600.0);
    assert_eq!(taken["status"], "active");
    let (_, left) = call(&app, Method::GET, &format!("/spools/{two_id}"), None).await;
    assert_eq!(left["spool_count"], 1);
    assert_eq!(left["remaining_weight_g"], 1000.0);
    assert_eq!(left["status"], "sealed");

    // One spool can't be split.
    let (status, _) = call(&app, Method::POST, &format!("/spools/{two_id}/split"), None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (_, feed) = call(&app, Method::GET, "/activity", None).await;
    assert!(feed.to_string().contains("\"split\""), "{feed}");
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
        reach: rollcall::net::Reach::Anywhere,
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
        reach: rollcall::net::Reach::Anywhere,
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

#[tokio::test]
async fn reusable_spools() {
    let pool = test_db().await;
    let app = app(pool).await;
    let (status, elegoo) = call(
        &app,
        Method::POST,
        "/reusable-spools",
        Some(json!({"name": " Elegoo reusable spool ", "weight_g": 250.04})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{elegoo}");
    assert_eq!(elegoo["name"], "Elegoo reusable spool");
    assert_eq!(elegoo["weight_g"], 250.0);
    let (status, _) = call(
        &app,
        Method::POST,
        "/reusable-spools",
        Some(json!({"name": "Polymaker", "weight_g": 140})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    for taken in ["ELEGOO reusable SPOOL", "bambu lab REUSABLE spool"] {
        let (status, err) = call(
            &app,
            Method::POST,
            "/reusable-spools",
            Some(json!({"name": taken, "weight_g": 1})),
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT, "{err}");
    }
    let (status, _) = call(
        &app,
        Method::POST,
        "/reusable-spools",
        Some(json!({"name": "Bad", "weight_g": -1})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (_, list) = call(&app, Method::GET, "/reusable-spools", None).await;
    let names: Vec<_> = list
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["name"].clone())
        .collect();
    // Bambu Lab's, Marswork's and Sunlu's reusable spools come with the list.
    assert_eq!(
        names,
        vec![
            json!("Bambu Lab reusable spool"),
            json!("Elegoo reusable spool"),
            json!("Marswork reusable spool"),
            json!("Polymaker"),
            json!("Sunlu reusable spool")
        ]
    );
    assert_eq!(list[0]["weight_g"], 255.0);
    assert_eq!(list[2]["weight_g"], 203.0);
    assert_eq!(list[4]["weight_g"], 180.0);

    let id = elegoo["id"].as_str().unwrap();
    let (status, changed) = call(
        &app,
        Method::PUT,
        &format!("/reusable-spools/{id}"),
        Some(json!({"name": "Elegoo", "weight_g": 248.5})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{changed}");
    assert_eq!(changed["weight_g"], 248.5);
    let (status, _) = call(
        &app,
        Method::DELETE,
        &format!("/reusable-spools/{id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, list) = call(&app, Method::GET, "/reusable-spools", None).await;
    assert_eq!(list.as_array().unwrap().len(), 4);

    // The built-in empty weights of regular spools, from spoolz.
    let (status, known) = call(&app, Method::GET, "/spool-weights", None).await;
    assert_eq!(status, StatusCode::OK);
    let known = known.as_array().unwrap();
    assert!(known.len() > 50);
    assert!(
        known
            .iter()
            .all(|k| k["name"].is_string() && k["weight_g"].as_f64().unwrap() > 0.0)
    );
}

/// A `multipart/form-data` request with text fields and files.
async fn post_files(
    app: &Router,
    uri: &str,
    fields: &[(&str, &str)],
    files: &[(&str, &[u8])],
) -> (StatusCode, Value) {
    const B: &str = "rollcall-model-boundary";
    let mut body = Vec::new();
    for (name, value) in fields {
        body.extend_from_slice(
            format!("--{B}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n")
                .as_bytes(),
        );
    }
    for (file_name, bytes) in files {
        body.extend_from_slice(
            format!(
                "--{B}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{file_name}\"\r\nContent-Type: application/octet-stream\r\n\r\n"
            )
            .as_bytes(),
        );
        body.extend_from_slice(bytes);
        body.extend_from_slice(b"\r\n");
    }
    body.extend_from_slice(format!("--{B}--\r\n").as_bytes());
    let req = Request::builder()
        .method(Method::POST)
        .uri(uri)
        .header("content-type", format!("multipart/form-data; boundary={B}"))
        .body(Body::from(body))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn get_bytes(app: &Router, uri: &str) -> (StatusCode, HeaderMap, Vec<u8>) {
    let req = Request::builder().uri(uri).body(Body::empty()).unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let headers = resp.headers().clone();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    (status, headers, bytes.to_vec())
}

/// A ZIP holding these files.
fn zip_of(files: &[(&str, &[u8])]) -> Vec<u8> {
    use std::io::Write;
    let mut buf = std::io::Cursor::new(Vec::new());
    {
        let mut z = zip::ZipWriter::new(&mut buf);
        for (name, bytes) in files {
            z.start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            z.write_all(bytes).unwrap();
        }
        z.finish().unwrap();
    }
    buf.into_inner()
}

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR fake png body";

#[tokio::test]
async fn uploads_that_repeat_a_model() {
    let pool = test_db().await;
    let mut st = state(pool.clone());
    let uploads = test_upload_dir();
    st.uploads = Arc::new(uploads.clone());
    let app = signed_in(st).await;
    let ask = [("duplicates", "ask")];

    let v1: &[u8] = b"solid gear\nendsolid gear\n";
    let (status, gear) = post_files(&app, "/models", &ask, &[("Gear.stl", v1)]).await;
    assert_eq!(status, StatusCode::CREATED, "{gear}");
    let gear_id = gear["id"].as_str().unwrap().to_string();
    let files_on_disk = || std::fs::read_dir(uploads.join("models")).unwrap().count();
    let (_, tagged) = call(
        &app,
        Method::PUT,
        &format!("/models/{gear_id}"),
        Some(json!({"name": "Gear", "designer": "Ann", "tags": ["gears"]})),
    )
    .await;
    assert_eq!(tagged["designer"], "Ann", "{tagged}");

    // The same file under another name: asked about, nothing kept.
    let (status, conflict) = post_files(&app, "/models", &ask, &[("gear-copy.stl", v1)]).await;
    assert_eq!(status, StatusCode::CONFLICT, "{conflict}");
    assert_eq!(conflict["error"]["code"], "duplicate");
    let d = &conflict["duplicate"];
    assert_eq!(d["name"], "gear-copy");
    assert_eq!(d["suggested_name"], "gear-copy");
    assert_eq!(d["duplicates"][0]["id"], gear_id.as_str());
    assert_eq!(d["duplicates"][0]["same_file"], true);
    assert_eq!(d["duplicates"][0]["same_name"], false);
    assert_eq!(d["duplicates"][0]["files"], json!(["Gear.stl"]));
    assert_eq!(d["duplicates"][0]["in_library_folder"], false);
    let (_, list) = call(&app, Method::GET, "/models", None).await;
    assert_eq!(list.as_array().unwrap().len(), 1);

    // A new file with the same name (any case): asked about, with a free name.
    let v2: &[u8] = b"solid gear\nfacet normal 0 0 1\nendsolid gear\n";
    let (status, conflict) = post_files(&app, "/models", &ask, &[("GEAR.stl", v2)]).await;
    assert_eq!(status, StatusCode::CONFLICT, "{conflict}");
    let d = &conflict["duplicate"];
    assert_eq!(d["duplicates"][0]["same_file"], false);
    assert_eq!(d["duplicates"][0]["same_name"], true);
    assert_eq!(d["suggested_name"], "GEAR (2)");

    // Keep both, under the free name.
    let (status, copy) = post_files(
        &app,
        "/models",
        &[("duplicates", "keep"), ("name", "GEAR (2)")],
        &[("GEAR.stl", v2)],
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{copy}");
    assert_eq!(copy["name"], "GEAR (2)");
    let (status, conflict) = post_files(&app, "/models", &ask, &[("Gear.stl", v2)]).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(conflict["duplicate"]["suggested_name"], "Gear (3)");
    assert_eq!(
        conflict["duplicate"]["duplicates"]
            .as_array()
            .unwrap()
            .len(),
        2
    );

    // Replace: the model keeps its id, details and tags; the old file goes.
    let (status, replaced) = post_files(
        &app,
        "/models",
        &[("duplicates", "replace"), ("replace", &gear_id)],
        &[("Gear.stl", v2)],
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{replaced}");
    assert_eq!(replaced["id"], gear_id.as_str());
    assert_eq!(replaced["designer"], "Ann");
    assert_eq!(replaced["tags"], json!(["gears"]));
    assert_eq!(replaced["file_count"], 1);
    assert_eq!(replaced["size_bytes"], v2.len());
    assert_eq!(files_on_disk(), 2);
    let (_, list) = call(&app, Method::GET, "/models", None).await;
    assert_eq!(list.as_array().unwrap().len(), 2);

    // Without `duplicates`, an upload is kept as before.
    let (status, _) = post_files(&app, "/models", &[], &[("Gear.stl", v2)]).await;
    assert_eq!(status, StatusCode::CREATED);

    // Bad choices.
    let (status, _) = post_files(
        &app,
        "/models",
        &[("duplicates", "replace")],
        &[("x.stl", v2)],
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = post_files(
        &app,
        "/models",
        &[("duplicates", "merge")],
        &[("x.stl", v2)],
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = post_files(
        &app,
        "/models",
        &[
            ("duplicates", "replace"),
            ("replace", "0190a1b2-0000-7000-8000-000000000000"),
        ],
        &[("x.stl", v2)],
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    // Nothing from the refused uploads is left on disk: three models' files.
    assert_eq!(files_on_disk(), 3);
}

#[tokio::test]
async fn model_library() {
    let pool = test_db().await;
    let mut st = state(pool.clone());
    let uploads = test_upload_dir();
    st.uploads = Arc::new(uploads.clone());
    let library = uploads.join("my-library");
    st.library = Arc::new(library.clone());
    let backups = test_upload_dir();
    st.backups = Arc::new(backups.clone());
    let app = signed_in(st).await;

    // One STL becomes a model named for it.
    let stl: &[u8] = b"solid benchy\nendsolid benchy\n";
    let (status, benchy) = post_files(&app, "/models", &[], &[("3D_Benchy.stl", stl)]).await;
    assert_eq!(status, StatusCode::CREATED, "{benchy}");
    assert_eq!(benchy["name"], "3D Benchy");
    assert_eq!(benchy["file_count"], 1);
    assert_eq!(benchy["files"][0]["format"], "stl");
    assert_eq!(benchy["files"][0]["original_name"], "3D_Benchy.stl");
    assert_eq!(benchy["size_bytes"], stl.len());
    assert!(benchy["thumbnail_url"].is_null());
    let benchy_id = benchy["id"].as_str().unwrap().to_string();
    let file_url = benchy["files"][0]["url"]
        .as_str()
        .unwrap()
        .replace("/api", "");
    let (status, headers, bytes) = get_bytes(&app, &file_url).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(bytes, stl);
    assert!(headers.get("content-disposition").is_none());
    let (_, headers, _) = get_bytes(&app, &format!("{file_url}?download=true")).await;
    assert_eq!(
        headers["content-disposition"],
        "attachment; filename=\"3D_Benchy.stl\""
    );

    // A ZIP of parts becomes one model, its picture the thumbnail; other
    // files in it are left out.
    let zip = zip_of(&[
        ("Vase/body.stl", b"solid body\nendsolid\n"),
        ("Vase/lid.obj", b"v 0 0 0\n"),
        ("Vase/readme.txt", b"hello"),
        ("__MACOSX/Vase/._body.stl", b"junk"),
        ("Vase/photo.png", PNG),
    ]);
    let (status, vase) = post_files(
        &app,
        "/models",
        &[("name", "Vase set")],
        &[("vase.zip", &zip)],
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{vase}");
    assert_eq!(vase["name"], "Vase set");
    assert_eq!(vase["file_count"], 2);
    assert_eq!(vase["formats"], json!(["obj", "stl"]));
    let thumb = vase["thumbnail_url"].as_str().unwrap().replace("/api", "");
    let (status, headers, bytes) = get_bytes(&app, &thumb).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers["content-type"], "image/png");
    assert_eq!(bytes, PNG);
    let vase_id = vase["id"].as_str().unwrap().to_string();

    // A 3MF brings the picture the slicer saved in it.
    let threemf = zip_of(&[
        ("3D/3dmodel.model", b"<model/>"),
        ("Metadata/plate_1.png", PNG),
    ]);
    let (status, clip) = post_files(&app, "/models", &[], &[("clip.3mf", &threemf)]).await;
    assert_eq!(status, StatusCode::CREATED, "{clip}");
    assert!(clip["thumbnail_url"].is_string());
    let clip_id = clip["id"].as_str().unwrap().to_string();

    // What isn't a model file is refused, and nothing is kept.
    let (status, e) = post_files(&app, "/models", &[], &[("notes.txt", b"hi")]).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{e}");
    let (status, e) = post_files(&app, "/models", &[], &[("fake.3mf", b"not a zip")]).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{e}");
    let (status, e) = post_files(
        &app,
        "/models",
        &[],
        &[("a.stl", b"solid a"), ("b.zip", b"nope")],
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{e}");
    let (status, _) = post_files(&app, "/models", &[], &[]).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let kept = std::fs::read_dir(uploads.join("models")).unwrap().count();
    // Benchy's STL, the vase's two parts and picture, the clip and its picture.
    let left: Vec<_> = std::fs::read_dir(uploads.join("models"))
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(kept, 6, "{left:?}");

    // Edit: tags are lowercase and kept once; a part points at its model.
    let (status, m) = call(
        &app,
        Method::PUT,
        &format!("/models/{clip_id}"),
        Some(json!({
            "name": "Cable clip",
            "designer": "Maker Mo",
            "license": "CC-BY",
            "source_url": "https://example.com/clip",
            "parent_id": vase_id,
            "tags": ["Desk", "desk", " cable  management "],
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{m}");
    assert_eq!(m["tags"], json!(["cable management", "desk"]));
    let (status, _) = call(
        &app,
        Method::PUT,
        &format!("/models/{vase_id}"),
        Some(json!({ "name": "Vase set", "parent_id": clip_id })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "a loop of parts");
    let (status, _) = call(
        &app,
        Method::PUT,
        &format!("/models/{vase_id}"),
        Some(json!({ "name": "Vase set", "source_url": "ftp://x" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (_, detail) = call(&app, Method::GET, &format!("/models/{vase_id}"), None).await;
    assert_eq!(detail["children"][0]["name"], "Cable clip");
    let (_, detail) = call(&app, Method::GET, &format!("/models/{clip_id}"), None).await;
    assert_eq!(detail["parent_name"], "Vase set");

    // Search, filters and sorting.
    let names = |v: &Value| -> Vec<String> {
        v.as_array()
            .unwrap()
            .iter()
            .map(|m| m["name"].as_str().unwrap().to_string())
            .collect()
    };
    let (_, all) = call(&app, Method::GET, "/models", None).await;
    assert_eq!(names(&all), ["3D Benchy", "Cable clip", "Vase set"]);
    let (_, found) = call(&app, Method::GET, "/models?q=lid", None).await;
    assert_eq!(names(&found), ["Vase set"], "matches file names");
    let (_, found) = call(&app, Method::GET, "/models?q=CABLE", None).await;
    assert_eq!(names(&found), ["Cable clip"]);
    let (_, found) = call(&app, Method::GET, "/models?tag=desk", None).await;
    assert_eq!(names(&found), ["Cable clip"]);
    let (_, found) = call(&app, Method::GET, "/models?designer=maker%20mo", None).await;
    assert_eq!(names(&found), ["Cable clip"]);
    let (_, found) = call(&app, Method::GET, "/models?format=obj", None).await;
    assert_eq!(names(&found), ["Vase set"]);
    let (_, found) = call(&app, Method::GET, "/models?sort=newest", None).await;
    assert_eq!(names(&found), ["Cable clip", "Vase set", "3D Benchy"]);
    let (_, f) = call(&app, Method::GET, "/models/facets", None).await;
    assert_eq!(f["tags"].as_array().unwrap().len(), 2);
    assert_eq!(f["designers"][0], json!({ "name": "Maker Mo", "count": 1 }));
    assert_eq!(f["licenses"][0]["name"], "CC-BY");

    // The same file twice is a duplicate.
    let (status, more) = post_files(
        &app,
        &format!("/models/{vase_id}/files"),
        &[],
        &[("benchy copy.stl", stl)],
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{more}");
    assert_eq!(more["file_count"], 3);
    let (_, dups) = call(&app, Method::GET, "/models/duplicates", None).await;
    assert_eq!(dups.as_array().unwrap().len(), 1);
    assert_eq!(dups[0]["files"].as_array().unwrap().len(), 2);
    assert_eq!(dups[0]["files"][0]["model_name"], "3D Benchy");
    let copy = more["files"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["original_name"] == "benchy copy.stl")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let (status, _) = call(&app, Method::DELETE, &format!("/model-files/{copy}"), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, dups) = call(&app, Method::GET, "/models/duplicates", None).await;
    assert_eq!(dups, json!([]));

    // All of a model's files in one ZIP.
    let (status, headers, bytes) = get_bytes(&app, &format!("/models/{vase_id}/download")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers["content-type"], "application/zip");
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut inside: Vec<String> = z
        .file_names()
        .filter_map(Result::ok)
        .map(|n| n.into_owned())
        .collect();
    inside.sort();
    assert_eq!(inside, ["Vase/body.stl", "Vase/lid.obj"]);
    {
        use std::io::Read;
        let mut s = String::new();
        z.by_name("Vase/body.stl")
            .unwrap()
            .read_to_string(&mut s)
            .unwrap();
        assert_eq!(s, "solid body\nendsolid\n");
    }

    // A picture drawn by the browser replaces the old one.
    let req = Request::builder()
        .method(Method::PUT)
        .uri(format!("/models/{benchy_id}/thumbnail"))
        .body(Body::from(PNG.to_vec()))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let req = Request::builder()
        .method(Method::PUT)
        .uri(format!("/models/{benchy_id}/thumbnail"))
        .body(Body::from("not a picture"))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::BAD_REQUEST);

    // Many at once.
    let (status, r) = call(
        &app,
        Method::POST,
        "/models/batch",
        Some(json!({ "ids": [benchy_id, vase_id], "add_tags": ["Calibration"], "license": "MIT" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{r}");
    assert_eq!(r["changed"], 2);
    let (_, found) = call(
        &app,
        Method::GET,
        "/models?tag=calibration&license=mit",
        None,
    )
    .await;
    assert_eq!(names(&found), ["3D Benchy", "Vase set"]);

    // Someone else sees none of it.
    let (theirs, _) = as_user(&pool, "other").await;
    let (_, none) = call(&theirs, Method::GET, "/models", None).await;
    assert_eq!(none, json!([]));
    let (status, _) = call(&theirs, Method::GET, &format!("/models/{vase_id}"), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _, _) = get_bytes(&theirs, &file_url).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = call(&theirs, Method::POST, "/models/scan", None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // The library folder: a missing one is explained.
    let (status, e) = call(&app, Method::POST, "/models/scan", None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{e}");
    for (path, bytes) in [
        ("Loose.stl", b"solid loose".as_slice()),
        ("Designer/Rocket/STL/body.stl", b"solid rocket"),
        ("Designer/Rocket/STL/fins.stl", b"solid fins"),
        ("Designer/Rocket/rocket.3mf", &threemf),
        ("Designer/Hook/hook.obj", b"v 1 1 1"),
    ] {
        let p = library.join(path);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, bytes).unwrap();
    }
    let r = scan_library(&app).await;
    assert_eq!(r["models_added"], 3);
    assert_eq!(r["files_added"], 5);
    let (_, found) = call(&app, Method::GET, "/models?q=rocket", None).await;
    assert_eq!(names(&found), ["Rocket"]);
    assert_eq!(found[0]["file_count"], 3);
    assert_eq!(found[0]["library_path"], "Designer/Rocket");
    assert!(found[0]["thumbnail_url"].is_string(), "from the 3MF");
    let rocket_id = found[0]["id"].as_str().unwrap().to_string();
    let (_, rocket) = call(&app, Method::GET, &format!("/models/{rocket_id}"), None).await;
    let fins = rocket["files"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["original_name"] == "fins.stl")
        .unwrap()["url"]
        .as_str()
        .unwrap()
        .replace("/api", "");
    let (status, _, bytes) = get_bytes(&app, &fins).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(bytes, b"solid fins");

    // Scanning again adds only what's new and drops what's gone.
    std::fs::write(library.join("Designer/Rocket/STL/nose.stl"), b"solid nose").unwrap();
    std::fs::remove_file(library.join("Designer/Hook/hook.obj")).unwrap();
    let r = scan_library(&app).await;
    assert_eq!(r["models_added"], 0);
    assert_eq!(r["files_added"], 1);
    assert_eq!(r["files_removed"], 1);
    let (_, found) = call(&app, Method::GET, "/models?q=hook", None).await;
    assert_eq!(found, json!([]), "a scanned model with no files left goes");

    // Deleting a scanned model leaves the folder alone.
    let (status, _) = call(&app, Method::DELETE, &format!("/models/{rocket_id}"), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert!(library.join("Designer/Rocket/STL/fins.stl").exists());

    // Backups hold uploaded files and pictures, not the library folder's.
    let (_, before) = call(&app, Method::GET, &format!("/models/{vase_id}"), None).await;
    let (status, file) = call(&app, Method::POST, "/admin/backups", None).await;
    assert_eq!(status, StatusCode::CREATED, "{file}");
    let name = file["name"].as_str().unwrap().to_string();
    {
        let z = zip::ZipArchive::new(std::fs::File::open(backups.join(&name)).unwrap()).unwrap();
        let models: Vec<String> = z
            .file_names()
            .filter_map(Result::ok)
            .map(|n| n.into_owned())
            .filter(|n| n.starts_with("models/"))
            .collect();
        // Benchy, its new picture, the vase's two parts and picture, the
        // clip and its picture.
        assert_eq!(models.len(), 7, "{models:?}");
    }
    call(&app, Method::DELETE, &format!("/models/{vase_id}"), None).await;
    let (status, r) = call(
        &app,
        Method::POST,
        &format!("/admin/backups/{name}/restore"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{r}");
    let (status, after) = call(&app, Method::GET, &format!("/models/{vase_id}"), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(after, before);
    let body = after["files"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["original_name"] == "Vase/body.stl")
        .unwrap()["url"]
        .as_str()
        .unwrap()
        .replace("/api", "");
    let (status, _, bytes) = get_bytes(&app, &body).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(bytes, b"solid body\nendsolid\n");

    // Deleting a model removes its uploaded files.
    call(&app, Method::DELETE, &format!("/models/{vase_id}"), None).await;
    let (status, _, _) = get_bytes(&app, &body).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    std::fs::remove_dir_all(uploads).ok();
    std::fs::remove_dir_all(backups).ok();
}

#[tokio::test]
async fn model_prints() {
    let pool = test_db().await;
    let mut st = state(pool.clone());
    let uploads = test_upload_dir();
    st.uploads = Arc::new(uploads.clone());
    let anon = routes::api(st.clone());
    let app = signed_in(st).await;

    // A sliced 3MF with two plates says what each takes.
    let gcode = orca_gcode(&[("Bambu PETG Basic", "10.5"), ("Bambu PETG Basic", "3")]);
    let threemf = zip_of(&[
        ("3D/3dmodel.model", b"<model/>"),
        ("Metadata/plate_1.gcode", gcode.as_bytes()),
        ("Metadata/plate_2.gcode", gcode.as_bytes()),
    ]);
    let (status, m) = post_files(&app, "/models", &[], &[("Benchy.gcode.3mf", &threemf)]).await;
    assert_eq!(status, StatusCode::CREATED, "{m}");
    let model_id = m["id"].as_str().unwrap().to_string();
    let plates = &m["files"][0]["plates"];
    assert_eq!(plates.as_array().unwrap().len(), 2, "{m}");
    assert_eq!(plates[0]["plate"], 1);
    assert_eq!(plates[0]["grams"], 13.5);
    assert_eq!(plates[0]["filaments"][0]["filament_type"], "PETG");
    assert_eq!(plates[0]["filaments"][1]["grams"], 3.0);
    // Read once, then kept.
    let (_, again) = call(&app, Method::GET, &format!("/models/{model_id}"), None).await;
    assert_eq!(again["files"][0]["plates"], *plates);
    let (_, plain) = post_files(&app, "/models", &[], &[("Other.stl", b"solid o")]).await;
    assert_eq!(plain["files"][0]["plates"], json!([]));

    // A project saved without slicing says which filaments, with no grams.
    let project = zip_of(&[
        ("3D/3dmodel.model", b"<model/>"),
        (
            "Metadata/project_settings.config",
            br##"{"filament_type": ["PLA", "PETG"], "filament_colour": ["#FF0000", "#FFFFFF"]}"##,
        ),
        (
            "Metadata/model_settings.config",
            br#"<config><object id="2"><metadata key="extruder" value="2"/></object>
            <plate><metadata key="plater_id" value="1"/><model_instance>
            <metadata key="object_id" value="2"/></model_instance></plate></config>"#,
        ),
    ]);
    let (status, unsliced) = post_files(&app, "/models", &[], &[("Lid.3mf", &project)]).await;
    assert_eq!(status, StatusCode::CREATED, "{unsliced}");
    let plates = &unsliced["files"][0]["plates"];
    assert_eq!(plates.as_array().unwrap().len(), 1, "{unsliced}");
    assert_eq!(plates[0]["sliced"], false);
    assert_eq!(plates[0]["grams"], 0.0);
    assert_eq!(
        plates[0]["filaments"],
        json!([{"filament_type": "PETG", "color_hex": "#FFFFFF", "grams": 0.0}])
    );
    assert_eq!(m["files"][0]["plates"][0]["sliced"], true);

    // A print named for the model is linked to it.
    let (status, p) = post_gcode(&app, "Benchy_plate_1.gcode", &gcode).await;
    assert_eq!(status, StatusCode::CREATED, "{p}");
    assert_eq!(p["model_id"], model_id.as_str());
    assert_eq!(p["model_name"], "Benchy");
    let print_id = p["id"].as_str().unwrap().to_string();
    let (_, unrelated) = post_gcode(
        &app,
        "Something%20else",
        &orca_gcode(&[("A", "1"), ("B", "1")]),
    )
    .await;
    assert!(unrelated["model_id"].is_null(), "{unrelated}");
    let (_, listed) = call(
        &app,
        Method::GET,
        &format!("/prints?model_id={model_id}"),
        None,
    )
    .await;
    assert_eq!(listed.as_array().unwrap().len(), 1);
    let (_, all) = call(&app, Method::GET, "/models", None).await;
    let benchy = all
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["id"] == model_id.as_str())
        .unwrap();
    assert_eq!(benchy["print_count"], 1);

    // Set by hand, or cleared.
    let other_id = plain["id"].as_str().unwrap();
    let (status, p) = call(
        &app,
        Method::PUT,
        &format!("/prints/{print_id}/model"),
        Some(json!({ "model_id": other_id })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{p}");
    assert_eq!(p["model_name"], "Other");
    let (status, p) = call(
        &app,
        Method::PUT,
        &format!("/prints/{print_id}/model"),
        Some(json!({ "model_id": null })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(p["model_id"].is_null());
    let (status, _) = call(
        &app,
        Method::PUT,
        &format!("/prints/{print_id}/model"),
        Some(json!({ "model_id": uuid::Uuid::now_v7() })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // A short-lived link a slicer opens without signing in.
    let file_id = m["files"][0]["id"].as_str().unwrap();
    let (status, link) = call(
        &app,
        Method::POST,
        &format!("/model-files/{file_id}/open-link"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{link}");
    let url = link["url"].as_str().unwrap();
    assert!(url.ends_with("/Benchy.gcode.3mf"), "{url}");
    let (status, headers, bytes) = get_bytes(&anon, &url.replace("/api", "")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(bytes, threemf);
    assert_eq!(headers["content-type"], "model/3mf");
    let (status, _, _) = get_bytes(&anon, "/open/not-a-token/x.3mf").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _, _) = get_bytes(&anon, &format!("/model-files/{file_id}/file")).await;
    assert_eq!(
        status,
        StatusCode::UNAUTHORIZED,
        "the regular file needs signing in"
    );

    // Deleting a model leaves its prints, unlinked.
    call(
        &app,
        Method::PUT,
        &format!("/prints/{print_id}/model"),
        Some(json!({ "model_id": model_id })),
    )
    .await;
    call(&app, Method::DELETE, &format!("/models/{model_id}"), None).await;
    let (status, p) = call(&app, Method::GET, &format!("/prints/{print_id}"), None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(p["model_id"].is_null());

    std::fs::remove_dir_all(uploads).ok();
}

// -----------------------------------------------------------------------------
// Task A3: account roles (admin, member, viewer) and scoped, expiring API tokens
// -----------------------------------------------------------------------------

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
async fn a3_token(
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
async fn a3_three_roles(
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
        "/locations",
        Some(json!({ "name": "Shelf", "kind": "shelf" })),
        Some(ada.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{shelf}");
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
            json!({ "kind": "moonraker", "host": "printer.local" }),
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
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "no locations to share: {body}"
    );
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
            Some(json!({ "username": "eve", "password": "long enough" })),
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
    let (_, _, refused) = send(&app, Method::POST, "/mcp", Some(log.clone()), Some(read)).await;
    assert_eq!(refused["result"]["isError"], true, "{refused}");
    assert!(
        refused["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("read-only"),
        "{refused}"
    );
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

// ---------------------------------------------------------------------------
// C3: history that stays as it was (cost and usage snapshots, other use),
// and long lists in pages.
// ---------------------------------------------------------------------------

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

/// An account with electricity at 0.30 a kWh and a default printer drawing
/// 200 W. Returns the printer's id.
async fn with_power(app: &Router) -> String {
    let (_, mut settings) = call(app, Method::GET, "/settings", None).await;
    settings["electricity_rate"] = json!(0.3);
    let (status, _) = call(app, Method::PUT, "/settings", Some(settings)).await;
    assert_eq!(status, StatusCode::OK);
    let (status, printer) = call(
        app,
        Method::POST,
        "/printers",
        Some(json!({ "name": "X1C", "is_default": true, "power_w": 200 })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{printer}");
    printer["id"].as_str().unwrap().to_string()
}

/// A full 1 kg spool at `price`, with a slicer preset `preset` known to be
/// its filament. Returns the spool.
async fn priced_spool(app: &Router, color: &str, hex: &str, price: Value, preset: &str) -> Value {
    let mut body = new_spool(color, hex, 1000.0);
    body["purchase_price"] = price;
    let (status, spool) = call(app, Method::POST, "/spools", Some(body)).await;
    assert_eq!(status, StatusCode::CREATED, "{spool}");
    call(
        app,
        Method::PUT,
        "/slicer-profiles",
        Some(json!({ "name": preset, "filament_id": spool["filament_id"] })),
    )
    .await;
    spool
}

/// What `PUT /api/spools/{id}` takes, from a spool as it is, at `price`.
fn at_price(spool: &Value, price: Value) -> Value {
    json!({
        "filament_id": spool["filament_id"], "status": spool["status"],
        "initial_weight_g": spool["initial_weight_g"], "tare_weight_g": spool["tare_weight_g"],
        "currency": "USD", "spool_count": 1, "purchase_price": price
    })
}

#[tokio::test]
async fn past_prints_keep_what_they_cost() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "alice").await;
    let printer = with_power(&app).await;
    let red = priced_spool(&app, "Red", "#ff0000", json!(20), "Red PETG (Rollcall)").await;
    let red_id = red["id"].as_str().unwrap().to_string();
    let (_, project) = call(
        &app,
        Method::POST,
        "/projects",
        Some(json!({ "name": "Clock" })),
    )
    .await;
    let pid = project["id"].as_str().unwrap().to_string();

    // 100 g of a 20.00 kilo is 2.00; an hour at 200 W and 0.30 is 0.06.
    let hour = "; estimated printing time (normal mode) = 1h 0m\n";
    let gcode = orca_gcode(&[("Red PETG (Rollcall)", "100")]) + hour;
    let (status, print) = post_gcode(&app, "Gear.gcode", &gcode).await;
    assert_eq!(status, StatusCode::CREATED, "{print}");
    let id = print["id"].as_str().unwrap().to_string();
    let slot = &print["slots"][0];
    assert_eq!(slot["status"], "logged");
    assert_eq!(slot["cost"], 2.0);
    assert_eq!(slot["currency"], "USD");
    assert_eq!(slot["spool"]["cost"], 2.0, "the older field says the same");
    assert_eq!(slot["filament_id"], red["filament_id"]);
    assert_eq!(slot["used"]["brand_name"], red["brand_name"]);
    assert_eq!(slot["used"]["material_code"], "PETG");
    assert_eq!(slot["used"]["color_name"], "Red");
    assert_eq!(slot["used"]["color_hex"], red["color_hex"]);
    assert_eq!(print["power_cost"], 0.06);
    assert_eq!(print["power_wh"], 200.0);
    call(
        &app,
        Method::PUT,
        &format!("/prints/{id}"),
        Some(json!({ "project_id": pid, "outcome": "success" })),
    )
    .await;

    // The price doubles, the rate doubles and the printer draws twice as
    // much: the print logged before costs what it did.
    let (status, e) = call(
        &app,
        Method::PUT,
        &format!("/spools/{red_id}"),
        Some(at_price(&red, json!(40))),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{e}");
    assert_eq!(e["purchase_price"], 40.0);
    let (_, mut settings) = call(&app, Method::GET, "/settings", None).await;
    settings["electricity_rate"] = json!(0.6);
    call(&app, Method::PUT, "/settings", Some(settings)).await;
    let (status, _) = call(
        &app,
        Method::PUT,
        &format!("/printers/{printer}"),
        Some(json!({ "name": "X1C", "is_default": true, "power_w": 400 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let kept = |p: &Value| {
        assert_eq!(p["slots"][0]["cost"], 2.0, "{p}");
        assert_eq!(p["power_cost"], 0.06, "{p}");
        assert_eq!(p["power_wh"], 200.0, "{p}");
    };
    let (_, p) = call(&app, Method::GET, &format!("/prints/{id}"), None).await;
    kept(&p);
    let (_, usage) = call(&app, Method::GET, "/stats/usage", None).await;
    assert_eq!(usage["totals"]["costs"]["USD"], 2.0);
    assert_eq!(usage["totals"]["power_cost"], 0.06);
    let (_, clock) = call(&app, Method::GET, &format!("/projects/{pid}"), None).await;
    assert_eq!(clock["grams"], 100.0);
    assert_eq!(clock["costs"]["USD"], 2.0);
    assert_eq!(clock["power_cost"], 0.06);
    assert_eq!(clock["hours"], 1.0);

    // A print logged now is at today's price, rate and watts.
    let (_, second) = post_gcode(&app, "Gear-2.gcode", &gcode).await;
    assert_eq!(second["slots"][0]["cost"], 4.0);
    assert_eq!(second["power_cost"], 0.24);
    let second_id = second["id"].as_str().unwrap().to_string();

    // Undo empties what the slot kept; logged again it is at today's price.
    let (status, undone) = call(
        &app,
        Method::POST,
        &format!("/prints/{id}/slots/1/undo"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{undone}");
    let slot = &undone["slots"][0];
    assert_eq!(slot["status"], "pending");
    for field in ["cost", "currency", "filament_id", "used"] {
        assert_eq!(slot[field], Value::Null, "{field}");
    }
    let (_, usage) = call(&app, Method::GET, "/stats/usage", None).await;
    assert_eq!(
        usage["totals"]["costs"]["USD"], 4.0,
        "only the second print's"
    );
    // Its electricity stays: the print still ran.
    assert_eq!(undone["power_cost"], 0.06);
    let (status, again) = call(
        &app,
        Method::PUT,
        &format!("/prints/{id}/slots/1"),
        Some(json!({ "spool_id": red_id })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{again}");
    assert_eq!(again["slots"][0]["cost"], 4.0);

    // A longer time takes more energy, at the watts and rate the print was
    // priced at (200 W and 0.30), not today's.
    let (_, longer) = call(
        &app,
        Method::PUT,
        &format!("/prints/{id}"),
        Some(json!({ "project_id": pid, "outcome": "success", "duration_s": 7200 })),
    )
    .await;
    assert_eq!(longer["power_wh"], 400.0);
    assert_eq!(longer["power_cost"], 0.12);

    // The spool is deleted, then its filament: the prints still say what
    // they used and what it cost, and the stats still count it as PETG.
    let (status, _) = call(&app, Method::DELETE, &format!("/spools/{red_id}"), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, p) = call(&app, Method::GET, &format!("/prints/{second_id}"), None).await;
    let slot = &p["slots"][0];
    assert_eq!(slot["status"], "logged");
    assert_eq!(slot["spool"], Value::Null);
    assert_eq!(slot["spool_id"], Value::Null);
    assert_eq!(slot["cost"], 4.0);
    assert_eq!(slot["used"]["color_name"], "Red");
    assert_eq!(slot["filament_id"], red["filament_id"]);
    let _ = pool
        .run(rollcall::db::q("DELETE FROM slicer_profiles"))
        .await;
    pool.run(
        rollcall::db::q("DELETE FROM filaments WHERE id = $1")
            .bind(uuid::Uuid::parse_str(red["filament_id"].as_str().unwrap()).unwrap()),
    )
    .await
    .unwrap();
    let (_, p) = call(&app, Method::GET, &format!("/prints/{second_id}"), None).await;
    assert_eq!(p["slots"][0]["used"]["brand_name"], red["brand_name"]);
    assert_eq!(p["slots"][0]["cost"], 4.0);
    let (_, usage) = call(&app, Method::GET, "/stats/usage", None).await;
    assert_eq!(usage["totals"]["grams"], 200.0);
    assert_eq!(usage["totals"]["costs"]["USD"], 8.0);
    assert_eq!(usage["by_material"][0]["name"], "PETG");
    assert_eq!(usage["by_material"][0]["costs"]["USD"], 8.0);
    assert_eq!(usage["by_brand"][0]["name"], red["brand_name"]);
    assert_eq!(usage["totals"]["power_cost"], 0.36, "0.12 and 0.24");
    let (_, clock) = call(&app, Method::GET, &format!("/projects/{pid}"), None).await;
    assert_eq!(clock["costs"]["USD"], 4.0);
    let (_, all) = call(&app, Method::GET, "/projects", None).await;
    assert_eq!(all[0]["costs"]["USD"], 4.0);
    assert_eq!(all[0]["power_cost"], 0.12);
}

#[tokio::test]
async fn a_price_or_rate_entered_later_fills_what_had_none() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "alice").await;
    // No rate, no watts and no price yet.
    let (_, printer) = call(
        &app,
        Method::POST,
        "/printers",
        Some(json!({ "name": "Mini", "is_default": true })),
    )
    .await;
    let spool = priced_spool(&app, "Scarlet", "#ff0000", Value::Null, "Scarlet PETG").await;
    let spool_id = spool["id"].as_str().unwrap().to_string();
    let gcode =
        orca_gcode(&[("Scarlet PETG", "50")]) + "; estimated printing time (normal mode) = 2h 0m\n";
    let (_, print) = post_gcode(&app, "Hook.gcode", &gcode).await;
    let id = print["id"].as_str().unwrap().to_string();
    assert_eq!(print["slots"][0]["cost"], Value::Null);
    assert_eq!(print["slots"][0]["used"]["color_name"], "Scarlet");
    assert_eq!(print["power_cost"], Value::Null);
    assert_eq!(print["power_wh"], Value::Null);

    // The price is entered: the print gets its cost. Changed afterwards,
    // the cost stays.
    let edit = |price: Value| {
        at_price(
            &json!({ "filament_id": spool["filament_id"], "status": "active",
                     "initial_weight_g": 1000, "tare_weight_g": 250 }),
            price,
        )
    };
    let uri = format!("/spools/{spool_id}");
    let (status, e) = call(&app, Method::PUT, &uri, Some(edit(json!(30)))).await;
    assert_eq!(status, StatusCode::OK, "{e}");
    let (_, p) = call(&app, Method::GET, &format!("/prints/{id}"), None).await;
    assert_eq!(p["slots"][0]["cost"], 1.5);
    assert_eq!(p["slots"][0]["currency"], "USD");
    call(&app, Method::PUT, &uri, Some(edit(json!(60)))).await;
    let (_, p) = call(&app, Method::GET, &format!("/prints/{id}"), None).await;
    assert_eq!(p["slots"][0]["cost"], 1.5);

    // The printer's watts, then the rate: priced once both are known, and
    // not again when they change.
    let pid = printer["id"].as_str().unwrap();
    let watts = |w: i64| json!({ "name": "Mini", "is_default": true, "power_w": w });
    call(
        &app,
        Method::PUT,
        &format!("/printers/{pid}"),
        Some(watts(100)),
    )
    .await;
    let (_, p) = call(&app, Method::GET, &format!("/prints/{id}"), None).await;
    assert_eq!(p["power_wh"], 200.0);
    assert_eq!(p["power_cost"], Value::Null);
    let rate = |r: f64| {
        let app = app.clone();
        async move {
            let (_, mut settings) = call(&app, Method::GET, "/settings", None).await;
            settings["electricity_rate"] = json!(r);
            call(&app, Method::PUT, "/settings", Some(settings)).await;
        }
    };
    rate(0.5).await;
    let (_, p) = call(&app, Method::GET, &format!("/prints/{id}"), None).await;
    assert_eq!(p["power_cost"], 0.1);
    rate(5.0).await;
    call(
        &app,
        Method::PUT,
        &format!("/printers/{pid}"),
        Some(watts(1000)),
    )
    .await;
    let (_, p) = call(&app, Method::GET, &format!("/prints/{id}"), None).await;
    assert_eq!(p["power_cost"], 0.1);
    assert_eq!(p["power_wh"], 200.0);
}

#[tokio::test]
async fn older_history_gets_its_costs_once() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "alice").await;
    with_power(&app).await;
    let red = priced_spool(&app, "Red", "#ff0000", json!(20), "Red PETG (Rollcall)").await;
    let red_id = red["id"].as_str().unwrap().to_string();
    let weight = format!("/spools/{red_id}/weight");
    let gcode = orca_gcode(&[("Red PETG (Rollcall)", "100")])
        + "; estimated printing time (normal mode) = 1h 0m\n";
    let (_, print) = post_gcode(&app, "Gear.gcode", &gcode).await;
    let id = print["id"].as_str().unwrap().to_string();
    // A print that was undone and logged again leaves an "Undo print"
    // correction in the weight history: that isn't other use.
    call(
        &app,
        Method::POST,
        &format!("/prints/{id}/slots/1/undo"),
        None,
    )
    .await;
    call(
        &app,
        Method::PUT,
        &format!("/prints/{id}/slots/1"),
        Some(json!({ "spool_id": red_id })),
    )
    .await;
    // And a quick deduct, which is.
    let (status, _) = call(
        &app,
        Method::POST,
        &weight,
        Some(json!({ "kind": "quick_adjust", "delta_g": -30 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // As a database from before these were kept: nothing written down.
    let forget = async || {
        for sql in [
            "UPDATE print_slots SET filament_id = NULL, brand_name = NULL, material_code = NULL, \
             color_name = NULL, spool_color_hex = NULL, cost = NULL, currency = NULL",
            "UPDATE prints SET power_w = NULL, power_rate = NULL, power_wh = NULL, \
             power_cost = NULL, power_currency = NULL",
            "DELETE FROM other_use",
        ] {
            pool.run(rollcall::db::q(sql)).await.unwrap();
        }
    };
    forget().await;
    let (_, p) = call(&app, Method::GET, &format!("/prints/{id}"), None).await;
    assert_eq!(p["slots"][0]["cost"], Value::Null);
    assert_eq!(p["power_cost"], Value::Null);
    let (_, usage) = call(&app, Method::GET, "/stats/usage", None).await;
    assert_eq!(usage["totals"]["other_grams"], 0.0);
    assert_eq!(usage["by_material"][0]["name"], "Unknown");

    // Starting up fills them from what is there today.
    rollcall::repo::snapshots::backfill(&pool).await.unwrap();
    let filled = async || {
        let (_, p) = call(&app, Method::GET, &format!("/prints/{id}"), None).await;
        assert_eq!(p["slots"][0]["cost"], 2.0, "{p}");
        assert_eq!(p["slots"][0]["used"]["color_name"], "Red");
        assert_eq!(p["slots"][0]["filament_id"], red["filament_id"]);
        assert_eq!(p["power_cost"], 0.06);
        assert_eq!(p["power_wh"], 200.0);
        let (_, usage) = call(&app, Method::GET, "/stats/usage", None).await;
        assert_eq!(usage["totals"]["grams"], 100.0);
        assert_eq!(usage["totals"]["costs"]["USD"], 2.0);
        assert_eq!(
            usage["totals"]["other_grams"], 30.0,
            "the quick deduct, once"
        );
        assert_eq!(usage["totals"]["other_costs"]["USD"], 0.6);
        assert_eq!(usage["by_material"][0]["name"], "PETG");
        let rows: i64 = pool
            .scalar(rollcall::db::q("SELECT count(*) FROM other_use"))
            .await
            .unwrap();
        assert_eq!(rows, 1);
    };
    filled().await;

    // Starting up again, after prices changed, changes nothing.
    call(
        &app,
        Method::PUT,
        &format!("/spools/{red_id}"),
        Some(at_price(
            &json!({ "filament_id": red["filament_id"], "status": "active",
                     "initial_weight_g": 1000, "tare_weight_g": 250 }),
            json!(99),
        )),
    )
    .await;
    let (_, mut settings) = call(&app, Method::GET, "/settings", None).await;
    settings["electricity_rate"] = json!(9);
    call(&app, Method::PUT, "/settings", Some(settings)).await;
    rollcall::repo::snapshots::backfill(&pool).await.unwrap();
    rollcall::repo::snapshots::backfill(&pool).await.unwrap();
    filled().await;
}

#[tokio::test]
async fn weigh_ins_and_deducts_count_as_other_use() {
    let pool = test_db().await;
    let (app, _) = as_user(&pool, "alice").await;
    // 1 kg at 20.00 on a 250 g spool.
    let red = priced_spool(&app, "Red", "#ff0000", json!(20), "Red PETG (Rollcall)").await;
    let red_id = red["id"].as_str().unwrap().to_string();
    let weight = format!("/spools/{red_id}/weight");
    let other = async || {
        let (_, usage) = call(&app, Method::GET, "/stats/usage", None).await;
        usage
    };
    let adjust = async |body: Value| {
        let (status, change) = call(&app, Method::POST, &weight, Some(body)).await;
        assert_eq!(status, StatusCode::OK, "{change}");
        change
    };

    // A logged print takes 100 g. Weighed right after, the scale says 10 g
    // less than Rollcall thought: other use is those 10 g, not 110.
    let (_, print) = post_gcode(
        &app,
        "Gear.gcode",
        &orca_gcode(&[("Red PETG (Rollcall)", "100")]),
    )
    .await;
    assert_eq!(print["slots"][0]["status"], "logged");
    adjust(json!({ "kind": "weigh_in", "gross_reading_g": 1140 })).await;
    let usage = other().await;
    assert_eq!(usage["totals"]["grams"], 100.0);
    assert_eq!(usage["totals"]["other_grams"], 10.0);
    assert_eq!(usage["totals"]["other_costs"]["USD"], 0.2);
    assert_eq!(usage["totals"]["prints"], 1);

    // A quick deduct and "set remaining" count too.
    let deduct = adjust(json!({ "kind": "quick_adjust", "delta_g": -50 })).await;
    adjust(json!({ "kind": "correction", "delta_g": -40, "note": "Set on the spool page" })).await;
    assert_eq!(other().await["totals"]["other_grams"], 100.0);
    // Undoing the quick deduct takes it back out.
    adjust(json!({
        "kind": "correction", "delta_g": 50, "note": "Undo event",
        "undoes": deduct["event"]["id"]
    }))
    .await;
    assert_eq!(other().await["totals"]["other_grams"], 50.0);
    // A scale's reading, through its own address: 20 g less again.
    let (status, r) = call(
        &app,
        Method::POST,
        "/spools/scale",
        Some(json!({ "spool": red_id, "weight_g": 1080 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{r}");
    assert_eq!(r["spool"]["remaining_weight_g"], 830.0);
    let usage = other().await;
    assert_eq!(usage["totals"]["other_grams"], 70.0);
    assert_eq!(usage["totals"]["other_costs"]["USD"], 1.4);
    // Its own share, by month, material and brand, next to the print's.
    let month = usage["months"].as_array().unwrap().last().unwrap();
    assert_eq!(month["grams"], 100.0);
    assert_eq!(month["other_grams"], 70.0);
    let petg = &usage["by_material"][0];
    assert_eq!(petg["name"], "PETG");
    assert_eq!(petg["grams"], 100.0);
    assert_eq!(petg["other_grams"], 70.0);
    assert_eq!(petg["prints"], 1);
    assert_eq!(usage["by_brand"][0]["other_grams"], 70.0);
    assert_eq!(usage["by_printer"][0]["other_grams"], 0.0);

    // Undoing the print gives its 100 g back: that is the print's, and
    // other use is as it was.
    let id = print["id"].as_str().unwrap();
    call(
        &app,
        Method::POST,
        &format!("/prints/{id}/slots/1/undo"),
        None,
    )
    .await;
    let usage = other().await;
    assert_eq!(usage["totals"]["grams"], 0.0);
    assert_eq!(usage["totals"]["other_grams"], 70.0);

    // A second spool weighed in heavier than Rollcall thought: no use, and
    // it takes nothing away from the first spool's.
    let blue = priced_spool(&app, "Blue", "#0000ff", json!(20), "Blue PETG").await;
    let blue_id = blue["id"].as_str().unwrap().to_string();
    let (status, _) = call(
        &app,
        Method::POST,
        &format!("/spools/{blue_id}/weight"),
        Some(json!({ "kind": "quick_adjust", "delta_g": -30 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = call(
        &app,
        Method::POST,
        &format!("/spools/{blue_id}/weight"),
        Some(json!({ "kind": "weigh_in", "gross_reading_g": 1270 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(other().await["totals"]["other_grams"], 70.0);

    // Deleting the spool keeps what it used in the stats.
    call(&app, Method::DELETE, &format!("/spools/{red_id}"), None).await;
    let usage = other().await;
    assert_eq!(usage["totals"]["other_grams"], 70.0);
    assert_eq!(usage["by_material"][0]["other_grams"], 70.0);

    // Someone else sees none of it.
    let (bob, _) = as_user(&pool, "bob").await;
    let (_, theirs) = call(&bob, Method::GET, "/stats/usage", None).await;
    assert_eq!(theirs["totals"]["other_grams"], 0.0);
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
    let shelf = place("Shelf", Some(&garage)).await;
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

// --- Task E3: reorder suggestions from use, wear counters, humidity for a
// --- location, drying sessions, tuned settings per nozzle size ------------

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
    let (_, dryer) = call(
        &app,
        Method::POST,
        "/equipment",
        Some(json!({ "category": "equipment", "kind": "dryer", "name": "Sunlu S4" })),
    )
    .await;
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
    assert_eq!(d["sessions"][0]["ended_by"], "hand", "{d}");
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

// ---------------------------------------------------------------------------
// Task D3: printer connections (AMS telemetry, printer faults, OctoPrint,
// Moonraker over its WebSocket, a nozzle per tool).
// ---------------------------------------------------------------------------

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
            json!({"kind": "bambu", "host": "127.0.0.1", "serial": "01P00C",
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
            reach: rollcall::net::Reach::Anywhere,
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
            json!({ "kind": "bambu", "host": "192.0.2.1", "serial": "01X", "secret": "12345678" }),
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

mod sim_octoprint {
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
        Some(json!({"kind": "octoprint", "host": "127.0.0.1", "enabled": false})),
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
            json!({"kind": "octoprint", "host": "127.0.0.1", "secret": "octo-key",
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
        public_only: false,
    };
    // A wrong key is turned away, and an owner who may not reach the local
    // network doesn't get through by name.
    let wrong = octoprint::Client::new(target("nope")).job().await;
    assert!(matches!(wrong, Err(http::Error::Denied)), "{wrong:?}");
    let refused = octoprint::Client::new(octoprint::Target {
        base: http::base_url(&format!("localhost:{port}"), None),
        public_only: true,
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
mod sim_moonraker_ws {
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
            json!({"kind": "moonraker", "host": "127.0.0.1", "secret": "secret-key",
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
        public_only: false,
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
    // It keeps asking, every poll.
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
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

// ---- B4: sqlx 0.9 and the backend leftovers ----

/// A print keeps one filament however its others are taken off: removed
/// from everywhere at once (two tabs, an assistant and the page), all but
/// one go, and the request that would take the last one is refused. Runs
/// on several threads so the requests really overlap.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_print_keeps_one_filament_when_removals_race() {
    const FILAMENTS: usize = 4;
    let pool = test_db().await;
    let app = app(pool).await;
    let gcode = orca_gcode(&[("Generic PETG @System", "10")]);
    let (status, print) = post_gcode(&app, "Vase.gcode", &gcode).await;
    assert_eq!(status, StatusCode::CREATED, "{print}");
    let print = print["id"].as_str().unwrap().to_string();
    let slots_of = |p: &Value| -> Vec<i64> {
        p["slots"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["slot"].as_i64().unwrap())
            .collect()
    };

    // A few rounds, to give a race more than one chance to show.
    for round in 1..=3 {
        let mut p = Value::Null;
        for _ in 1..FILAMENTS {
            let (status, added) =
                call(&app, Method::POST, &format!("/prints/{print}/slots"), None).await;
            assert_eq!(status, StatusCode::CREATED, "{added}");
            p = added;
        }
        let slots = slots_of(&p);
        assert_eq!(slots.len(), FILAMENTS, "round {round}: {p}");
        let removals = slots
            .iter()
            .map(|n| (Method::DELETE, format!("/prints/{print}/slots/{n}"), None))
            .collect();
        let statuses = at_once(&app, removals).await;
        let removed = statuses.iter().filter(|s| **s == StatusCode::OK).count();
        assert_eq!(removed, FILAMENTS - 1, "round {round}: {statuses:?}");
        let (_, p) = call(&app, Method::GET, &format!("/prints/{print}"), None).await;
        assert_eq!(slots_of(&p).len(), 1, "round {round}: {p}");
    }

    // One at a time it says why, and a filament that isn't there is not found.
    let (_, p) = call(&app, Method::GET, &format!("/prints/{print}"), None).await;
    let last = slots_of(&p)[0];
    let (status, body) = call(
        &app,
        Method::DELETE,
        &format!("/prints/{print}/slots/{last}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(
        body["error"]["message"],
        "a print needs at least one filament"
    );
    let (status, body) = call(
        &app,
        Method::DELETE,
        &format!("/prints/{print}/slots/31"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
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
            json!({ "kind": "octoprint", "host": "192.0.2.1", "secret": "octo-key",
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

/// HueForge models one color, so a filament with several is left out of
/// its file whatever the number, never written as its first color.
#[tokio::test]
async fn hueforge_leaves_out_filaments_of_several_colors() {
    let pool = test_db().await;
    let app = app(pool).await;
    let mut red = new_spool("Red", "#c8102e", 800.0);
    red["filament"]["td_value"] = json!(1.2);
    call(&app, Method::POST, "/spools", Some(red)).await;
    for (name, colors) in [
        ("Duo", json!(["#ff0000", "#0000ff"])),
        (
            "Rainbow",
            json!(["#ff0000", "#00ff00", "#0000ff", "#ffff00"]),
        ),
    ] {
        let mut spool = new_spool(name, "#ff0000", 800.0);
        spool["filament"]["td_value"] = json!(2);
        spool["filament"]["color_hexes"] = colors;
        let (status, made) = call(&app, Method::POST, "/spools", Some(spool)).await;
        assert_eq!(status, StatusCode::CREATED, "{made}");
    }

    let req = Request::builder()
        .uri("/filaments/hueforge.csv")
        .body(Body::empty())
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(resp.headers()["x-skipped"], "2");
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let csv = String::from_utf8(bytes.to_vec()).unwrap();
    let lines: Vec<&str> = csv.lines().collect();
    assert_eq!(lines.len(), 2, "{csv}");
    assert!(lines[1].contains(",#C8102E,Red,1.2,"), "{csv}");
}

/// A Bambu Lab printer's connections keep to how far its owner may
/// connect, like the other kinds' do: someone who isn't an admin never
/// gets to the machine Rollcall runs on, for the printer's state (MQTT) or
/// its print files (FTPS), while an admin does.
#[tokio::test]
async fn bambu_connections_keep_to_the_owners_reach() {
    use rollcall::connect::bambu::{Session, Target, fetch_print};
    use rollcall::net::{LOCAL_OFF, Reach, THIS_MACHINE_OFF};
    let sim = sim_bambu::start("01S00F", "12345678", Default::default()).await;
    let target = |host: &str, reach: Reach| Target {
        host: host.into(),
        serial: "01S00F".into(),
        access_code: "12345678".into(),
        mqtt_port: sim.mqtt_port,
        ftps_port: sim.ftps_port,
        reach,
    };
    let config = rollcall::connect::tls::printer_config();

    for (reach, why) in [
        (Reach::Network, THIS_MACHINE_OFF),
        (Reach::Public, LOCAL_OFF),
    ] {
        for host in ["127.0.0.1", "localhost"] {
            let t = target(host, reach);
            let e = match Session::open(config.clone(), &t).await {
                Ok(_) => panic!("{reach:?} reached {host} over MQTT"),
                Err(e) => e,
            };
            assert!(e.to_string().contains(why), "{reach:?} {host}: {e}");
            let e = fetch_print(config.clone(), &t, "Benchy", None)
                .await
                .unwrap_err();
            assert!(e.to_string().contains(why), "{reach:?} {host}: {e}");
        }
    }
    // An admin's printer may be anywhere, this machine included.
    let admin = target("127.0.0.1", Reach::Anywhere);
    assert!(Session::open(config.clone(), &admin).await.is_ok());
    assert!(fetch_print(config, &admin, "Benchy", None).await.is_ok());
}

// -----------------------------------------------------------------------------
// Task P4 (platform): background jobs, backup checks, remote backup storage,
// password-protected backups.
// -----------------------------------------------------------------------------

/// Waits for a background job to end and returns it as it ended.
async fn job_done(app: &Router, job: &Value) -> Value {
    let id = job["id"].as_str().expect("a job");
    for _ in 0..1200 {
        let (status, j) = call(app, Method::GET, &format!("/jobs/{id}"), None).await;
        assert_eq!(status, StatusCode::OK, "{j}");
        if j["state"] != "running" {
            return j;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    panic!("the job never ended: {job}");
}

/// Scans the library folder and returns what the scan found.
async fn scan_library(app: &Router) -> Value {
    let (status, job) = call(app, Method::POST, "/models/scan", None).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{job}");
    assert_eq!(job["kind"], "library_scan");
    assert_eq!(job["state"], "running");
    let job = job_done(app, &job).await;
    assert_eq!(job["state"], "done", "{job}");
    job["result"].clone()
}

/// A job is its account's: it reports how far it is, ends once, can be
/// stopped, and one of a kind runs at a time.
#[tokio::test]
async fn background_jobs_report_and_end() {
    use rollcall::jobs;
    let pool = test_db().await;
    let st = state(pool.clone());
    let (alice, alice_id) = as_user_in(st.clone(), "alice").await;
    let (bob, bob_id) = as_user_in(st.clone(), "bob").await;
    let alice_id: uuid::Uuid = alice_id.parse().unwrap();
    let bob_id: uuid::Uuid = bob_id.parse().unwrap();
    // Bob is a member: he sees his own jobs only.
    call(
        &alice,
        Method::PUT,
        &format!("/users/{bob_id}"),
        Some(json!({ "role": "member" })),
    )
    .await;
    let mut events = open_events(&alice).await;

    // Work that waits to be told to go on, so the test sees it running.
    let go = Arc::new(tokio::sync::Notify::new());
    let wait = go.clone();
    let job = jobs::start(
        &pool,
        &st.events,
        alice_id,
        "test_work",
        &["models"],
        move |progress| async move {
            progress.phase("Counting", 4);
            progress.at(1, 4);
            wait.notified().await;
            progress.at(4, 4);
            progress.say("Counted");
            Ok(json!({ "counted": 4 }))
        },
    )
    .await
    .unwrap();
    assert_eq!(job.state, "running");
    let id = job.id;

    // How far it is shows while it runs, and is announced.
    let mut seen = Value::Null;
    for _ in 0..200 {
        let (_, j) = call(&alice, Method::GET, &format!("/jobs/{id}"), None).await;
        if j["total"] == 4 {
            seen = j;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    assert_eq!(seen["state"], "running", "{seen}");
    assert_eq!(
        (&seen["done"], &seen["message"]),
        (&json!(1), &json!("Counting"))
    );
    assert_eq!(seen["result"], Value::Null);
    let change = next_change(&mut events).await.expect("told about the job");
    assert_eq!(change["topic"], "jobs");

    // One of a kind at a time for an account; another account's is its own.
    let again = jobs::start(&pool, &st.events, alice_id, "test_work", &[], |_| async {
        Ok(Value::Null)
    })
    .await;
    assert!(
        matches!(&again, Err(rollcall::error::AppError::Conflict(m)) if m.contains("already running")),
        "{again:?}"
    );
    let theirs = jobs::start(&pool, &st.events, bob_id, "test_work", &[], |_| async {
        Ok(json!("bob's"))
    })
    .await
    .unwrap();
    let theirs = job_done(&bob, &json!({ "id": theirs.id })).await;
    assert_eq!(theirs["result"], "bob's");

    // It ends once, with what it made, and says what it changed.
    go.notify_one();
    let done = job_done(&alice, &json!({ "id": id })).await;
    assert_eq!(done["state"], "done", "{done}");
    assert_eq!(done["result"], json!({ "counted": 4 }));
    assert_eq!((&done["done"], &done["total"]), (&json!(4), &json!(4)));
    assert_eq!(done["message"], "Counted");
    assert!(done["finished_at"].is_string());
    let mut topics = Vec::new();
    while let Some(c) = next_change(&mut events).await {
        topics.push(c["topic"].as_str().unwrap().to_string());
    }
    assert!(topics.contains(&"models".to_string()), "{topics:?}");

    // The list is the account's own; an admin can ask for everyone's.
    let (_, mine) = call(&alice, Method::GET, "/jobs", None).await;
    assert_eq!(mine.as_array().unwrap().len(), 1, "{mine}");
    assert_eq!(mine[0]["id"], id.to_string());
    let (_, all) = call(&alice, Method::GET, "/jobs?all=true", None).await;
    assert_eq!(all.as_array().unwrap().len(), 2);
    let (_, bobs) = call(&bob, Method::GET, "/jobs?all=true", None).await;
    assert_eq!(
        bobs.as_array().unwrap().len(),
        1,
        "a member's own only: {bobs}"
    );
    assert_eq!(bobs[0]["owner_id"], bob_id.to_string());
    let (_, none) = call(&alice, Method::GET, "/jobs?kind=backup", None).await;
    assert_eq!(none, json!([]));
    // Someone else's job isn't there for a member, and is for an admin.
    let (status, _) = call(&bob, Method::GET, &format!("/jobs/{id}"), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = call(&bob, Method::POST, &format!("/jobs/{id}/cancel"), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = call(
        &alice,
        Method::GET,
        &format!("/jobs/{}", theirs["id"].as_str().unwrap()),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    // Now that the first ended, another of its kind starts.
    let next = jobs::start(&pool, &st.events, alice_id, "test_work", &[], |_| async {
        Err(rollcall::error::AppError::BadRequest("no folder".into()))
    })
    .await
    .unwrap();
    let failed = job_done(&alice, &json!({ "id": next.id })).await;
    assert_eq!(
        (&failed["state"], &failed["error"]),
        (&json!("failed"), &json!("no folder"))
    );

    // Cancelling stops the work at its next safe place.
    let stoppable = jobs::start(
        &pool,
        &st.events,
        alice_id,
        "test_work",
        &[],
        |p| async move {
            loop {
                p.check()?;
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
        },
    )
    .await
    .unwrap();
    let (status, asked) = call(
        &alice,
        Method::POST,
        &format!("/jobs/{}/cancel", stoppable.id),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{asked}");
    let stopped = job_done(&alice, &json!({ "id": stoppable.id })).await;
    assert_eq!(stopped["state"], "cancelled", "{stopped}");
    // Asking again, of a job that ended, changes nothing.
    let (status, same) = call(
        &alice,
        Method::POST,
        &format!("/jobs/{}/cancel", stoppable.id),
        None,
    )
    .await;
    assert_eq!(
        (status, &same["state"]),
        (StatusCode::OK, &json!("cancelled"))
    );

    // Work that panics ends as failed rather than running for good.
    let broken = jobs::start(&pool, &st.events, alice_id, "test_work", &[], |_| async {
        if true {
            panic!("a bug in the work");
        }
        Ok(Value::Null)
    })
    .await
    .unwrap();
    let broken = job_done(&alice, &json!({ "id": broken.id })).await;
    assert_eq!(broken["state"], "failed");
    assert!(
        !broken["error"].as_str().unwrap().contains("a bug"),
        "{broken}"
    );

    // A view-only account reads its jobs and starts or stops none.
    call(
        &alice,
        Method::PUT,
        &format!("/users/{bob_id}"),
        Some(json!({ "role": "viewer" })),
    )
    .await;
    let (status, _) = call(&bob, Method::GET, "/jobs", None).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = call(
        &bob,
        Method::POST,
        &format!("/jobs/{}/cancel", theirs["id"].as_str().unwrap()),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

/// The server stopping cuts a job off, and it says so afterwards: at once
/// when the server shut down in order, at the next start when it didn't.
#[tokio::test]
async fn jobs_cut_off_by_a_stop_say_so() {
    use rollcall::db::q;
    use rollcall::jobs;
    let pool = test_db().await;
    let st = state(pool.clone());
    let (app, me) = as_user_in(st.clone(), "alice").await;
    let me: uuid::Uuid = me.parse().unwrap();

    let job = jobs::start(&pool, &st.events, me, "test_stop", &[], |_| async {
        std::future::pending::<()>().await;
        Ok(Value::Null)
    })
    .await
    .unwrap();
    st.events.close();
    let cut = job_done(&app, &json!({ "id": job.id })).await;
    assert_eq!(cut["state"], "interrupted", "{cut}");
    assert!(cut["error"].as_str().unwrap().contains("stopped"), "{cut}");

    // One the server never got to end (it was killed) is still `running`
    // in the table when Rollcall starts again.
    let lost = rollcall::db::new_id();
    let at = rollcall::db::now();
    pool.run(
        q(
            "INSERT INTO jobs (id, owner_id, kind, state, done, total, created_at, updated_at) \
           VALUES ($1, $2, 'library_scan', 'running', 3, 9, $3, $4)",
        )
        .bind(lost)
        .bind(me)
        .bind(at)
        .bind(at),
    )
    .await
    .unwrap();
    jobs::recover(&pool).await;
    let (_, j) = call(&app, Method::GET, &format!("/jobs/{lost}"), None).await;
    assert_eq!(j["state"], "interrupted", "{j}");
    assert_eq!((&j["done"], &j["total"]), (&json!(3), &json!(9)));
    assert!(j["finished_at"].is_string());
    // And a scan can be started again afterwards: nothing holds its place.
    let (status, e) = call(&app, Method::POST, "/models/scan", None).await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "no library folder here: {e}"
    );
}

/// Every entry of a backup file, by name.
fn unzip(bytes: &[u8]) -> Vec<(String, Vec<u8>)> {
    use std::io::Read;
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    (0..zip.len())
        .map(|i| {
            let mut entry = zip.by_index(i).unwrap();
            let mut data = Vec::new();
            entry.read_to_end(&mut data).unwrap();
            (entry.name().unwrap().to_string(), data)
        })
        .collect()
}

fn rezip(files: &[(String, Vec<u8>)]) -> Vec<u8> {
    let refs: Vec<(&str, &[u8])> = files
        .iter()
        .map(|(n, d)| (n.as_str(), d.as_slice()))
        .collect();
    zip_of(&refs)
}

/// A backup is checked by reading it back and loading it into a throwaway
/// database: the result is kept beside the file, a damaged or changed file
/// fails with the reason, and the live database is never touched.
#[tokio::test]
async fn a_backup_is_checked_without_touching_what_is_live() {
    let pool = test_db().await;
    let mut st = state(pool.clone());
    let uploads = test_upload_dir();
    st.uploads = Arc::new(uploads.clone());
    let dir = test_upload_dir();
    st.backups = Arc::new(dir.clone());
    let app = signed_in(st).await;

    let (status, spool) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Galaxy Black", "#101010", 1000.0)),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{spool}");
    let id = spool["id"].as_str().unwrap().to_string();
    let png: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR a photo for the check";
    let (status, _) = upload(&app, &[("spool_id", &id)], Some(("a.png", png))).await;
    assert_eq!(status, StatusCode::CREATED);
    call(
        &app,
        Method::POST,
        &format!("/spools/{id}/weight"),
        Some(json!({ "kind": "quick_adjust", "delta_g": -20 })),
    )
    .await;

    // A backup is checked as it is made, by default, and says so.
    let (status, made) = call(&app, Method::POST, "/admin/backups", None).await;
    assert_eq!(status, StatusCode::CREATED, "{made}");
    assert_eq!(made["check"]["ok"], true, "{made}");
    assert_eq!(made["encrypted"], false);
    let name = made["name"].as_str().unwrap().to_string();
    let (_, overview) = call(&app, Method::GET, "/admin/backups", None).await;
    assert_eq!(overview["settings"]["check_after"], true);
    let listed = &overview["backups"][0];
    assert_eq!(listed["check"]["ok"], true, "{overview}");
    assert!(listed["check"]["checked_at"].is_string());
    let detail = listed["check"]["detail"].as_str().unwrap();
    assert!(
        detail.contains("loaded into an empty database") && detail.contains(", 1 file."),
        "{detail}"
    );
    // It carries its own list of what it holds.
    let bytes = std::fs::read(dir.join(&name)).unwrap();
    let files = unzip(&bytes);
    let manifest: Value = serde_json::from_slice(
        &files
            .iter()
            .find(|(n, _)| n == "manifest.json")
            .expect("a manifest")
            .1,
    )
    .unwrap();
    assert_eq!(manifest["tables"]["spools"], 1);
    assert_eq!(manifest["tables"]["users"], 1);
    assert_eq!(manifest["files"].as_object().unwrap().len(), 1);
    assert_eq!(manifest["data_sha256"].as_str().unwrap().len(), 64);

    // Checking by hand is a job; what is live stays exactly as it was.
    let before = snapshot(&app).await;
    let (status, job) = call(
        &app,
        Method::POST,
        &format!("/admin/backups/{name}/check"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED, "{job}");
    assert_eq!(job["kind"], "backup_check");
    let job = job_done(&app, &job).await;
    assert_eq!(job["state"], "done", "{job}");
    assert_eq!(job["result"]["ok"], true);
    assert_same(&before, &snapshot(&app).await);
    let (status, _) = call(
        &app,
        Method::POST,
        "/admin/backups/rollcall-backup-20200101-000000.zip/check",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = call(&app, Method::POST, "/admin/backups/..%2Fx.zip/check", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Files that can't be restored fail, each with its reason.
    let check = |file: &'static str, bytes: Vec<u8>| {
        let (app, dir) = (app.clone(), dir.clone());
        async move {
            std::fs::write(dir.join(file), bytes).unwrap();
            let (status, job) = call(
                &app,
                Method::POST,
                &format!("/admin/backups/{file}/check"),
                None,
            )
            .await;
            assert_eq!(status, StatusCode::ACCEPTED, "{job}");
            let job = job_done(&app, &job).await;
            assert_eq!(job["state"], "done", "{job}");
            job["result"].clone()
        }
    };
    let data_of = |files: &[(String, Vec<u8>)]| -> Value {
        serde_json::from_slice(&files.iter().find(|(n, _)| n == "rollcall.json").unwrap().1)
            .unwrap()
    };
    let with_data = |files: &[(String, Vec<u8>)], data: &Value| -> Vec<(String, Vec<u8>)> {
        files
            .iter()
            .map(|(n, d)| match n.as_str() {
                "rollcall.json" => (n.clone(), data.to_string().into_bytes()),
                _ => (n.clone(), d.clone()),
            })
            .collect()
    };
    // Cut short.
    let r = check(
        "rollcall-backup-20200101-000001.zip",
        bytes[..bytes.len() / 2].to_vec(),
    )
    .await;
    assert_eq!(r["ok"], false, "{r}");
    assert!(r["detail"].as_str().unwrap().contains("not a zip"), "{r}");
    // A row taken out: the data no longer matches the backup's own list.
    let mut data = data_of(&files);
    data["tables"]["spool_weight_events"]
        .as_array_mut()
        .unwrap()
        .pop();
    let r = check(
        "rollcall-backup-20200101-000002.zip",
        rezip(&with_data(&files, &data)),
    )
    .await;
    assert_eq!(r["ok"], false, "{r}");
    assert!(
        r["detail"]
            .as_str()
            .unwrap()
            .contains("spool_weight_events has"),
        "{r}"
    );
    // The same number of rows, one changed: the checksum tells.
    let mut data = data_of(&files);
    data["tables"]["spools"][0]["notes"] = json!("changed afterwards");
    let r = check(
        "rollcall-backup-20200101-000003.zip",
        rezip(&with_data(&files, &data)),
    )
    .await;
    assert_eq!(r["ok"], false, "{r}");
    assert!(r["detail"].as_str().unwrap().contains("checksum"), "{r}");
    // A photo missing from the file.
    let without_photo: Vec<_> = files
        .iter()
        .filter(|(n, _)| !n.starts_with("photos/"))
        .cloned()
        .collect();
    let r = check("rollcall-backup-20200101-000004.zip", rezip(&without_photo)).await;
    assert_eq!(r["ok"], false, "{r}");
    assert!(
        r["detail"].as_str().unwrap().contains("not in the file"),
        "{r}"
    );
    // From an older version, with no list: what can be checked still is.
    // A spool that points at a filament that isn't there reads fine and
    // counts right, and only loading it shows that it can't be restored.
    let old_style: Vec<_> = files
        .iter()
        .filter(|(n, _)| n != "manifest.json")
        .cloned()
        .collect();
    let r = check("rollcall-backup-20200101-000005.zip", rezip(&old_style)).await;
    assert_eq!(r["ok"], true, "{r}");
    assert!(
        r["detail"].as_str().unwrap().contains("older version"),
        "{r}"
    );
    let mut data = data_of(&old_style);
    data["tables"]["spools"][0]["filament_id"] = json!(uuid::Uuid::new_v4().to_string());
    let r = check(
        "rollcall-backup-20200101-000006.zip",
        rezip(&with_data(&old_style, &data)),
    )
    .await;
    assert_eq!(r["ok"], false, "{r}");
    assert!(
        r["detail"]
            .as_str()
            .unwrap()
            .contains("doesn't load into a database"),
        "{r}"
    );
    // A value that isn't what its column holds.
    let mut data = data_of(&old_style);
    data["tables"]["spools"][0]["initial_weight_g"] = json!("a lot");
    let r = check(
        "rollcall-backup-20200101-000007.zip",
        rezip(&with_data(&old_style, &data)),
    )
    .await;
    assert_eq!(r["ok"], false, "{r}");
    assert!(
        r["detail"].as_str().unwrap().contains("initial_weight_g"),
        "{r}"
    );

    // The list shows each file's last check, and none of this touched
    // what is live.
    let (_, overview) = call(&app, Method::GET, "/admin/backups", None).await;
    let checks: std::collections::BTreeMap<&str, bool> = overview["backups"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| {
            (
                b["name"].as_str().unwrap(),
                b["check"]["ok"].as_bool().unwrap(),
            )
        })
        .collect();
    assert_eq!(checks.len(), 8);
    assert_eq!(checks.values().filter(|ok| **ok).count(), 2, "{checks:?}");
    assert_same(&before, &snapshot(&app).await);
    // Nothing is left in the temporary folder.
    let left: Vec<_> = std::fs::read_dir(std::env::temp_dir())
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with("rollcall-check-"))
        .collect();
    // (Other tests check backups at the same time; theirs come and go.)
    assert!(left.len() < 20, "{left:?}");

    // Deleting a backup forgets its check; turning the check off makes
    // backups without one.
    let (status, _) = call(
        &app,
        Method::DELETE,
        "/admin/backups/rollcall-backup-20200101-000001.zip",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, saved) = call(
        &app,
        Method::PUT,
        "/admin/backups/settings",
        Some(json!({ "enabled": true, "interval_hours": 24, "keep": 30, "check_after": false })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["check_after"], false);
    // Left out, it stays as it is.
    let (_, saved) = call(
        &app,
        Method::PUT,
        "/admin/backups/settings",
        Some(json!({ "enabled": true, "interval_hours": 24, "keep": 30 })),
    )
    .await;
    assert_eq!(saved["check_after"], false);
    let (status, made) = call(&app, Method::POST, "/admin/backups", None).await;
    assert_eq!(status, StatusCode::CREATED, "{made}");
    assert_eq!(made["check"], Value::Null);
    let checked: i64 = pool
        .scalar(rollcall::db::q("SELECT count(*) FROM backup_checks"))
        .await
        .unwrap();
    assert_eq!(
        checked, 7,
        "the deleted file's check is gone, the new one has none"
    );

    // The files that are deleted to keep only the newest take their
    // checks with them.
    call(
        &app,
        Method::PUT,
        "/admin/backups/settings",
        Some(json!({ "enabled": true, "interval_hours": 24, "keep": 1, "check_after": true })),
    )
    .await;
    let (status, made) = call(&app, Method::POST, "/admin/backups", None).await;
    assert_eq!(status, StatusCode::CREATED, "{made}");
    let (_, overview) = call(&app, Method::GET, "/admin/backups", None).await;
    assert_eq!(overview["backups"].as_array().unwrap().len(), 1, "keep 1");
    assert_eq!(overview["backups"][0]["check"]["ok"], true);
    assert_eq!(overview["settings"]["last_error"], Value::Null);
    let checked: i64 = pool
        .scalar(rollcall::db::q("SELECT count(*) FROM backup_checks"))
        .await
        .unwrap();
    assert_eq!(checked, 1);
    let good = overview["backups"][0]["name"].as_str().unwrap().to_string();

    // A backup that can't be restored (here a photo's row names a file no
    // restore would take) is made, fails its check, and is told as failed.
    // The newest backup that can be restored stays, however many are kept.
    pool.run(
        rollcall::db::q(
            "INSERT INTO photos (id, spool_id, file_name, content_type, size_bytes, \
             original_name, created_at) VALUES ($1, $2, $3, 'image/png', 3, 'x.png', $4)",
        )
        .bind(rollcall::db::new_id())
        .bind(id.parse::<uuid::Uuid>().unwrap())
        .bind("../not a photo.png")
        .bind(rollcall::db::now()),
    )
    .await
    .unwrap();
    for round in 1..=2 {
        let (status, job) = call(&app, Method::POST, "/admin/backups?background=true", None).await;
        assert_eq!(status, StatusCode::ACCEPTED, "{job}");
        let job = job_done(&app, &job).await;
        assert_eq!(job["state"], "failed", "{job}");
        let why = job["error"].as_str().unwrap();
        assert!(
            why.contains("didn't pass its check") && why.contains("unexpected file name"),
            "{why}"
        );
        let (_, overview) = call(&app, Method::GET, "/admin/backups", None).await;
        let list = overview["backups"].as_array().unwrap();
        assert_eq!(
            list.len(),
            2,
            "round {round}: the good one and the newest: {overview}"
        );
        assert_eq!(list[0]["check"]["ok"], false);
        assert_eq!(
            (&list[1]["name"], &list[1]["check"]["ok"]),
            (&json!(good), &json!(true))
        );
        assert!(
            overview["settings"]["last_error"]
                .as_str()
                .unwrap()
                .contains("didn't pass its check"),
            "{overview}"
        );
    }

    std::fs::remove_dir_all(uploads).ok();
    std::fs::remove_dir_all(dir).ok();
}

/// A small S3-compatible server for tests. It checks each request's
/// Signature Version 4 itself, from the request as it arrived, and keeps
/// the objects in memory.
mod fake_s3 {
    use axum::{
        Router,
        body::Bytes,
        extract::State,
        http::{HeaderMap, Method, StatusCode, Uri},
        response::{IntoResponse, Response},
    };
    use sha2::{Digest, Sha256};
    use std::{
        collections::BTreeMap,
        sync::{Arc, Mutex},
    };

    #[derive(Default)]
    pub struct Store {
        pub objects: BTreeMap<String, Vec<u8>>,
        /// Why requests were refused.
        pub refused: Vec<String>,
        pub puts: usize,
        pub deletes: usize,
        pub lists: usize,
    }

    #[derive(Clone)]
    struct Server {
        access: String,
        secret: String,
        region: String,
        bucket: String,
        host: String,
        store: Arc<Mutex<Store>>,
    }

    /// Starts one that knows these keys, and returns its address.
    pub async fn start(
        access: &str,
        secret: &str,
        region: &str,
        bucket: &str,
    ) -> (String, Arc<Mutex<Store>>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let store: Arc<Mutex<Store>> = Default::default();
        let server = Server {
            access: access.into(),
            secret: secret.into(),
            region: region.into(),
            bucket: bucket.into(),
            host: addr.to_string(),
            store: store.clone(),
        };
        let app = Router::new()
            .fallback(handle)
            .layer(axum::extract::DefaultBodyLimit::disable())
            .with_state(server);
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        (format!("http://{addr}"), store)
    }

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    fn hmac(key: &[u8], data: &str) -> Vec<u8> {
        let key = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, key);
        ring::hmac::sign(&key, data.as_bytes()).as_ref().to_vec()
    }

    fn decode(s: &str) -> String {
        let raw = s.as_bytes();
        let mut out = Vec::new();
        let mut i = 0;
        while i < raw.len() {
            if raw[i] == b'%' {
                out.push(u8::from_str_radix(&s[i + 1..i + 3], 16).unwrap());
                i += 3;
            } else {
                out.push(raw[i]);
                i += 1;
            }
        }
        String::from_utf8(out).unwrap()
    }

    fn encode(s: &str) -> String {
        s.bytes()
            .map(|b| match b {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                    (b as char).to_string()
                }
                _ => format!("%{b:02X}"),
            })
            .collect()
    }

    fn error(status: StatusCode, code: &str, message: &str) -> Response {
        (
            status,
            format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Error><Code>{code}</Code>\
                 <Message>{message}</Message><RequestId>1</RequestId></Error>"
            ),
        )
            .into_response()
    }

    /// The signature this request must carry, worked out from what arrived.
    fn expected(
        s: &Server,
        method: &Method,
        uri: &Uri,
        headers: &HeaderMap,
    ) -> Result<String, String> {
        let auth = headers
            .get("authorization")
            .and_then(|v| v.to_str().ok())
            .ok_or("no Authorization")?;
        let rest = auth
            .strip_prefix("AWS4-HMAC-SHA256 ")
            .ok_or("not AWS4-HMAC-SHA256")?;
        let part = |name: &str| {
            rest.split(", ")
                .find_map(|p| p.strip_prefix(name))
                .ok_or(format!("no {name}"))
        };
        let (credential, signed, given) = (
            part("Credential=")?,
            part("SignedHeaders=")?,
            part("Signature=")?,
        );
        let stamp = headers
            .get("x-amz-date")
            .and_then(|v| v.to_str().ok())
            .ok_or("no x-amz-date")?;
        let scope = format!("{}/{}/s3/aws4_request", &stamp[..8], s.region);
        if credential != format!("{}/{scope}", s.access) {
            return Err(format!("credential {credential}"));
        }
        let at = chrono::NaiveDateTime::parse_from_str(stamp, "%Y%m%dT%H%M%SZ")
            .map_err(|e| e.to_string())?
            .and_utc();
        if (chrono::Utc::now() - at).num_minutes().abs() > 15 {
            return Err("the request's time is too far off".into());
        }
        for needed in ["host", "x-amz-content-sha256", "x-amz-date"] {
            if !signed.split(';').any(|h| h == needed) {
                return Err(format!("{needed} isn't signed"));
            }
        }
        if headers.get("host").and_then(|v| v.to_str().ok()) != Some(s.host.as_str()) {
            return Err("the Host header isn't this server's".into());
        }
        let mut query: Vec<(String, String)> = uri
            .query()
            .unwrap_or("")
            .split('&')
            .filter(|p| !p.is_empty())
            .map(|p| {
                let (k, v) = p.split_once('=').unwrap_or((p, ""));
                (encode(&decode(k)), encode(&decode(v)))
            })
            .collect();
        query.sort();
        let query: Vec<String> = query.iter().map(|(k, v)| format!("{k}={v}")).collect();
        let mut canonical_headers = String::new();
        for name in signed.split(';') {
            let value = headers
                .get(name)
                .and_then(|v| v.to_str().ok())
                .ok_or(format!("signed header {name} wasn't sent"))?;
            canonical_headers.push_str(&format!("{name}:{}\n", value.trim()));
        }
        let payload = headers
            .get("x-amz-content-sha256")
            .and_then(|v| v.to_str().ok())
            .ok_or("no x-amz-content-sha256")?;
        let request = format!(
            "{method}\n{}\n{}\n{canonical_headers}\n{signed}\n{payload}",
            uri.path(),
            query.join("&")
        );
        let to_sign = format!(
            "AWS4-HMAC-SHA256\n{stamp}\n{scope}\n{}",
            hex(&Sha256::digest(request.as_bytes()))
        );
        let mut key = hmac(format!("AWS4{}", s.secret).as_bytes(), &stamp[..8]);
        for step in [s.region.as_str(), "s3", "aws4_request"] {
            key = hmac(&key, step);
        }
        let want = hex(&hmac(&key, &to_sign));
        if want != given {
            return Err("SignatureDoesNotMatch".into());
        }
        Ok(payload.to_string())
    }

    async fn handle(
        State(s): State<Server>,
        method: Method,
        uri: Uri,
        headers: HeaderMap,
        body: Bytes,
    ) -> Response {
        let refuse = |why: String| {
            s.store.lock().unwrap().refused.push(why.clone());
            if why == "SignatureDoesNotMatch" {
                error(
                    StatusCode::FORBIDDEN,
                    "SignatureDoesNotMatch",
                    "The request signature we calculated does not match the signature you provided.",
                )
            } else {
                error(StatusCode::FORBIDDEN, "AccessDenied", &why)
            }
        };
        let payload = match expected(&s, &method, &uri, &headers) {
            Ok(p) => p,
            Err(why) => return refuse(why),
        };
        if payload != hex(&Sha256::digest(&body)) {
            return refuse("what was sent isn't what was signed".into());
        }
        let path = decode(uri.path());
        let (bucket, key) = match path.trim_start_matches('/').split_once('/') {
            Some((b, k)) => (b.to_string(), k.to_string()),
            None => (path.trim_start_matches('/').to_string(), String::new()),
        };
        if bucket != s.bucket {
            return error(
                StatusCode::NOT_FOUND,
                "NoSuchBucket",
                "The specified bucket does not exist",
            );
        }
        let mut store = s.store.lock().unwrap();
        match method {
            Method::PUT if !key.is_empty() => {
                // Sent with its length, not in pieces of unknown size.
                let length = headers
                    .get("content-length")
                    .and_then(|v| v.to_str().ok())
                    .and_then(|v| v.parse::<usize>().ok());
                if length != Some(body.len()) || headers.contains_key("transfer-encoding") {
                    drop(store);
                    return refuse("a PUT needs its Content-Length".into());
                }
                store.puts += 1;
                store.objects.insert(key, body.to_vec());
                StatusCode::OK.into_response()
            }
            Method::DELETE if !key.is_empty() => {
                store.deletes += 1;
                store.objects.remove(&key);
                StatusCode::NO_CONTENT.into_response()
            }
            Method::GET if key.is_empty() => {
                store.lists += 1;
                let param = |name: &str| {
                    uri.query().unwrap_or("").split('&').find_map(|p| {
                        let (k, v) = p.split_once('=')?;
                        (k == name).then(|| decode(v))
                    })
                };
                if param("list-type").as_deref() != Some("2") {
                    return error(StatusCode::BAD_REQUEST, "InvalidArgument", "list-type");
                }
                let prefix = param("prefix").unwrap_or_default();
                // Two to a page, so a listing takes several requests. The
                // token has the characters a real one has.
                let after =
                    param("continuation-token").map(|t| t.trim_start_matches("t+/=").to_string());
                let keys: Vec<&String> = store
                    .objects
                    .keys()
                    .filter(|k| k.starts_with(&prefix))
                    .filter(|k| after.as_ref().is_none_or(|a| *k > a))
                    .collect();
                let page: Vec<&String> = keys.iter().take(2).copied().collect();
                let more = keys.len() > page.len();
                let mut xml = String::from(
                    "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<ListBucketResult \
                     xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\">",
                );
                xml.push_str(&format!(
                    "<Name>{}</Name><Prefix>{prefix}</Prefix><KeyCount>{}</KeyCount>\
                     <MaxKeys>2</MaxKeys><IsTruncated>{more}</IsTruncated>",
                    s.bucket,
                    page.len()
                ));
                for k in &page {
                    xml.push_str(&format!(
                        "<Contents><Key>{}</Key><Size>{}</Size></Contents>",
                        k.replace('&', "&amp;"),
                        store.objects[*k].len()
                    ));
                }
                if more {
                    xml.push_str(&format!(
                        "<NextContinuationToken>t+/={}</NextContinuationToken>",
                        page.last().unwrap()
                    ));
                }
                xml.push_str("</ListBucketResult>");
                (StatusCode::OK, xml).into_response()
            }
            _ => error(StatusCode::METHOD_NOT_ALLOWED, "MethodNotAllowed", "no"),
        }
    }
}

/// After a backup is written it is copied to S3-compatible storage, each
/// request signed, and only the newest are kept there too.
#[tokio::test]
async fn backups_are_copied_to_s3_compatible_storage() {
    const ACCESS: &str = "AKIAROLLCALLTEST0001";
    const SECRET: &str = "s3cr3t/Key+With=Signs/0123456789abcdefgh";
    let pool = test_db().await;
    let mut st = state(pool.clone());
    let dir = test_upload_dir();
    st.backups = Arc::new(dir.clone());
    let app = signed_in(st).await;
    let (endpoint, store) = fake_s3::start(ACCESS, SECRET, "eu-test-1", "attic").await;
    // Other things in the bucket, which are none of Rollcall's business.
    {
        let mut s = store.lock().unwrap();
        for key in [
            "rollcall/notes & plans.txt",
            "rollcall-backup-20200101-000000.zip",
            "other/rollcall-backup-20200101-000000.zip",
            "rollcall/older/rollcall-backup-20200101-000000.zip",
        ] {
            s.objects.insert(key.into(), b"not ours".to_vec());
        }
    }
    let remote = |more: Value| {
        let mut body = json!({
            "enabled": true, "endpoint": endpoint, "region": "eu-test-1", "bucket": "attic",
            "prefix": "/rollcall/", "access_key": ACCESS, "path_style": true,
        });
        for (k, v) in more.as_object().unwrap() {
            body[k] = v.clone();
        }
        body
    };
    let backups_there = || {
        let s = store.lock().unwrap();
        s.objects
            .keys()
            .filter(|k| k.starts_with("rollcall/rollcall-backup-"))
            .map(|k| k.trim_start_matches("rollcall/").to_string())
            .collect::<Vec<_>>()
    };

    // Nothing is set up at first, and half a setup isn't turned on.
    let (_, overview) = call(&app, Method::GET, "/admin/backups", None).await;
    assert_eq!(overview["remote"]["enabled"], false);
    assert_eq!(overview["remote"]["secret_key_set"], false);
    let (status, e) = call(
        &app,
        Method::PUT,
        "/admin/backups/remote",
        Some(remote(json!({}))),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{e}");
    assert!(
        e["error"]["message"]
            .as_str()
            .unwrap()
            .contains("the secret key")
    );
    for bad in [
        json!({ "endpoint": "s3.example.com", "secret_key": SECRET }),
        json!({ "endpoint": "ftp://s3.example.com", "secret_key": SECRET }),
        json!({ "endpoint": "https://user:pw@s3.example.com", "secret_key": SECRET }),
        json!({ "bucket": "has space", "secret_key": SECRET }),
        json!({ "prefix": "a/../b", "secret_key": SECRET }),
        json!({ "region": "eu west", "secret_key": SECRET }),
    ] {
        let (status, e) = call(
            &app,
            Method::PUT,
            "/admin/backups/remote",
            Some(remote(bad.clone())),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}: {e}");
    }
    let (status, saved) = call(
        &app,
        Method::PUT,
        "/admin/backups/remote",
        Some(remote(json!({ "secret_key": SECRET }))),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["secret_key_set"], true);
    assert_eq!(saved["prefix"], "rollcall");
    assert!(!saved.to_string().contains(SECRET), "never given back");
    let (_, overview) = call(&app, Method::GET, "/admin/backups", None).await;
    assert!(!overview.to_string().contains(SECRET));
    assert_eq!(overview["remote"]["access_key"], ACCESS);

    // Trying it out lists what is there.
    let (status, tried) = call(&app, Method::POST, "/admin/backups/remote/test", None).await;
    assert_eq!(status, StatusCode::OK, "{tried}");
    assert_eq!(tried["backups"], 0);

    // Each backup is copied as it is made; with "keep 2", the third
    // pushes the first out, here and there.
    call(
        &app,
        Method::PUT,
        "/admin/backups/settings",
        Some(json!({ "enabled": true, "interval_hours": 24, "keep": 2 })),
    )
    .await;
    let mut names = Vec::new();
    for _ in 0..3 {
        let (status, made) = call(&app, Method::POST, "/admin/backups", None).await;
        assert_eq!(status, StatusCode::CREATED, "{made}");
        names.push(made["name"].as_str().unwrap().to_string());
    }
    let mut there = backups_there();
    there.sort_by_key(|n| names.iter().position(|x| x == n));
    assert_eq!(there, names[1..], "the two newest");
    {
        let s = store.lock().unwrap();
        assert_eq!(s.refused, Vec::<String>::new());
        assert_eq!((s.puts, s.deletes), (3, 1));
        for name in &names[1..] {
            assert_eq!(
                s.objects[&format!("rollcall/{name}")],
                std::fs::read(dir.join(name)).unwrap(),
                "byte for byte"
            );
        }
        assert_eq!(
            s.objects.len(),
            4 + 2,
            "the rest of the bucket is left alone"
        );
    }
    let (_, overview) = call(&app, Method::GET, "/admin/backups", None).await;
    assert_eq!(overview["remote"]["last_name"], names[2].as_str());
    assert!(overview["remote"]["last_at"].is_string());
    assert_eq!(overview["remote"]["last_error"], Value::Null);
    assert_eq!(overview["backups"].as_array().unwrap().len(), 2);

    // Saving without the secret key keeps it.
    let (status, saved) = call(
        &app,
        Method::PUT,
        "/admin/backups/remote",
        Some(remote(json!({}))),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let (_, tried) = call(&app, Method::POST, "/admin/backups/remote/test", None).await;
    assert_eq!(tried["backups"], 2, "{tried}");

    // A wrong key: the backup is made, the copy fails, and both the job
    // and the page say why, in the storage's own words.
    call(
        &app,
        Method::PUT,
        "/admin/backups/remote",
        Some(remote(json!({ "secret_key": "not the secret key" }))),
    )
    .await;
    let (status, e) = call(&app, Method::POST, "/admin/backups/remote/test", None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{e}");
    assert!(
        e["error"]["message"]
            .as_str()
            .unwrap()
            .contains("SignatureDoesNotMatch"),
        "{e}"
    );
    let (status, job) = call(&app, Method::POST, "/admin/backups?background=true", None).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{job}");
    assert_eq!(job["kind"], "backup");
    let job = job_done(&app, &job).await;
    assert_eq!(job["state"], "failed", "{job}");
    let why = job["error"].as_str().unwrap();
    assert!(
        why.contains("copying it to the remote storage failed")
            && why.contains("SignatureDoesNotMatch"),
        "{why}"
    );
    assert!(!why.contains("not the secret key"));
    let (_, overview) = call(&app, Method::GET, "/admin/backups", None).await;
    assert!(
        overview["remote"]["last_error"]
            .as_str()
            .unwrap()
            .contains("SignatureDoesNotMatch"),
        "{overview}"
    );
    assert!(overview["remote"]["last_error_at"].is_string());
    assert_eq!(
        overview["remote"]["last_name"],
        names[2].as_str(),
        "the last that worked"
    );
    assert!(
        overview["settings"]["last_error"]
            .as_str()
            .unwrap()
            .contains("remote storage"),
        "what the backup_failed notification tells: {overview}"
    );
    assert_eq!(backups_there().len(), 2, "nothing new there");
    assert_eq!(
        overview["backups"].as_array().unwrap().len(),
        2,
        "but made here"
    );

    // With the right key again, a backup in the background copies, and
    // the failure is cleared.
    call(
        &app,
        Method::PUT,
        "/admin/backups/remote",
        Some(remote(json!({ "secret_key": SECRET }))),
    )
    .await;
    let (status, job) = call(&app, Method::POST, "/admin/backups?background=true", None).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{job}");
    let job = job_done(&app, &job).await;
    assert_eq!(job["state"], "done", "{job}");
    let newest = job["result"]["name"].as_str().unwrap().to_string();
    assert_eq!(job["result"]["check"]["ok"], true);
    assert!(backups_there().contains(&newest));
    assert_eq!(backups_there().len(), 2);
    let (_, overview) = call(&app, Method::GET, "/admin/backups", None).await;
    assert_eq!(overview["remote"]["last_error"], Value::Null);
    assert_eq!(overview["remote"]["last_name"], newest.as_str());
    assert_eq!(overview["settings"]["last_error"], Value::Null);
    let (_, jobs) = call(&app, Method::GET, "/jobs?kind=backup", None).await;
    assert_eq!(jobs.as_array().unwrap().len(), 2);

    // A bucket that isn't there is said plainly.
    let (status, _) = call(
        &app,
        Method::PUT,
        "/admin/backups/remote",
        Some(remote(json!({ "bucket": "cellar" }))),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, e) = call(&app, Method::POST, "/admin/backups/remote/test", None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(
        e["error"]["message"]
            .as_str()
            .unwrap()
            .contains("NoSuchBucket"),
        "{e}"
    );
    let (_, overview) = call(&app, Method::GET, "/admin/backups", None).await;
    assert_eq!(
        overview["remote"]["last_name"],
        Value::Null,
        "another place starts clean"
    );

    // Turned off, backups stay here.
    let puts = store.lock().unwrap().puts;
    let (status, _) = call(
        &app,
        Method::PUT,
        "/admin/backups/remote",
        Some(remote(json!({ "enabled": false }))),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = call(&app, Method::POST, "/admin/backups", None).await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(store.lock().unwrap().puts, puts);

    // The secret key is a saved secret: with SECRET_KEY set it is stored
    // encrypted, and a key that can't read it stops the copy with a reason.
    use rollcall::secrets::{self, Key};
    secrets::scoped(Some(Key::raw(&[9; 32])), None, async {
        let (status, _) = call(
            &app,
            Method::PUT,
            "/admin/backups/remote",
            Some(remote(json!({ "secret_key": SECRET }))),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let stored: String = pool
            .scalar(rollcall::db::q(
                "SELECT backup_remote_secret_key FROM app_settings",
            ))
            .await
            .unwrap();
        assert!(stored.starts_with("enc:v1:"), "{stored}");
        let (status, tried) = call(&app, Method::POST, "/admin/backups/remote/test", None).await;
        assert_eq!(status, StatusCode::OK, "{tried}");
    })
    .await;
    secrets::scoped(Some(Key::raw(&[1; 32])), None, async {
        let (status, e) = call(&app, Method::POST, "/admin/backups/remote/test", None).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(
            e["error"]["message"]
                .as_str()
                .unwrap()
                .contains("SECRET_KEY"),
            "{e}"
        );
    })
    .await;

    // Only an admin sets any of this.
    let (member, member_id) = as_user(&pool, "member").await;
    call(
        &app,
        Method::PUT,
        &format!("/users/{member_id}"),
        Some(json!({ "role": "member" })),
    )
    .await;
    for (method, path) in [
        (Method::PUT, "/admin/backups/remote"),
        (Method::POST, "/admin/backups/remote/test"),
        (Method::PUT, "/admin/backups/password"),
        (Method::POST, "/admin/backups/x.zip/check"),
    ] {
        let (status, _) = call(&member, method.clone(), path, Some(json!({}))).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{method} {path}");
    }
    std::fs::remove_dir_all(dir).ok();
}

async fn restore_with_password(
    app: &Router,
    uri: &str,
    password: Option<&str>,
    body: Vec<u8>,
) -> (StatusCode, Value) {
    let mut req = Request::builder().method(Method::POST).uri(uri);
    if let Some(p) = password {
        req = req.header("x-backup-password", p);
    }
    let resp = app
        .clone()
        .oneshot(req.body(Body::from(body)).unwrap())
        .await
        .unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

/// With a backup password, the whole file is encrypted: it restores with
/// the password and not without, and a wrong one is told plainly.
#[tokio::test]
async fn backups_are_protected_with_a_password() {
    use rollcall::db::q;
    // With letters outside ASCII, a space and a percent sign.
    const PASSWORD: &str = "café au lait 100%";
    const ENCODED: &str = "caf%C3%A9%20au%20lait%20100%25";
    let pool = test_db().await;
    let mut st = state(pool.clone());
    let uploads = test_upload_dir();
    st.uploads = Arc::new(uploads.clone());
    let dir = test_upload_dir();
    st.backups = Arc::new(dir.clone());
    let app = signed_in(st).await;

    let (_, spool) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Signal Red", "#c81e1e", 1000.0)),
    )
    .await;
    let id = spool["id"].as_str().unwrap().to_string();
    // Photos are stored in a backup as they are, so this shows in a plain one.
    let marker: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR SEE-THIS-IN-THE-CLEAR";
    let (status, _) = upload(&app, &[("spool_id", &id)], Some(("a.png", marker))).await;
    assert_eq!(status, StatusCode::CREATED);
    let holds = |bytes: &[u8], what: &[u8]| bytes.windows(what.len()).any(|w| w == what);

    // Without a password a backup is a plain zip.
    let (_, plain) = call(&app, Method::POST, "/admin/backups", None).await;
    let plain_name = plain["name"].as_str().unwrap().to_string();
    assert!(plain_name.ends_with(".zip"));
    let plain_bytes = std::fs::read(dir.join(&plain_name)).unwrap();
    assert!(plain_bytes.starts_with(b"PK"));
    assert!(holds(&plain_bytes, b"SEE-THIS-IN-THE-CLEAR"));

    // A password has a least length, and is never given back.
    let (status, e) = call(
        &app,
        Method::PUT,
        "/admin/backups/password",
        Some(json!({ "password": "short" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{e}");
    let (status, saved) = call(
        &app,
        Method::PUT,
        "/admin/backups/password",
        Some(json!({ "password": PASSWORD })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["password_set"], true);
    assert!(!saved.to_string().contains("lait"));
    let (_, overview) = call(&app, Method::GET, "/admin/backups", None).await;
    assert_eq!(overview["settings"]["password_set"], true);
    assert!(!overview.to_string().contains("lait"));

    // Now a backup is encrypted, whole: no zip, nothing readable, and it
    // still passes its check, which reads it with the saved password.
    let (status, made) = call(&app, Method::POST, "/admin/backups", None).await;
    assert_eq!(status, StatusCode::CREATED, "{made}");
    let name = made["name"].as_str().unwrap().to_string();
    assert!(name.ends_with(".zip.enc"), "{name}");
    assert_eq!(made["encrypted"], true);
    assert_eq!(made["check"]["ok"], true, "{made}");
    let bytes = std::fs::read(dir.join(&name)).unwrap();
    assert!(bytes.starts_with(b"RCBKENC1"));
    assert!(!holds(&bytes, b"PK\x03\x04"));
    assert!(!holds(&bytes, b"SEE-THIS-IN-THE-CLEAR"));
    assert!(!holds(&bytes, b"rollcall.json"));
    let (_, overview) = call(&app, Method::GET, "/admin/backups", None).await;
    let listed = overview["backups"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["name"] == name.as_str())
        .unwrap();
    assert_eq!(
        (&listed["encrypted"], &listed["check"]["ok"]),
        (&json!(true), &json!(true))
    );
    let (status, headers, served) = get_bytes(&app, &format!("/admin/backups/{name}")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers["content-type"], "application/octet-stream");
    assert_eq!(served, bytes);

    // Something changes, then the backup is restored: from the list the
    // saved password opens it without asking.
    let before = snapshot(&app).await;
    call(&app, Method::DELETE, &format!("/spools/{id}"), None).await;
    let (status, restored) = call(
        &app,
        Method::POST,
        &format!("/admin/backups/{name}/restore"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{restored}");
    assert_eq!(restored["spools"], 1);
    assert_same(&before, &snapshot(&app).await);

    // With the password removed, new backups are plain again and the
    // protected one asks for its password.
    let (status, saved) = call(
        &app,
        Method::PUT,
        "/admin/backups/password",
        Some(json!({ "password": "" })),
    )
    .await;
    assert_eq!(
        (status, &saved["password_set"]),
        (StatusCode::OK, &json!(false))
    );
    let uri = format!("/admin/backups/{name}/restore");
    let (status, e) = restore_with_password(&app, &uri, None, Vec::new()).await;
    assert_eq!(status, StatusCode::CONFLICT, "{e}");
    assert_eq!(e["error"]["code"], "backup_password");
    assert_eq!(e["wrong"], false);
    let (status, e) =
        restore_with_password(&app, &uri, Some("not%20it%20at%20all"), Vec::new()).await;
    assert_eq!(status, StatusCode::CONFLICT, "{e}");
    assert_eq!(
        (&e["error"]["code"], &e["wrong"]),
        (&json!("backup_password"), &json!(true))
    );
    assert!(
        e["error"]["message"]
            .as_str()
            .unwrap()
            .contains("isn't this backup's password")
    );
    // The check asks the same way, before a job is started.
    let (status, e) = call(
        &app,
        Method::POST,
        &format!("/admin/backups/{name}/check"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{e}");
    assert_eq!(e["error"]["code"], "backup_password");
    let (status, job) = call(
        &app,
        Method::POST,
        &format!("/admin/backups/{name}/check"),
        Some(json!({ "password": PASSWORD })),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED, "{job}");
    let job = job_done(&app, &job).await;
    assert_eq!(job["result"]["ok"], true, "{job}");
    // Nothing was changed by the refused restores.
    assert_same(&before, &snapshot(&app).await);

    // Uploaded from a computer, with its password: it restores, and the
    // server protects its backups with that password from then on.
    call(&app, Method::DELETE, &format!("/spools/{id}"), None).await;
    let (status, e) = restore_with_password(&app, "/admin/restore", None, bytes.clone()).await;
    assert_eq!(status, StatusCode::CONFLICT, "{e}");
    let (status, restored) =
        restore_with_password(&app, "/admin/restore", Some(ENCODED), bytes.clone()).await;
    assert_eq!(status, StatusCode::OK, "{restored}");
    assert_same(&before, &snapshot(&app).await);
    let (_, overview) = call(&app, Method::GET, "/admin/backups", None).await;
    assert_eq!(overview["settings"]["password_set"], true);
    let (_, again) = call(&app, Method::POST, "/admin/backups", None).await;
    assert!(
        again["name"].as_str().unwrap().ends_with(".zip.enc"),
        "{again}"
    );

    // Restoring the backup from before there was a password doesn't turn
    // protection off: the server keeps the password it had.
    let (status, restored) = call(
        &app,
        Method::POST,
        &format!("/admin/backups/{plain_name}/restore"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{restored}");
    let (_, overview) = call(&app, Method::GET, "/admin/backups", None).await;
    assert_eq!(overview["settings"]["password_set"], true);
    let (_, again) = call(&app, Method::POST, "/admin/backups", None).await;
    assert!(
        again["name"].as_str().unwrap().ends_with(".zip.enc"),
        "{again}"
    );

    // A protected file that was cut short or changed is refused as damaged.
    let (status, e) = restore_with_password(
        &app,
        "/admin/restore",
        Some(ENCODED),
        bytes[..bytes.len() - 100].to_vec(),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{e}");
    let mut flipped = bytes.clone();
    let middle = flipped.len() / 2;
    flipped[middle] ^= 0x40;
    let (status, e) = restore_with_password(&app, "/admin/restore", Some(ENCODED), flipped).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{e}");
    assert!(
        e["error"]["message"].as_str().unwrap().contains("damaged"),
        "{e}"
    );
    assert_same(&before, &snapshot(&app).await);

    // The password is a saved secret. With SECRET_KEY it is stored
    // encrypted, and with a key that can't read it no backup is written
    // at all, rather than one without protection.
    use rollcall::secrets::{self, Key};
    secrets::scoped(Some(Key::raw(&[5; 32])), None, async {
        call(
            &app,
            Method::PUT,
            "/admin/backups/password",
            Some(json!({ "password": PASSWORD })),
        )
        .await;
        let stored: String = pool
            .scalar(q("SELECT backup_password FROM app_settings"))
            .await
            .unwrap();
        assert!(stored.starts_with("enc:v1:"), "{stored}");
    })
    .await;
    let count = || rollcall::backup::list(&dir);
    let had = count().await.unwrap().len();
    let other_key = secrets::scoped(Some(Key::raw(&[6; 32])), None, async {
        rollcall::backup::run_now(&pool, &uploads, &dir).await
    })
    .await;
    let why = format!("{:#}", other_key.unwrap_err());
    assert!(why.contains("backup password can't be read"), "{why}");
    assert_eq!(count().await.unwrap().len(), had);

    std::fs::remove_dir_all(uploads).ok();
    std::fs::remove_dir_all(dir).ok();
}
