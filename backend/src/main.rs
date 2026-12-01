use anyhow::Context;
use rollcall::{AppState, config::Config, db, routes, scraper::ScraperService};
use std::sync::Arc;
use tracing_subscriber::{EnvFilter, Layer, layer::SubscriberExt, util::SubscriberInitExt};

/// How many days of log files LOG_DIR keeps.
const LOG_DAYS: usize = 14;

/// Logs to stderr, and to a new file each day in LOG_DIR when it's set (the
/// image sets /app/data/logs), so the log outlives the container. The
/// returned guard writes out what's left when Rollcall stops.
fn logging() -> Option<tracing_appender::non_blocking::WorkerGuard> {
    let filter = || {
        EnvFilter::try_from_default_env().unwrap_or_else(|_| "rollcall=info,tower_http=info".into())
    };
    let stderr = tracing_subscriber::fmt::layer()
        .with_writer(std::io::stderr)
        .with_filter(filter());
    let dir = std::env::var("LOG_DIR")
        .ok()
        .map(|d| d.trim().to_string())
        .filter(|d| !d.is_empty());
    let mut problem = None;
    let (file, guard) = match dir.map(|d| {
        tracing_appender::rolling::Builder::new()
            .rotation(tracing_appender::rolling::Rotation::DAILY)
            .filename_prefix("rollcall")
            .filename_suffix("log")
            .max_log_files(LOG_DAYS)
            .build(&d)
            .map_err(|e| format!("can't write logs to {d}: {e}"))
    }) {
        Some(Ok(appender)) => {
            let (writer, guard) = tracing_appender::non_blocking(appender);
            let layer = tracing_subscriber::fmt::layer()
                .with_ansi(false)
                .with_writer(writer)
                .with_filter(filter());
            (Some(layer), Some(guard))
        }
        Some(Err(e)) => {
            problem = Some(e);
            (None, None)
        }
        None => (None, None),
    };
    tracing_subscriber::registry()
        .with(stderr)
        .with(file)
        .init();
    if let Some(e) = problem {
        tracing::warn!("{e}");
    }
    guard
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // Answered before anything else, so it works without settings or a database.
    if matches!(
        std::env::args().nth(1).as_deref(),
        Some("--version" | "-V" | "version")
    ) {
        match (rollcall::update::branch(), rollcall::update::commit()) {
            (Some(branch), Some(commit)) => println!(
                "rollcall {} ({branch} {})",
                env!("CARGO_PKG_VERSION"),
                &commit[..commit.len().min(7)]
            ),
            _ => println!("rollcall {}", env!("CARGO_PKG_VERSION")),
        }
        return Ok(());
    }
    dotenvy::dotenv().ok();
    let _log_file = logging();

    let config = Config::from_env()?;
    let pool = db::connect(&config.database_url).await?;
    db::migrate(&pool).await?;
    tracing::info!("using {}", pool.backend().name());

    // Commands: `rollcall reset-password USERNAME` for a locked-out account,
    // `rollcall backup`, and `rollcall restore FILE`.
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["reset-password", username] => return reset_password(&pool, username).await,
        ["backup"] => {
            let file =
                rollcall::backup::run_now(&pool, &config.upload_dir, &config.backup_dir).await?;
            println!("{}", config.backup_dir.join(file.name).display());
            return Ok(());
        }
        ["restore", file] => {
            let r = rollcall::backup::restore(&pool, &config.upload_dir, file.as_ref()).await?;
            println!(
                "Restored the backup from {}: {} accounts, {} spools, {} photos. Everyone needs to sign in again.",
                r.created_at.format("%Y-%m-%d %H:%M UTC"),
                r.users,
                r.spools,
                r.photos
            );
            return Ok(());
        }
        [] => {}
        _ => anyhow::bail!(
            "unknown command. Use no arguments to run the server, or one of:\n  \
             rollcall reset-password USERNAME\n  rollcall backup\n  rollcall restore FILE\n  rollcall --version"
        ),
    }

    tokio::fs::create_dir_all(&config.upload_dir)
        .await
        .with_context(|| format!("creating UPLOAD_DIR {}", config.upload_dir.display()))?;
    match rollcall::repo::photos::remove_orphan_files(&pool, &config.upload_dir).await {
        Ok(0) => {}
        Ok(n) => {
            tracing::info!("removed {n} photo files whose spool, filament or equipment was deleted")
        }
        Err(e) => tracing::warn!("could not clean up photo files: {e}"),
    }

    let events = rollcall::events::Events::default();
    let printers = rollcall::connect::Connections::new(pool.clone(), events.clone());
    let notify = rollcall::notify::Notifier::new(pool.clone(), config.public_url.clone());
    notify.start(&events);
    let state = AppState {
        notify,
        pool,
        scraper: Arc::new(ScraperService::new(&config.scraper, config.llm.clone())?),
        uploads: Arc::new(config.upload_dir.clone()),
        backups: Arc::new(config.backup_dir.clone()),
        catalog: Arc::new(rollcall::catalog::Catalog::new(config.catalog.clone())?),
        events,
        printers,
    };
    state.printers.start_all().await;
    rollcall::update::spawn(config.update_check);
    rollcall::repo::ai::apply(&state.pool, &state.scraper).await?;
    rollcall::backup::spawn_schedule(
        state.pool.clone(),
        config.upload_dir.clone(),
        config.backup_dir.clone(),
    );
    let web = match &config.static_dir {
        Some(dir) => Some(rollcall::web::WebApp::load(dir, &config.base_path)?),
        None => None,
    };
    let app = routes::router(state, &config, web);

    let listener = tokio::net::TcpListener::bind(&config.bind_addr)
        .await
        .with_context(|| format!("binding {}", config.bind_addr))?;
    tracing::info!(
        "Rollcall listening on http://{}{}/",
        config.bind_addr,
        config.base_path
    );
    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await?;
    Ok(())
}

/// Gives the account a new random password, prints it, and signs it out everywhere.
async fn reset_password(pool: &db::Db, username: &str) -> anyhow::Result<()> {
    let user = rollcall::repo::accounts::find_by_username(pool, username)
        .await?
        .with_context(|| format!("no account named {username}"))?;
    let password = rollcall::auth::new_secret()[..16].to_string();
    let hash = rollcall::auth::hash_password(&password).await?;
    rollcall::repo::accounts::set_password(pool, user.id, &hash, None).await?;
    println!("New password for {}: {password}", user.username);
    Ok(())
}

async fn shutdown_signal() {
    let _ = tokio::signal::ctrl_c().await;
    tracing::info!("shutting down");
}
