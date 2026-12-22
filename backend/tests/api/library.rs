//! The model library: uploads, scanning, files and their prints.

use super::*;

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
    // A designer's name past A to Z is found as the list gives it.
    let (status, _) = call(
        &app,
        Method::PUT,
        &format!("/models/{vase_id}"),
        Some(json!({ "name": "Vase set", "designer": "Élodie" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, found) = call(&app, Method::GET, "/models?designer=%C3%89lodie", None).await;
    assert_eq!(names(&found), ["Vase set"]);
    let (_, found) = call(&app, Method::GET, "/models?q=%C3%A9LODIE", None).await;
    assert_eq!(names(&found), ["Vase set"]);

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

    // A folder that's renamed or moved, and a file renamed in it, keep
    // the model: its id, what you set on it, and its files' ids.
    let (status, _) = call(
        &app,
        Method::PUT,
        &format!("/models/{rocket_id}"),
        Some(json!({ "name": "Rocket", "tags": ["space"] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let file_ids = |m: &Value| {
        let mut ids: Vec<(String, String)> = m["files"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| {
                (
                    f["original_name"].as_str().unwrap().to_string(),
                    f["id"].as_str().unwrap().to_string(),
                )
            })
            .collect();
        ids.sort();
        ids
    };
    let (_, before) = call(&app, Method::GET, &format!("/models/{rocket_id}"), None).await;
    std::fs::create_dir_all(library.join("Designers")).unwrap();
    std::fs::rename(
        library.join("Designer/Rocket"),
        library.join("Designers/Rocket v2"),
    )
    .unwrap();
    std::fs::rename(
        library.join("Designers/Rocket v2/STL/nose.stl"),
        library.join("Designers/Rocket v2/STL/nose cone.stl"),
    )
    .unwrap();
    std::fs::rename(library.join("Loose.stl"), library.join("Loose bracket.stl")).unwrap();
    let r = scan_library(&app).await;
    assert_eq!(r["models_added"], 0, "{r}");
    assert_eq!(r["files_added"], 0, "{r}");
    assert_eq!(r["files_removed"], 0, "{r}");
    assert_eq!(r["files_moved"], 5, "{r}");
    let (status, after) = call(&app, Method::GET, &format!("/models/{rocket_id}"), None).await;
    assert_eq!(status, StatusCode::OK, "the same model, not a new one");
    assert_eq!(after["library_path"], "Designers/Rocket v2");
    assert_eq!(after["name"], "Rocket", "the name stays");
    assert_eq!(after["tags"], json!(["space"]));
    let moved: Vec<String> = file_ids(&after).into_iter().map(|(_, id)| id).collect();
    let mut was: Vec<String> = file_ids(&before).into_iter().map(|(_, id)| id).collect();
    was.sort();
    let mut moved_sorted = moved.clone();
    moved_sorted.sort();
    assert_eq!(moved_sorted, was, "the same files");
    assert!(
        file_ids(&after).iter().any(|(n, _)| n == "nose cone.stl"),
        "{after}"
    );
    let (_, loose) = call(&app, Method::GET, "/models?q=loose", None).await;
    assert_eq!(loose.as_array().unwrap().len(), 1, "{loose}");
    assert_eq!(loose[0]["library_path"], "Loose bracket.stl");
    assert_eq!(loose[0]["name"], "Loose");
    let r = scan_library(&app).await;
    assert_eq!(r["files_moved"], 0, "nothing more to do: {r}");

    // Deleting a scanned model leaves the folder alone.
    let (status, _) = call(&app, Method::DELETE, &format!("/models/{rocket_id}"), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert!(library.join("Designers/Rocket v2/STL/fins.stl").exists());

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

/// A print of a model whose 3MF has one sliced plate gets that plate's
/// count of objects, as a suggestion for its pieces.
#[tokio::test]
async fn a_print_of_a_one_plate_model_gets_its_objects() {
    let pool = test_db().await;
    let mut st = state(pool.clone());
    let uploads = test_upload_dir();
    st.uploads = Arc::new(uploads.clone());
    let app = signed_in(st).await;
    let gcode = orca_gcode(&[("Bambu PLA Basic", "14")]);
    let info = br#"<config><plate><metadata key="index" value="1"/>
        <object identify_id="1" name="Earring" skipped="false" />
        <object identify_id="2" name="Earring" skipped="false" />
        <object identify_id="3" name="Earring" skipped="false" />
        <object identify_id="4" name="Earring" skipped="false" />
        </plate></config>"#;
    let threemf = zip_of(&[
        ("3D/3dmodel.model", b"<model/>"),
        ("Metadata/plate_1.gcode", gcode.as_bytes()),
        ("Metadata/slice_info.config", info),
    ]);
    let (status, m) = post_files(&app, "/models", &[], &[("Earrings.gcode.3mf", &threemf)]).await;
    assert_eq!(status, StatusCode::CREATED, "{m}");
    assert_eq!(m["files"][0]["plates"][0]["objects"], 4, "{m}");
    let (status, p) = post_gcode(&app, "Earrings_plate_1.gcode", &gcode).await;
    assert_eq!(status, StatusCode::CREATED, "{p}");
    assert_eq!(p["model_name"], "Earrings");
    assert_eq!(p["objects"], 4, "{p}");
    assert_eq!(p["pieces"], Value::Null, "only a suggestion");
    std::fs::remove_dir_all(uploads).ok();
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
        ("Metadata/plate_2.png", PNG),
        ("Metadata/plate_2_small.png", PNG),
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

    // Each plate says whether the 3MF has a picture of it, and serves it.
    assert_eq!(plates[0]["picture"], false);
    assert_eq!(plates[1]["picture"], true);
    let file_id = m["files"][0]["id"].as_str().unwrap();
    let (status, headers, bytes) =
        get_bytes(&app, &format!("/model-files/{file_id}/plates/2/picture")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers[header::CONTENT_TYPE], "image/png");
    assert_eq!(bytes, PNG);
    let (status, _, _) = get_bytes(&app, &format!("/model-files/{file_id}/plates/1/picture")).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _, _) =
        get_bytes(&anon, &format!("/model-files/{file_id}/plates/2/picture")).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (_, plain) = post_files(&app, "/models", &[], &[("Other.stl", b"solid o")]).await;
    assert_eq!(plain["files"][0]["plates"], json!([]));

    // A project saved without slicing says which filaments, with no grams.
    let project = zip_of(&[
        ("3D/3dmodel.model", b"<model/>"),
        (
            "Metadata/project_settings.config",
            br##"{"filament_type": ["PLA", "PETG"], "filament_colour": ["#FF0000", "#FFFFFF"],
                 "printer_model": "Bambu Lab A1", "nozzle_diameter": ["0.4"],
                 "layer_height": "0.16", "curr_bed_type": "Textured PEI Plate"}"##,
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

    // What each 3MF was set up to print on, and the filters on it.
    let lid = &unsliced["files"][0];
    assert_eq!(lid["print_printer"], "Bambu Lab A1");
    assert_eq!(lid["print_nozzle_mm"], "0.4");
    assert_eq!(lid["print_layer_mm"], "0.16");
    assert_eq!(lid["print_bed_type"], "Textured PEI Plate");
    assert_eq!(m["files"][0]["print_printer"], Value::Null);
    assert_eq!(plain["files"][0]["print_printer"], Value::Null);
    let names = |v: &Value| -> Vec<String> {
        v.as_array()
            .unwrap()
            .iter()
            .map(|m| m["name"].as_str().unwrap().to_string())
            .collect()
    };
    let (status, by_printer) =
        call(&app, Method::GET, "/models?printer=bambu%20lab%20a1", None).await;
    assert_eq!(status, StatusCode::OK, "{by_printer}");
    assert_eq!(names(&by_printer), ["Lid"]);
    let (_, by_nozzle) = call(&app, Method::GET, "/models?nozzle=0.4", None).await;
    assert_eq!(names(&by_nozzle), ["Lid"]);
    let (_, none) = call(&app, Method::GET, "/models?nozzle=0.6", None).await;
    assert_eq!(names(&none), Vec::<String>::new());
    let (_, facets) = call(&app, Method::GET, "/models/facets", None).await;
    assert_eq!(
        facets["printers"],
        json!([{"name": "Bambu Lab A1", "count": 1}])
    );
    assert_eq!(facets["nozzles"], json!([{"name": "0.4", "count": 1}]));

    // A print named for the model is linked to it.
    let (status, p) = post_gcode(&app, "Benchy_plate_1.gcode", &gcode).await;
    assert_eq!(status, StatusCode::CREATED, "{p}");
    assert_eq!(p["model_id"], model_id.as_str());
    assert_eq!(p["model_name"], "Benchy");
    // Two plates: no telling which it printed, so no objects.
    assert_eq!(p["objects"], Value::Null);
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

#[tokio::test]
async fn model_sizes_and_printer_build_volumes() {
    let pool = test_db().await;
    let mut st = state(pool.clone());
    let uploads = test_upload_dir();
    st.uploads = Arc::new(uploads.clone());
    let app = signed_in(st).await;

    // One triangle 120 wide, 80 deep and 45 tall, as a binary STL.
    let mut stl = vec![0u8; 80];
    stl.extend(1u32.to_le_bytes());
    stl.extend([0u8; 12]);
    for v in [[0f32, 0.0, 0.0], [120.0, 80.0, 0.0], [10.0, 10.0, 45.0]] {
        for c in v {
            stl.extend(c.to_le_bytes());
        }
    }
    stl.extend([0u8; 2]);
    let (status, m) = post_files(&app, "/models", &[], &[("Box.stl", &stl)]).await;
    assert_eq!(status, StatusCode::CREATED, "{m}");
    let f = &m["files"][0];
    assert_eq!(
        (&f["size_x_mm"], &f["size_y_mm"], &f["size_z_mm"]),
        (&json!(120.0), &json!(80.0), &json!(45.0))
    );
    // A file that isn't a mesh has no size.
    let (_, step) = post_files(&app, "/models", &[], &[("Part.step", b"ISO-10303-21;")]).await;
    assert_eq!(step["files"][0]["size_x_mm"], Value::Null);

    // A printer's build volume: all three, or none.
    let (status, p) = call(
        &app,
        Method::POST,
        "/printers",
        Some(json!({ "name": "A1 mini", "build_x_mm": 180, "build_y_mm": 180, "build_z_mm": 180 })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{p}");
    assert_eq!(
        (&p["build_x_mm"], &p["build_z_mm"]),
        (&json!(180), &json!(180))
    );
    let id = p["id"].as_str().unwrap();
    let (status, _) = call(
        &app,
        Method::PUT,
        &format!("/printers/{id}"),
        Some(json!({ "name": "A1 mini", "build_x_mm": 180 })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = call(
        &app,
        Method::PUT,
        &format!("/printers/{id}"),
        Some(json!({ "name": "A1 mini", "build_x_mm": 0, "build_y_mm": 180, "build_z_mm": 180 })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, p) = call(
        &app,
        Method::PUT,
        &format!("/printers/{id}"),
        Some(json!({ "name": "A1 mini" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{p}");
    assert_eq!(p["build_x_mm"], Value::Null);

    std::fs::remove_dir_all(uploads).ok();
}
