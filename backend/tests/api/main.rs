//! End-to-end API tests. Each test gets a fresh database with the migrations
//! applied, on the server `TEST_DATABASE_URL` (or `DATABASE_URL`) names:
//!
//! - `postgres://user:pass@host/` or `mysql://user:pass@host/`: a new database
//!   `rc_test_<random>` on that server, so the user needs CREATE DATABASE.
//! - `sqlite:` (anything after the colon is ignored): a new file in this
//!   run's folder (see [`run_dir`]).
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

mod auth;
mod backups;
mod bambu_pinning;
mod care;
mod discovery;
mod dryers;
mod equipment;
mod etsy;
mod filaments;
mod import_export;
mod jobs;
mod library;
mod locations;
mod logging;
mod maintenance;
mod misc;
mod notifications;
mod openapi;
mod orders;
mod paging;
mod photos;
mod printers;
mod printers_bambu;
mod prints;
mod queue;
mod rates;
mod retention;
mod security;
mod sharing;
mod shelf;
mod spool_tags;
mod spoolman;
mod spools;
mod stats;
mod stocktake;

/// A new, migrated database for one test.
///
/// Running the 80-odd migrations takes a second or more a test on MySQL and
/// MariaDB, and about half a second on PostgreSQL. So on those servers the
/// first test migrates a template database the usual way, and each test
/// after it starts from a copy of that. PostgreSQL copies it itself
/// (`CREATE DATABASE ... TEMPLATE`, file for file); on MySQL it's the
/// template's own `CREATE TABLE` statements and its rows (see
/// [`MySqlTemplate`]), and `a_copied_database_is_the_migrated_template`
/// checks a copy against it. `migrate` still runs on every copy, and checks
/// its migration records against the code. `empty_db` with `migrate` is
/// still the way to test the migrations themselves.
pub(crate) async fn test_db() -> Db {
    let (url, backend) = match rollcall::db::Backend::from_url(&server_url()).unwrap() {
        rollcall::db::Backend::Postgres => new_database(Some(pg_template().await)).await,
        _ => new_database(None).await,
    };
    if backend == rollcall::db::Backend::MySql {
        MySqlTemplate::get().await.copy_to(&url).await;
    }
    let db = rollcall::db::connect(&url).await.unwrap();
    rollcall::db::migrate(&db).await.unwrap();
    db
}

/// A new database for one test, with no migrations applied.
pub(crate) async fn empty_db() -> Db {
    let (url, _) = new_database(None).await;
    rollcall::db::connect(&url).await.unwrap()
}

/// The test server's address, from `TEST_DATABASE_URL` or `DATABASE_URL`.
fn server_url() -> String {
    std::env::var("TEST_DATABASE_URL")
        .or_else(|_| std::env::var("DATABASE_URL"))
        .expect("set TEST_DATABASE_URL (or DATABASE_URL) to run the API tests")
}

/// The name of a PostgreSQL database migrated once for the whole test run,
/// which [`new_database`] copies. Nothing stays connected to it, as
/// PostgreSQL requires of a template.
async fn pg_template() -> &'static str {
    static NAME: tokio::sync::OnceCell<String> = tokio::sync::OnceCell::const_new();
    NAME.get_or_init(|| async {
        let (url, _) = new_database(None).await;
        let db = rollcall::db::connect(&url).await.unwrap();
        rollcall::db::migrate(&db).await.unwrap();
        db.close().await;
        url::Url::parse(&url)
            .unwrap()
            .path()
            .trim_start_matches('/')
            .to_owned()
    })
    .await
}

/// Makes a new database on the test server, empty or (on PostgreSQL) a copy
/// of `template`, and returns its address.
async fn new_database(template: Option<&str>) -> (String, rollcall::db::Backend) {
    let base = server_url();
    let name = format!("rc_test_{}", uuid::Uuid::new_v4().simple());
    let backend = rollcall::db::Backend::from_url(&base).unwrap();
    let url = match backend {
        rollcall::db::Backend::Sqlite => {
            let path = run_dir().join(format!("{name}.db"));
            format!("sqlite://{}", path.display())
        }
        backend => {
            let admin = rollcall::db::connect(&base).await.unwrap();
            let create = match backend {
                rollcall::db::Backend::MySql => {
                    format!("CREATE DATABASE {name} CHARACTER SET utf8mb4")
                }
                _ => match template {
                    Some(template) => format!("CREATE DATABASE {name} TEMPLATE {template}"),
                    None => format!("CREATE DATABASE {name}"),
                },
            };
            admin.run(rollcall::db::q(create)).await.unwrap();
            admin.close().await;
            let mut url = url::Url::parse(&base).unwrap();
            url.set_path(&name);
            url.to_string()
        }
    };
    (url, backend)
}

/// A MySQL or MariaDB database migrated once for the whole test run, and
/// what it takes to copy it: each table's `CREATE TABLE` as the server
/// shows it (columns, keys, foreign keys and generated columns), and the
/// columns that hold data. Only names and text are kept, no connection, so
/// it works from every test's own runtime.
pub(crate) struct MySqlTemplate {
    database: String,
    tables: Vec<TemplateTable>,
}

struct TemplateTable {
    name: String,
    create: String,
    /// The stored columns, quoted and comma-separated; `None` when the
    /// template table has no rows to copy.
    columns: Option<String>,
}

static MYSQL_TEMPLATE: tokio::sync::OnceCell<MySqlTemplate> = tokio::sync::OnceCell::const_new();

impl MySqlTemplate {
    pub(crate) async fn get() -> &'static Self {
        MYSQL_TEMPLATE.get_or_init(Self::make).await
    }

    async fn make() -> Self {
        use sqlx::Connection;
        let (url, _) = new_database(None).await;
        let db = rollcall::db::connect(&url).await.unwrap();
        rollcall::db::migrate(&db).await.unwrap();
        db.close().await;

        let mut c = sqlx::MySqlConnection::connect(&url).await.unwrap();
        let database: String = sqlx::query_scalar("SELECT DATABASE()")
            .fetch_one(&mut c)
            .await
            .unwrap();
        let names: Vec<String> = sqlx::query_scalar(
            "SELECT table_name FROM information_schema.tables \
             WHERE table_schema = DATABASE() AND table_type = 'BASE TABLE' \
             ORDER BY table_name",
        )
        .fetch_all(&mut c)
        .await
        .unwrap();
        let mut tables = Vec::new();
        for name in names {
            let (_, create): (String, String) =
                sqlx::query_as(sqlx::AssertSqlSafe(format!("SHOW CREATE TABLE `{name}`")))
                    .fetch_one(&mut c)
                    .await
                    .unwrap();
            let has_rows: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                "SELECT EXISTS (SELECT 1 FROM `{name}`)"
            )))
            .fetch_one(&mut c)
            .await
            .unwrap();
            let columns = if has_rows {
                // A generated column is worked out again, and can't be
                // given a value. (Not `extra LIKE '%GENERATED%'`: MySQL
                // says DEFAULT_GENERATED for a DEFAULT CURRENT_TIMESTAMP.)
                let columns: Vec<String> = sqlx::query_scalar(
                    "SELECT column_name FROM information_schema.columns \
                     WHERE table_schema = DATABASE() AND table_name = ? \
                       AND coalesce(generation_expression, '') = '' \
                     ORDER BY ordinal_position",
                )
                .bind(&name)
                .fetch_all(&mut c)
                .await
                .unwrap();
                Some(
                    columns
                        .iter()
                        .map(|c| format!("`{c}`"))
                        .collect::<Vec<_>>()
                        .join(", "),
                )
            } else {
                None
            };
            tables.push(TemplateTable {
                name,
                create,
                columns,
            });
        }
        c.close().await.unwrap();
        Self { database, tables }
    }

    /// Makes the template's tables and rows in the empty database at `url`.
    /// Foreign keys are checked off only on this connection, which is
    /// closed after, so tables can be made and filled in any order.
    pub(crate) async fn copy_to(&self, url: &str) {
        use sqlx::Connection;
        let mut c = sqlx::MySqlConnection::connect(url).await.unwrap();
        sqlx::raw_sql("SET FOREIGN_KEY_CHECKS = 0")
            .execute(&mut c)
            .await
            .unwrap();
        for t in &self.tables {
            sqlx::raw_sql(sqlx::AssertSqlSafe(t.create.as_str()))
                .execute(&mut c)
                .await
                .unwrap();
            if let Some(columns) = &t.columns {
                let copy = format!(
                    "INSERT INTO `{}` ({columns}) SELECT {columns} FROM `{}`.`{}`",
                    t.name, self.database, t.name
                );
                sqlx::raw_sql(sqlx::AssertSqlSafe(copy))
                    .execute(&mut c)
                    .await
                    .unwrap();
            }
        }
        c.close().await.unwrap();
    }
}

/// A copy of the MySQL template is the same as the template, which is a
/// database migrated the usual way: the same tables, each made the same way,
/// with the same rows. (Two databases migrated apart can't be compared row
/// for row: the seed rows get random ids and the time they were made.)
/// Elsewhere there's no template, and this has nothing to check.
#[tokio::test]
async fn a_copied_database_is_the_migrated_template() {
    use sqlx::Connection;
    let (copied, backend) = new_database(None).await;
    if backend != rollcall::db::Backend::MySql {
        return;
    }
    let template = MySqlTemplate::get().await;
    template.copy_to(&copied).await;
    let mut migrated = url::Url::parse(&copied).unwrap();
    migrated.set_path(&template.database);

    // Each table's definition, with the next AUTO_INCREMENT value left out,
    // and its rows' values, one hash a row, sorted. (Not CHECKSUM TABLE: it
    // reads how a row is stored, and a column added since a row was written
    // can be stored differently with the same value.)
    async fn describe(url: &str) -> Vec<(String, String, Vec<String>)> {
        let mut c = sqlx::MySqlConnection::connect(url).await.unwrap();
        let names: Vec<String> = sqlx::query_scalar(
            "SELECT table_name FROM information_schema.tables \
             WHERE table_schema = DATABASE() ORDER BY table_name",
        )
        .fetch_all(&mut c)
        .await
        .unwrap();
        let auto = regex::Regex::new(r" AUTO_INCREMENT=\d+").unwrap();
        let mut out = Vec::new();
        for name in names {
            let (_, create): (String, String) =
                sqlx::query_as(sqlx::AssertSqlSafe(format!("SHOW CREATE TABLE `{name}`")))
                    .fetch_one(&mut c)
                    .await
                    .unwrap();
            let columns: Vec<String> = sqlx::query_scalar(
                "SELECT column_name FROM information_schema.columns \
                 WHERE table_schema = DATABASE() AND table_name = ? \
                 ORDER BY ordinal_position",
            )
            .bind(&name)
            .fetch_all(&mut c)
            .await
            .unwrap();
            let values = columns
                .iter()
                .map(|c| format!("IFNULL(HEX(CAST(`{c}` AS BINARY)), 'NULL')"))
                .collect::<Vec<_>>()
                .join(", ");
            let mut rows: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                "SELECT MD5(CONCAT_WS('|', {values})) FROM `{name}`"
            )))
            .fetch_all(&mut c)
            .await
            .unwrap();
            rows.sort();
            out.push((name, auto.replace_all(&create, "").into_owned(), rows));
        }
        c.close().await.unwrap();
        out
    }
    let copied = describe(&copied).await;
    let migrated = describe(migrated.as_str()).await;
    assert!(migrated.len() > 50, "{} tables", migrated.len());
    let names =
        |d: &[(String, String, Vec<String>)]| d.iter().map(|t| t.0.clone()).collect::<Vec<_>>();
    assert_eq!(names(&copied), names(&migrated));
    let differ: Vec<_> = copied
        .iter()
        .zip(&migrated)
        .filter(|(c, m)| c != m)
        .map(|(c, m)| {
            format!(
                "{}:\n  copied:   {:?}\n  migrated: {:?}",
                m.0,
                (&c.1, &c.2),
                (&m.1, &m.2)
            )
        })
        .collect();
    assert!(
        differ.is_empty(),
        "{} tables differ:\n{}",
        differ.len(),
        differ.join("\n")
    );
}

/// This test run's folder for its SQLite databases and upload folders:
/// `<temp>/rollcall-api-tests/<id>`. A test can't delete its own files (the
/// app may still have them open, and the test harness exits without running
/// destructors), so the run holds `<id>.lock` locked while it lasts, and the
/// first test of each run deletes the folders of runs whose lock is free:
/// the ones that have ended. Only the last run's files stay behind.
pub(crate) fn run_dir() -> &'static std::path::Path {
    static DIR: std::sync::OnceLock<(std::path::PathBuf, std::fs::File)> =
        std::sync::OnceLock::new();
    &DIR.get_or_init(|| {
        let root = std::env::temp_dir().join("rollcall-api-tests");
        std::fs::create_dir_all(&root).unwrap();
        remove_ended_runs(&root);
        let id = uuid::Uuid::new_v4().simple().to_string();
        // The lock comes first, so no run sees this folder without one.
        let lock = std::fs::File::create(root.join(format!("{id}.lock"))).unwrap();
        lock.lock().unwrap();
        let dir = root.join(id);
        std::fs::create_dir_all(&dir).unwrap();
        (dir, lock)
    })
    .0
}

/// Deletes the folders of earlier runs under `root` whose lock no run holds.
/// A lock file only a minute old is left alone: its run may not have locked
/// it yet. Anything that can't be deleted now waits for a later run.
fn remove_ended_runs(root: &std::path::Path) {
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().is_none_or(|e| e != "lock") {
            // A folder whose lock is gone: its run ended and was half removed.
            if path.is_dir() && !path.with_extension("lock").exists() {
                let _ = std::fs::remove_dir_all(&path);
            }
            continue;
        }
        let fresh = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_none_or(|age| age < std::time::Duration::from_secs(60));
        let Ok(file) = std::fs::File::open(&path) else {
            continue;
        };
        if fresh || file.try_lock().is_err() {
            continue;
        }
        drop(file);
        let dir = path.with_extension("");
        if !dir.exists() || std::fs::remove_dir_all(&dir).is_ok() {
            let _ = std::fs::remove_file(&path);
        }
    }
}

/// A fresh, empty folder for one test's uploads.
pub(crate) fn test_upload_dir() -> std::path::PathBuf {
    let dir = run_dir().join(format!("uploads-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// The catalog, read from the fixture rather than the network.
pub(crate) fn test_catalog() -> Arc<rollcall::catalog::Catalog> {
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
            rollcalldb_urls: Vec::new(),
            rollcalldb_cache: test_upload_dir().join("rollcalldb.json"),
            share_url: rollcall::config::CatalogConfig::default().share_url,
        })
        .unwrap(),
    )
}

/// A stand-in for the OCR engine in tests that don't read labels: it finds
/// no text.
pub(crate) struct NoText;

impl rollcall::scraper::TextReader for NoText {
    fn read<'a>(
        &'a self,
        _photos: &'a [rollcall::scraper::label::Checked],
    ) -> futures_util::future::BoxFuture<'a, Result<String, rollcall::scraper::ocr::OcrError>> {
        Box::pin(async { Ok(String::new()) })
    }
}

/// The scraper, with no AI step and [`NoText`] for reading labels.
pub(crate) fn test_scraper() -> ScraperService {
    ScraperService::new(&ScraperConfig::default(), None, Arc::new(NoText)).unwrap()
}

pub(crate) fn state(pool: Db) -> AppState {
    AppState {
        pool: pool.clone(),
        scraper: Arc::new(test_scraper()),
        uploads: Arc::new(test_upload_dir()),
        backups: Arc::new(test_upload_dir()),
        library: Arc::new(test_upload_dir().join("library")),
        catalog: test_catalog(),
        events: Default::default(),
        printers: rollcall::connect::Connections::new(pool.clone(), Default::default()),
        notify: rollcall::notify::Notifier::new(pool.clone(), Some("http://rollcall.test".into())),
        logging: rollcall::logging::Logging::detached(Default::default()),
        setup_code: None,
        rates: rollcall::repo::rates::Fetcher::new("http://127.0.0.1:9/no-rates-in-tests"),
        // Tests find nothing, and never listen on or ask the network.
        discovery: Arc::new(rollcall::discover::Discovery::fixed(Default::default())),
    }
}

pub(crate) async fn app(pool: Db) -> Router {
    signed_in(state(pool)).await
}

/// The API, signed in as a new admin through an API token on every request.
pub(crate) async fn signed_in(state: AppState) -> Router {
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
pub(crate) fn with_token(state: AppState, secret: &str) -> Router {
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

pub(crate) async fn call(
    app: &Router,
    method: Method,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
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

pub(crate) fn new_spool(color: &str, hex: &str, weight: f64) -> Value {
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

/// A `multipart/form-data` upload: text fields, then an optional file.
pub(crate) async fn upload(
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

/// Puts a spool in a printer's slot: filament only comes off a spool that's
/// in one. Returns the spool that went in (one of an entry of several goes
/// in as its own entry).
pub(crate) async fn put_in_printer(app: &Router, printer: &str, slot: i64, spool: &str) -> String {
    let (status, slots) = call(
        app,
        Method::PUT,
        &format!("/printers/{printer}/slots/{slot}"),
        Some(json!({ "spool_id": spool })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{slots}");
    slots
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["slot"] == slot)
        .unwrap()["spool_id"]
        .as_str()
        .unwrap()
        .to_string()
}

pub(crate) async fn post_gcode(app: &Router, name: &str, gcode: &str) -> (StatusCode, Value) {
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
pub(crate) async fn post_slice(app: &Router, name: &str, gcode: &str) -> (StatusCode, Value) {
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

pub(crate) fn orca_gcode(slots: &[(&str, &str)]) -> String {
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

/// A request with optional `Cookie` or `Authorization` header, returning the response headers too.
pub(crate) async fn send(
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
pub(crate) fn cookie(headers: &HeaderMap) -> (header::HeaderName, String) {
    let set = headers[header::SET_COOKIE].to_str().unwrap();
    (header::COOKIE, set.split(';').next().unwrap().to_string())
}

/// The API signed in as a new account (the first one made is the admin).
pub(crate) async fn as_user(pool: &Db, username: &str) -> (Router, String) {
    as_user_in(state(pool.clone()), username).await
}

/// Like `as_user`, sharing `state` (and its live updates) with other accounts.
pub(crate) async fn as_user_in(state: AppState, username: &str) -> (Router, String) {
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

/// The next live update on an `/events` stream, skipping keep-alives, or
/// None if nothing comes within half a second.
pub(crate) async fn next_change(body: &mut Body) -> Option<Value> {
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

pub(crate) async fn open_events(app: &Router) -> Body {
    let req = Request::builder()
        .uri("/events")
        .body(Body::empty())
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(resp.headers()["content-type"], "text/event-stream");
    resp.into_body()
}

/// A simulated Bambu Lab printer: an MQTT broker and an FTPS server, both
/// over TLS with one self-signed certificate for the two, as on the real
/// thing.
pub(crate) mod sim_bambu {
    use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
    use serde_json::Value;
    use std::{
        collections::HashMap,
        sync::{
            Arc, OnceLock,
            atomic::{AtomicUsize, Ordering},
        },
    };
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
        /// The pin of the key its MQTT side shows.
        pub pin: String,
        /// How many connections reached its MQTT port.
        pub dials: Arc<AtomicUsize>,
        /// How many of them got through TLS and sent an MQTT CONNECT, which
        /// carries the access code.
        pub connects: Arc<AtomicUsize>,
        /// How many FTPS connections got through TLS and sent a PASS, which
        /// is the access code.
        pub logins: Arc<AtomicUsize>,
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

    /// A new certificate for `key`, signed by itself.
    fn cert(key: &rcgen::KeyPair) -> CertificateDer<'static> {
        let params = rcgen::CertificateParams::new(vec!["bambu-printer".into()]).unwrap();
        CertificateDer::from(params.self_signed(key).unwrap().der().to_vec())
    }

    /// The pin a connection learns from a printer that shows `key`.
    pub fn pin_of(key: &rcgen::KeyPair) -> String {
        rollcall::connect::tls::key_pin(&cert(key)).unwrap()
    }

    /// For control connections (and MQTT), and for FTPS data connections.
    fn acceptor(key: &rcgen::KeyPair) -> (TlsAcceptor, TlsAcceptor) {
        let der = cert(key);
        let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key.serialize_der()));
        let config = rustls::ServerConfig::builder_with_provider(Arc::new(
            rustls::crypto::ring::default_provider(),
        ))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![der], key)
        .unwrap();
        let control = TlsAcceptor::from(Arc::new(config));
        let data = acceptor_data(&control);
        (control, data)
    }

    /// The acceptor for the data connections of `control`'s server.
    fn acceptor_data(control: &TlsAcceptor) -> TlsAcceptor {
        let mut data = rustls::ServerConfig::clone(control.config());
        data.session_storage = Arc::new(ControlSessionsOnly(data.session_storage.clone()));
        TlsAcceptor::from(Arc::new(data))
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

    /// A printer with the key every printer started this way has: a test
    /// that starts a printer a second time gets the same printer back, as
    /// one switched off and on, and the pin learned from the first holds.
    pub async fn start(serial: &str, code: &str, files: HashMap<String, Vec<u8>>) -> Printer {
        static KEY: OnceLock<rcgen::KeyPair> = OnceLock::new();
        let key = KEY.get_or_init(|| rcgen::KeyPair::generate().unwrap());
        start_with(serial, code, files, key, key).await
    }

    /// A printer that shows `mqtt_key` on its MQTT port and `ftps_key` on
    /// its FTPS ports. A real one has one key for both; two are for
    /// something else answering in its place.
    pub async fn start_with(
        serial: &str,
        code: &str,
        files: HashMap<String, Vec<u8>>,
        mqtt_key: &rcgen::KeyPair,
        ftps_key: &rcgen::KeyPair,
    ) -> Printer {
        let pin = pin_of(mqtt_key);
        let (mqtt_tls, _) = acceptor(mqtt_key);
        // With one key, MQTT and the FTPS control connections are one
        // server, sessions and all.
        let (tls, data_tls) = if pin_of(ftps_key) == pin {
            (mqtt_tls.clone(), acceptor_data(&mqtt_tls))
        } else {
            acceptor(ftps_key)
        };
        let (dials, connects) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let (tx, rx) = mpsc::unbounded_channel::<Value>();
        let rx = Arc::new(Mutex::new(rx));

        let mqtt = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mqtt_port = mqtt.local_addr().unwrap().port();
        let (acc, topic, code_m) = (
            mqtt_tls,
            format!("device/{serial}/report"),
            code.to_string(),
        );
        let (dialled, connected) = (dials.clone(), connects.clone());
        tokio::spawn(async move {
            loop {
                let (tcp, _) = mqtt.accept().await.unwrap();
                dialled.fetch_add(1, Ordering::SeqCst);
                let Ok(mut s) = acc.accept(tcp).await else {
                    continue;
                };
                let Some((0x10, connect)) = read_packet(&mut s).await else {
                    continue;
                };
                connected.fetch_add(1, Ordering::SeqCst);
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
        let logins = Arc::new(AtomicUsize::new(0));
        let logged_in = logins.clone();
        tokio::spawn(async move {
            loop {
                let (tcp, _) = ftps.accept().await.unwrap();
                let Ok(s) = control_acc.accept(tcp).await else {
                    continue;
                };
                let (acc, code, files) = (data_tls.clone(), code_f.clone(), files.clone());
                let logged_in = logged_in.clone();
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
                        if cmd == "PASS" {
                            logged_in.fetch_add(1, Ordering::SeqCst);
                        }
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
            pin,
            dials,
            connects,
            logins,
        }
    }

    /// A 3MF as Bambu Studio sends it, with one plate's G-code.
    pub fn three_mf(filament_type: &str, color: &str, profile: &str, grams: &str) -> Vec<u8> {
        three_mf_of(filament_type, color, profile, grams, 0)
    }

    /// [`three_mf`] with `objects` objects on its plate, as its
    /// `Metadata/slice_info.config` lists them.
    pub fn three_mf_of(
        filament_type: &str,
        color: &str,
        profile: &str,
        grams: &str,
        objects: usize,
    ) -> Vec<u8> {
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
        if objects > 0 {
            let list: String = (1..=objects)
                .map(|i| format!("<object identify_id=\"{i}\" name=\"Part\" skipped=\"false\" />"))
                .collect();
            z.start_file(
                "Metadata/slice_info.config",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            write!(
                z,
                "<config><plate><metadata key=\"index\" value=\"1\"/>{list}</plate></config>"
            )
            .unwrap();
        }
        z.finish().unwrap();
        out.into_inner()
    }
}

/// A webhook receiver on a random local port: what it got, as JSON.
pub(crate) async fn webhook_receiver() -> (String, Arc<std::sync::Mutex<Vec<(HeaderMap, Value)>>>) {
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

/// Waits until `check` holds, for a few seconds at most.
pub(crate) async fn until<F, Fut>(what: &str, mut check: F)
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

/// A `multipart/form-data` request with text fields and files.
pub(crate) async fn post_files(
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

pub(crate) async fn get_bytes(app: &Router, uri: &str) -> (StatusCode, HeaderMap, Vec<u8>) {
    let req = Request::builder().uri(uri).body(Body::empty()).unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let headers = resp.headers().clone();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    (status, headers, bytes.to_vec())
}

/// A ZIP holding these files.
pub(crate) fn zip_of(files: &[(&str, &[u8])]) -> Vec<u8> {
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

pub(crate) const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR fake png body";

/// Waits for a background job to end and returns it as it ended.
pub(crate) async fn job_done(app: &Router, job: &Value) -> Value {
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
