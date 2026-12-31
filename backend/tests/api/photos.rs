//! Photos and the room uploads may take.

use super::*;

#[tokio::test]
async fn photos() {
    let pool = test_db().await;
    let dir = test_upload_dir();
    let connectors = rollcall::connectors::Tunnels::new();
    let app = signed_in(AppState {
        pool: pool.clone(),
        scraper: Arc::new(test_scraper()),
        uploads: Arc::new(dir.clone()),
        backups: Arc::new(test_upload_dir()),
        library: Arc::new(test_upload_dir().join("library")),
        catalog: test_catalog(),
        events: Default::default(),
        printers: rollcall::connect::Connections::new(
            pool.clone(),
            Default::default(),
            connectors.clone(),
        ),
        notify: rollcall::notify::Notifier::new(pool.clone(), Some("http://rollcall.test".into())),
        logging: rollcall::logging::Logging::detached(Default::default()),
        setup_code: None,
        rates: rollcall::repo::rates::Fetcher::new("http://127.0.0.1:9/no-rates-in-tests"),
        discovery: Arc::new(rollcall::discover::Discovery::fixed(Default::default())),
        connectors,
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

#[tokio::test]
async fn photos_of_a_print() {
    let pool = test_db().await;
    let dir = test_upload_dir();
    let mut st = state(pool.clone());
    st.uploads = Arc::new(dir.clone());
    let app = signed_in(st.clone()).await;
    let files = || std::fs::read_dir(&dir).unwrap().count();

    let (_, spool) = call(
        &app,
        Method::POST,
        "/spools",
        Some(new_spool("Red", "#ff0000", 900.0)),
    )
    .await;
    let spool_id = spool["id"].as_str().unwrap().to_string();
    let (status, print) = call(
        &app,
        Method::POST,
        "/prints/by-hand",
        Some(json!({ "name": "Benchy", "filaments": [{ "spool_id": spool_id, "grams": 12 }] })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{print}");
    assert_eq!(print["photo_count"], 0);
    let print_id = print["id"].as_str().unwrap().to_string();

    // A photo of how it came out.
    let (status, photo) = upload(
        &app,
        &[
            ("print_id", &print_id),
            ("caption", "Stringing on the mast"),
        ],
        Some(("benchy.png", PNG)),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{photo}");
    assert_eq!(photo["print_id"], print_id.as_str());
    assert_eq!(photo["spool_id"], Value::Null);
    let (status, list) = call(
        &app,
        Method::GET,
        &format!("/photos?print_id={print_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{list}");
    assert_eq!(list.as_array().unwrap().len(), 1);
    assert_eq!(list[0]["caption"], "Stringing on the mast");
    let (_, again) = call(&app, Method::GET, &format!("/prints/{print_id}"), None).await;
    assert_eq!(again["photo_count"], 1);
    // It counts toward the account's storage, like any other photo.
    let (_, usage) = call(&app, Method::GET, "/storage", None).await;
    assert_eq!(usage["used_bytes"], PNG.len(), "{usage}");
    // Still one owner only.
    let (status, _) = upload(
        &app,
        &[("print_id", &print_id), ("spool_id", &spool_id)],
        Some(("both.png", PNG)),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // Someone else's print: not found, for its photos too.
    let (other, _) = as_user_in(st, "other").await;
    let (status, _) = call(
        &other,
        Method::GET,
        &format!("/photos?print_id={print_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = upload(&other, &[("print_id", &print_id)], Some(("x.png", PNG))).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Deleting the print takes its photos and their files with it.
    assert_eq!(files(), 1);
    let (status, _) = call(&app, Method::DELETE, &format!("/prints/{print_id}"), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(files(), 0);
    let photo_id = photo["id"].as_str().unwrap();
    let (status, _) = call(&app, Method::GET, &format!("/photos/{photo_id}"), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    std::fs::remove_dir_all(dir).ok();
}

/// The picture of a printer or dryer, as `GET /api/printers` or `/api/dryers`
/// gives it.
async fn photo_url_of(app: &Router, list: &str, id: &str) -> Value {
    let (status, all) = call(app, Method::GET, list, None).await;
    assert_eq!(status, StatusCode::OK, "{all}");
    all.as_array()
        .unwrap()
        .iter()
        .find(|m| m["id"] == id)
        .unwrap_or_else(|| panic!("{id} not in {list}"))["photo_url"]
        .clone()
}

/// A printer or dryer has at most one picture: a new one replaces the old,
/// row and file; removing it brings `photo_url` back to null; deleting the
/// machine deletes its picture. Someone else can't add one.
async fn one_picture(app: &Router, other: &Router, dir: &std::path::Path, kind: &str, list: &str) {
    let files = || std::fs::read_dir(dir).unwrap().count();
    let jpg: &[u8] = b"\xFF\xD8\xFF\xE0\0\x10JFIF fake jpeg body";
    let field = format!("{kind}_id");
    let body = if kind == "printer" {
        json!({ "name": "Bambu Lab X1C" })
    } else {
        json!({ "name": "Sunlu S4", "slots": 4 })
    };
    let (status, machine) = call(app, Method::POST, list, Some(body)).await;
    assert_eq!(status, StatusCode::CREATED, "{machine}");
    let id = machine["id"].as_str().unwrap().to_string();
    assert_eq!(machine["photo_url"], Value::Null, "{machine}");
    assert_eq!(photo_url_of(app, list, &id).await, Value::Null);

    let (status, first) = upload(app, &[(&field, &id)], Some(("a.png", PNG))).await;
    assert_eq!(status, StatusCode::CREATED, "{first}");
    assert_eq!(first[&field], id.as_str());
    assert_eq!(files(), 1);
    let (status, second) = upload(app, &[(&field, &id)], Some(("b.jpg", jpg))).await;
    assert_eq!(status, StatusCode::CREATED, "{second}");
    assert_eq!(files(), 1, "the new picture replaces the old file");
    // It counts toward the account's storage, like any other photo.
    let (_, usage) = call(app, Method::GET, "/storage", None).await;
    assert_eq!(usage["used_bytes"], jpg.len(), "{usage}");
    let (_, photos) = call(app, Method::GET, &format!("/photos?{field}={id}"), None).await;
    assert_eq!(photos.as_array().unwrap().len(), 1, "{photos}");
    assert_eq!(photos[0]["id"], second["id"]);
    let second_id = second["id"].as_str().unwrap();
    assert_eq!(
        photo_url_of(app, list, &id).await,
        format!("/api/photos/{second_id}/file")
    );
    let first_id = first["id"].as_str().unwrap();
    let (status, _) = call(app, Method::GET, &format!("/photos/{first_id}"), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Someone else's printer or dryer: not found.
    let (status, _) = upload(other, &[(&field, &id)], Some(("x.png", PNG))).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = call(other, Method::GET, &format!("/photos?{field}={id}"), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(files(), 1);

    // Remove brings the drawing back.
    let (status, _) = call(app, Method::DELETE, &format!("/photos/{second_id}"), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(photo_url_of(app, list, &id).await, Value::Null);
    assert_eq!(files(), 0);

    // Deleting the printer or dryer deletes its picture and file.
    let (status, third) = upload(app, &[(&field, &id)], Some(("c.png", PNG))).await;
    assert_eq!(status, StatusCode::CREATED, "{third}");
    assert_eq!(files(), 1);
    let (status, _) = call(app, Method::DELETE, &format!("{list}/{id}"), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(files(), 0);
    let third_id = third["id"].as_str().unwrap();
    let (status, _) = call(app, Method::GET, &format!("/photos/{third_id}"), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn pictures_of_printers_and_dryers() {
    let pool = test_db().await;
    let dir = test_upload_dir();
    let mut st = state(pool.clone());
    st.uploads = Arc::new(dir.clone());
    let app = signed_in(st.clone()).await;
    let (other, _) = as_user_in(st, "other").await;

    one_picture(&app, &other, &dir, "printer", "/printers").await;
    one_picture(&app, &other, &dir, "dryer", "/dryers").await;

    // Still one owner only.
    let (_, printer) = call(
        &app,
        Method::POST,
        "/printers",
        Some(json!({ "name": "P1S" })),
    )
    .await;
    let (_, dryer) = call(
        &app,
        Method::POST,
        "/dryers",
        Some(json!({ "name": "S2", "slots": 1 })),
    )
    .await;
    let (status, _) = upload(
        &app,
        &[
            ("printer_id", printer["id"].as_str().unwrap()),
            ("dryer_id", dryer["id"].as_str().unwrap()),
        ],
        Some(("both.png", PNG)),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);

    // Two pictures at once still leave one.
    let printer_id = printer["id"].as_str().unwrap();
    let field = [("printer_id", printer_id)];
    let (a, b) = tokio::join!(
        upload(&app, &field, Some(("a.png", PNG))),
        upload(&app, &field, Some(("b.png", PNG))),
    );
    assert_eq!(a.0, StatusCode::CREATED, "{}", a.1);
    assert_eq!(b.0, StatusCode::CREATED, "{}", b.1);
    let (_, list) = call(
        &app,
        Method::GET,
        &format!("/photos?printer_id={printer_id}"),
        None,
    )
    .await;
    assert_eq!(list.as_array().unwrap().len(), 1, "{list}");
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
    std::fs::remove_dir_all(dir).ok();
}

#[tokio::test]
async fn deleting_a_printer_or_dryer_while_its_picture_changes_leaves_no_file() {
    let pool = test_db().await;
    let dir = test_upload_dir();
    let mut st = state(pool.clone());
    st.uploads = Arc::new(dir.clone());
    let app = signed_in(st).await;
    for (kind, list, body) in [
        ("printer", "/printers", json!({ "name": "P1S" })),
        ("dryer", "/dryers", json!({ "name": "S2", "slots": 1 })),
    ] {
        // Each round races a new picture against the delete; whichever
        // goes first, no picture file may be left behind.
        for _ in 0..15 {
            let (_, machine) = call(&app, Method::POST, list, Some(body.clone())).await;
            let id = machine["id"].as_str().unwrap();
            let field = [(format!("{kind}_id"), id.to_string())];
            let field: Vec<(&str, &str)> = field
                .iter()
                .map(|(k, v)| (k.as_str(), v.as_str()))
                .collect();
            let (first, _) = upload(&app, &field, Some(("a.png", PNG))).await;
            assert_eq!(first, StatusCode::CREATED);
            let path = format!("{list}/{id}");
            let (_, (gone, _)) = tokio::join!(
                upload(&app, &field, Some(("b.png", PNG))),
                call(&app, Method::DELETE, &path, None),
            );
            assert_eq!(gone, StatusCode::NO_CONTENT);
            assert_eq!(
                std::fs::read_dir(&dir).unwrap().count(),
                0,
                "a {kind} picture outlived its {kind}"
            );
        }
    }
    std::fs::remove_dir_all(dir).ok();
}

/// A shop for `POST /api/photos/from-url` to fetch from, on this machine.
async fn fake_shop() -> String {
    use axum::{
        response::{IntoResponse, Redirect},
        routing::get,
    };
    let jpg: &[u8] = b"\xFF\xD8\xFF\xE0\0\x10JFIF fake jpeg body";
    let page = |head: &'static str| {
        move || async move {
            (
                [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
                format!("<html><head>{head}<title>X1C</title></head><body>X1C</body></html>"),
            )
        }
    };
    let too_big = {
        let mut b = PNG.to_vec();
        b.resize(20 * 1024 * 1024 + 1, 0);
        b
    };
    let app = Router::new()
        .route("/x.png", get(|| async { ([(header::CONTENT_TYPE, "image/png")], PNG) }))
        .route(
            "/img/p.jpg",
            get(move || async move { ([(header::CONTENT_TYPE, "image/jpeg")], jpg) }),
        )
        .route(
            "/shop/x1c",
            get(page(r#"<meta property="og:image" content="/img/p.jpg">"#)),
        )
        .route("/moved", get(|| async { Redirect::temporary("/shop/x1c") }))
        .route("/plain", get(page("")))
        .route(
            "/broken-image",
            get(page(r#"<meta property="og:image" content="/text.png">"#)),
        )
        .route(
            "/text.png",
            get(|| async { ([(header::CONTENT_TYPE, "text/plain")], PNG) }),
        )
        // Some CDNs say nothing about what a picture is: the bytes decide.
        .route(
            "/octet.png",
            get(|| async { ([(header::CONTENT_TYPE, "application/octet-stream")], PNG) }),
        )
        .route(
            "/octet.bin",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "binary/octet-stream")],
                    &b"%PDF-1.7 not a picture"[..],
                )
            }),
        )
        .route(
            "/cdn-page",
            get(page(r#"<meta property="og:image" content="/octet.png">"#)),
        )
        .route(
            "/x.svg",
            get(|| async { ([(header::CONTENT_TYPE, "image/svg+xml")], "<svg/>") }),
        )
        .route(
            "/big.png",
            get(move || {
                let b = too_big.clone();
                async move { ([(header::CONTENT_TYPE, "image/png")], b) }
            }),
        )
        .route(
            "/blocked",
            get(|| async {
                (
                    StatusCode::FORBIDDEN,
                    [(header::CONTENT_TYPE, "text/html")],
                    "<title>Access Denied</title>",
                )
                    .into_response()
            }),
        )
        .route(
            "/captcha",
            get(page(
                r#"<meta property="og:image" content="/img/p.jpg"><script src="/cdn-cgi/challenge-platform/x.js"></script>"#,
            )),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    format!("http://{addr}")
}

/// A picture for a printer or dryer from a link: an image, or a product
/// page's own picture. Anything else is refused and the old picture stays.
#[tokio::test]
async fn picture_from_a_link() {
    let pool = test_db().await;
    let dir = test_upload_dir();
    let mut st = state(pool.clone());
    st.uploads = Arc::new(dir.clone());
    // The shop is on this machine: the test lets the fetcher reach it.
    st.scraper = Arc::new(
        ScraperService::new(
            &ScraperConfig {
                allow_private_hosts: true,
                ..Default::default()
            },
            None,
            Arc::new(NoText),
        )
        .unwrap(),
    );
    let app = signed_in(st.clone()).await;
    let (other, _) = as_user_in(st.clone(), "other").await;
    let shop = fake_shop().await;
    let files = || std::fs::read_dir(&dir).unwrap().count();
    let from = |app: &Router, body: Value| {
        let app = app.clone();
        async move { call(&app, Method::POST, "/photos/from-url", Some(body)).await }
    };

    let (_, printer) = call(
        &app,
        Method::POST,
        "/printers",
        Some(json!({ "name": "Bambu Lab X1C" })),
    )
    .await;
    let printer_id = printer["id"].as_str().unwrap().to_string();
    let (_, dryer) = call(
        &app,
        Method::POST,
        "/dryers",
        Some(json!({ "name": "Sunlu S4", "slots": 4 })),
    )
    .await;
    let dryer_id = dryer["id"].as_str().unwrap().to_string();

    // A link to an image: stored as it is.
    let (status, direct) = from(
        &app,
        json!({ "url": format!("{shop}/x.png"), "printer_id": printer_id }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{direct}");
    assert_eq!(direct["printer_id"], printer_id.as_str());
    assert_eq!(direct["content_type"], "image/png");
    assert_eq!(direct["size_bytes"], PNG.len());
    assert_eq!(direct["original_name"], "x.png");
    assert_eq!(files(), 1);

    // An untyped picture is one if its bytes are, directly or from a page.
    for path in ["/octet.png", "/cdn-page"] {
        let (status, octet) = from(
            &app,
            json!({ "url": format!("{shop}{path}"), "printer_id": printer_id }),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{path}: {octet}");
        assert_eq!(octet["content_type"], "image/png", "{path}");
        assert_eq!(octet["original_name"], "octet.png", "{path}");
        assert_eq!(files(), 1);
    }

    // A product page (after a redirect): its og:image, resolved against
    // the page's final address, replaces the picture.
    let (status, paged) = from(
        &app,
        json!({ "url": format!("{shop}/moved"), "printer_id": printer_id }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{paged}");
    assert_eq!(paged["content_type"], "image/jpeg");
    assert_eq!(paged["original_name"], "p.jpg");
    assert_eq!(files(), 1);
    let paged_id = paged["id"].as_str().unwrap();
    let kept = format!("/api/photos/{paged_id}/file");
    assert_eq!(photo_url_of(&app, "/printers", &printer_id).await, kept);

    // A dryer takes one the same way.
    let (status, dried) = from(
        &app,
        json!({ "url": format!("{shop}/shop/x1c"), "dryer_id": dryer_id }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{dried}");
    assert_eq!(dried["dryer_id"], dryer_id.as_str());
    assert_eq!(files(), 2);

    // Refused, with a plain message, and the old picture stays.
    for (path, says) in [
        ("/plain", "no picture"),
        ("/text.png", "isn't a picture"),
        ("/broken-image", "isn't a picture"),
        ("/x.svg", "JPEG, PNG, WebP, GIF or AVIF"),
        ("/octet.bin", "isn't a picture"),
        ("/big.png", "20 MB"),
        ("/blocked", "blocked"),
        ("/captcha", "blocked"),
    ] {
        let (status, body) = from(
            &app,
            json!({ "url": format!("{shop}{path}"), "printer_id": printer_id }),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{path}: {body}");
        let message = body["error"]["message"].as_str().unwrap_or_default();
        assert!(message.contains(says), "{path}: {body}");
        assert_eq!(
            photo_url_of(&app, "/printers", &printer_id).await,
            kept,
            "{path}"
        );
        assert_eq!(files(), 2, "{path}");
    }
    // Each says what went wrong in words, not the network library's.
    for (url, says) in [
        ("ftp://example.com/x.png", "start with http:// or https://"),
        ("not a link", "start with http:// or https://"),
        ("http://127.0.0.1:9/x.png", "Couldn't reach"),
    ] {
        let (status, body) = from(&app, json!({ "url": url, "printer_id": printer_id })).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{url}: {body}");
        let message = body["error"]["message"].as_str().unwrap_or_default();
        assert!(message.contains(says), "{url}: {body}");
        assert!(
            !message.contains("error sending") && !message.contains("os error"),
            "{url}: {body}"
        );
    }

    // Exactly one printer_id or dryer_id, and it must be yours.
    let (status, _) = from(&app, json!({ "url": format!("{shop}/x.png") })).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = from(
        &app,
        json!({ "url": format!("{shop}/x.png"), "printer_id": printer_id, "dryer_id": dryer_id }),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = from(
        &other,
        json!({ "url": format!("{shop}/x.png"), "printer_id": printer_id }),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(photo_url_of(&app, "/printers", &printer_id).await, kept);
    assert_eq!(files(), 2);

    // With private hosts off (the default), this machine is out of reach.
    let mut st = state(pool.clone());
    st.uploads = Arc::new(dir.clone());
    let (closed, _) = as_user_in(st, "closed").await;
    let (_, theirs) = call(
        &closed,
        Method::POST,
        "/printers",
        Some(json!({ "name": "A1" })),
    )
    .await;
    let (status, body) = from(
        &closed,
        json!({ "url": format!("{shop}/x.png"), "printer_id": theirs["id"] }),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert!(
        body["error"]["message"]
            .as_str()
            .is_some_and(|m| m.contains("your own network")),
        "{body}"
    );
    let (status, body) = from(
        &closed,
        json!({ "url": "https://no-such-host.invalid/x.png", "printer_id": theirs["id"] }),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    let message = body["error"]["message"].as_str().unwrap_or_default();
    assert!(
        message.contains("Couldn't find no-such-host.invalid"),
        "{body}"
    );
    assert!(!message.contains("os error"), "{body}");
    assert_eq!(files(), 2);
    std::fs::remove_dir_all(dir).ok();
}
