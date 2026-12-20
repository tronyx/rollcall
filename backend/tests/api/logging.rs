//! Settings › Logging: the level, how often a new log file starts, how many
//! are kept, and downloading them.

use super::*;
use rollcall::logging::{LogEnv, LogLevel, LogRotation, Logging};

/// The API as an admin and as a member, sharing a state whose log settings
/// come from `env`.
async fn admin_and_member(env: LogEnv) -> (Router, Router) {
    let pool = test_db().await;
    let mut st = state(pool);
    st.logging = Logging::detached(env);
    let (admin, _) = as_user_in(st.clone(), "ada").await;
    let (member, _) = as_user_in(st, "max").await;
    (admin, member)
}

#[tokio::test]
async fn only_admins_see_or_change_logging() {
    let (_, member) = admin_and_member(LogEnv::default()).await;
    for (method, uri, body) in [
        (Method::GET, "/admin/logging", None),
        (
            Method::PUT,
            "/admin/logging",
            Some(json!({ "level": "debug" })),
        ),
        (Method::GET, "/admin/logs.zip", None),
    ] {
        let (status, _) = call(&member, method.clone(), uri, body).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{method} {uri}");
    }
}

#[tokio::test]
async fn defaults_come_from_the_environment() {
    let (admin, _) = admin_and_member(LogEnv {
        level: LogLevel::Debug,
        rotation: LogRotation::Weekly,
        keep: 30,
        ..LogEnv::default()
    })
    .await;
    let (status, body) = call(&admin, Method::GET, "/admin/logging", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["level"], "debug");
    assert_eq!(body["default_level"], "debug");
    assert_eq!(body["level_until"], Value::Null);
    assert_eq!(body["rust_log"], false);
    assert_eq!(body["rotation"], Value::Null);
    assert_eq!(body["default_rotation"], "weekly");
    assert_eq!(body["keep"], Value::Null);
    assert_eq!(body["default_keep"], 30);
    assert_eq!(body["dir"], Value::Null);
}

#[tokio::test]
async fn a_level_set_here_lasts_a_day() {
    let (admin, _) = admin_and_member(LogEnv::default()).await;
    let before = chrono::Utc::now();
    let (status, body) = call(
        &admin,
        Method::PUT,
        "/admin/logging",
        Some(json!({ "level": "verbose" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["level"], "verbose");
    assert_eq!(body["default_level"], "normal");
    let until: chrono::DateTime<chrono::Utc> =
        body["level_until"].as_str().unwrap().parse().unwrap();
    let day = chrono::Duration::hours(24);
    assert!(
        until >= before + day && until <= chrono::Utc::now() + day,
        "{until}"
    );

    // Going back to the default level ends it.
    let (_, body) = call(
        &admin,
        Method::PUT,
        "/admin/logging",
        Some(json!({ "level": "normal" })),
    )
    .await;
    assert_eq!(body["level"], "normal");
    assert_eq!(body["level_until"], Value::Null);
}

#[tokio::test]
async fn rust_log_fixes_the_level() {
    let (admin, _) = admin_and_member(LogEnv {
        rust_log: Some("rollcall=trace".into()),
        ..LogEnv::default()
    })
    .await;
    let (_, body) = call(&admin, Method::GET, "/admin/logging", None).await;
    assert_eq!(body["rust_log"], true);
    let (status, body) = call(
        &admin,
        Method::PUT,
        "/admin/logging",
        Some(json!({ "level": "debug" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    // The files can still be changed.
    let (status, body) = call(
        &admin,
        Method::PUT,
        "/admin/logging",
        Some(json!({ "keep": 3 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["keep"], 3);
}

#[tokio::test]
async fn new_file_and_keep_are_saved_and_cleared() {
    let pool = test_db().await;
    let mut st = state(pool.clone());
    st.logging = Logging::detached(LogEnv::default());
    let (admin, _) = as_user_in(st, "ada").await;
    let (status, body) = call(
        &admin,
        Method::PUT,
        "/admin/logging",
        Some(json!({ "rotation": "hourly", "keep": 48 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["rotation"], "hourly");
    assert_eq!(body["keep"], 48);
    assert_eq!(body["default_rotation"], "daily");
    assert_eq!(body["default_keep"], 14);

    // Saved: a fresh start reads them back.
    let fresh = Logging::detached(LogEnv::default());
    fresh.load(&pool).await;
    let saved = fresh.settings();
    assert_eq!(saved.rotation, Some(LogRotation::Hourly));
    assert_eq!(saved.keep, Some(48));

    // Left out, a value stays; null goes back to the environment's.
    let (_, body) = call(
        &admin,
        Method::PUT,
        "/admin/logging",
        Some(json!({ "rotation": null })),
    )
    .await;
    assert_eq!(body["rotation"], Value::Null);
    assert_eq!(body["keep"], 48);
    let (_, body) = call(
        &admin,
        Method::PUT,
        "/admin/logging",
        Some(json!({ "keep": null })),
    )
    .await;
    assert_eq!(body["keep"], Value::Null);
}

#[tokio::test]
async fn bad_values_are_refused() {
    let (admin, _) = admin_and_member(LogEnv::default()).await;
    for body in [
        json!({ "keep": 0 }),
        json!({ "keep": 100000 }),
        json!({ "rotation": "monthly" }),
        json!({ "level": "loud" }),
    ] {
        let (status, answer) =
            call(&admin, Method::PUT, "/admin/logging", Some(body.clone())).await;
        assert!(status.is_client_error(), "{body}: {status} {answer}");
    }
    let (_, body) = call(&admin, Method::GET, "/admin/logging", None).await;
    assert_eq!(body["keep"], Value::Null);
    assert_eq!(body["level"], "normal");
}

#[tokio::test]
async fn logs_download_as_a_zip() {
    let dir = test_upload_dir().join(format!("logs-{}", uuid::Uuid::now_v7()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("rollcall.2026-12-19.log"), "older line\n").unwrap();
    std::fs::write(dir.join("rollcall.2026-12-20.log"), "newer line\n").unwrap();
    std::fs::write(dir.join("other.txt"), "not a log").unwrap();
    let (admin, _) = admin_and_member(LogEnv {
        dir: Some(dir.clone()),
        ..LogEnv::default()
    })
    .await;
    let (_, body) = call(&admin, Method::GET, "/admin/logging", None).await;
    assert_eq!(body["dir"], dir.display().to_string());

    let req = Request::builder()
        .uri("/admin/logs.zip")
        .body(Body::empty())
        .unwrap();
    let resp = admin.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(resp.headers()[header::CONTENT_TYPE], "application/zip");
    assert!(
        resp.headers()[header::CONTENT_DISPOSITION]
            .to_str()
            .unwrap()
            .contains("rollcall-logs-")
    );
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes.to_vec())).unwrap();
    let mut names: Vec<String> = zip
        .file_names()
        .filter_map(Result::ok)
        .map(|n| n.into_owned())
        .collect();
    names.sort();
    assert_eq!(
        names,
        ["rollcall.2026-12-19.log", "rollcall.2026-12-20.log"]
    );
    let mut text = String::new();
    std::io::Read::read_to_string(
        &mut zip.by_name("rollcall.2026-12-20.log").unwrap(),
        &mut text,
    )
    .unwrap();
    assert_eq!(text, "newer line\n");
    // Nothing is left behind in the folder.
    let left: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(left.len(), 3, "{left:?}");
}

#[tokio::test]
async fn no_log_folder_means_nothing_to_download() {
    let (admin, _) = admin_and_member(LogEnv::default()).await;
    let (status, body) = call(&admin, Method::GET, "/admin/logs.zip", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
}

#[tokio::test]
async fn a_restore_brings_back_the_backups_log_settings() {
    let pool = test_db().await;
    let mut st = state(pool.clone());
    st.backups = Arc::new(test_upload_dir());
    st.logging = Logging::detached(LogEnv::default());
    let app = signed_in(st).await;
    let put = |body: Value| {
        let app = app.clone();
        async move { call(&app, Method::PUT, "/admin/logging", Some(body)).await }
    };
    let (status, body) = put(json!({ "keep": 48 })).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, file) = call(&app, Method::POST, "/admin/backups", None).await;
    assert_eq!(status, StatusCode::CREATED, "{file}");
    let name = file["name"].as_str().unwrap().to_string();
    put(json!({ "keep": 5, "rotation": "hourly" })).await;

    let (status, r) = call(
        &app,
        Method::POST,
        &format!("/admin/backups/{name}/restore"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{r}");
    let (_, body) = call(&app, Method::GET, "/admin/logging", None).await;
    assert_eq!(body["keep"], 48);
    assert_eq!(body["rotation"], Value::Null);
    // Changing one doesn't write back what was there before the restore.
    let (_, body) = put(json!({ "keep": 7 })).await;
    assert_eq!(body["rotation"], Value::Null);
}

#[tokio::test]
async fn a_failed_save_leaves_the_level_alone() {
    let (admin, _) = admin_and_member(LogEnv::default()).await;
    let (status, _) = call(
        &admin,
        Method::PUT,
        "/admin/logging",
        Some(json!({ "level": "debug", "keep": 0 })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (_, body) = call(&admin, Method::GET, "/admin/logging", None).await;
    assert_eq!(body["level"], "normal");
}
