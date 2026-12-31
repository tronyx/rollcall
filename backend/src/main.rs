use anyhow::Context;
use rollcall::{AppState, config::Config, db, routes, scraper::ScraperService};
use std::{path::Path, sync::Arc, time::Duration};
use tokio_util::sync::CancellationToken;

#[cfg(windows)]
mod windows;

/// How long requests still running get to finish after SIGTERM or Ctrl-C,
/// before the server stops anyway. With `EXIT_WAIT` it stays well under the
/// 10 seconds Docker waits before it kills a container.
const GRACE: Duration = Duration::from_secs(5);
/// How long a job on a blocking thread (a backup being zipped) gets after
/// that.
const EXIT_WAIT: Duration = Duration::from_secs(1);

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    #[cfg(windows)]
    if let Some(("service", rest)) = args.split_first().map(|(a, b)| (a.as_str(), b)) {
        return windows::command(rest);
    }
    let runtime = runtime()?;
    let result = runtime.block_on(run(&args, None, CancellationToken::new(), || {}));
    // Dropping the runtime would wait for blocking jobs without limit.
    runtime.shutdown_timeout(EXIT_WAIT);
    result
}

fn runtime() -> anyhow::Result<tokio::runtime::Runtime> {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .context("starting the async runtime")
}

/// Runs the command in `args`, or without any the server, with the settings
/// in `settings` or else where [`rollcall::config::load_settings`] finds
/// them. The server stops when `stop` is cancelled, as it does on a signal,
/// and calls `listening` once it answers.
async fn run(
    args: &[String],
    settings: Option<&Path>,
    stop: CancellationToken,
    listening: impl FnOnce(),
) -> anyhow::Result<()> {
    // Answered before anything else, so it works without settings or a database.
    let command = args.first().map(String::as_str);
    if matches!(command, Some("--version" | "-V" | "version")) {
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
    // The description of the API, for CI and the frontend's type generator:
    // made from the code alone, without settings or a database.
    if command == Some("openapi") {
        print!("{}", rollcall::openapi::pretty());
        return Ok(());
    }
    // For the image's HEALTHCHECK: asks the running server, without a database.
    if command == Some("health") {
        rollcall::config::load_settings(settings)?;
        return health().await;
    }
    rollcall::config::load_settings(settings)?;
    let logging = rollcall::logging::Logging::init();
    // The last lines reach the log file however Rollcall stops.
    let _flush = rollcall::logging::Flush(logging.clone());
    let result = run_with(args, logging, stop, listening).await;
    // A service has no console that shows it.
    if settings.is_some()
        && let Err(e) = &result
    {
        tracing::error!("Rollcall stopped: {e:#}");
    }
    result
}

/// The rest of [`run`], once the settings are read and the log is up.
async fn run_with(
    args: &[String],
    logging: Arc<rollcall::logging::Logging>,
    stop: CancellationToken,
    listening: impl FnOnce(),
) -> anyhow::Result<()> {
    let config = Config::from_env()?;
    // Before anything connects anywhere: a hosted Rollcall keeps to public
    // addresses from its first connection on.
    rollcall::net::set_hosted(config.hosted);
    if config.hosted {
        tracing::info!(
            "ROLLCALL_HOSTED is on: connecting only to internet addresses, for every account"
        );
        if config.scraper.allow_private_hosts {
            tracing::warn!(
                "SCRAPER_ALLOW_PRIVATE_HOSTS is ignored because ROLLCALL_HOSTED is on: \
                 the link parser fetches internet addresses only"
            );
        }
    }
    let pool = db::connect_sized(&config.database_url, config.database_max_connections).await?;
    db::migrate(&pool).await?;
    // How often a new log file starts and how many are kept, as saved in Settings.
    logging.load(&pool).await;
    tracing::info!("using {}", pool.backend().name());
    // Before anything reads a saved secret: the commands below too.
    rollcall::secrets::install_from_env(&pool).await?;
    rollcall::secrets::migrate_and_log(&pool).await;
    // Prints and weight changes from before costs were kept with them get
    // theirs from today's values, once. It only fills what is missing.
    if let Err(e) = rollcall::repo::snapshots::backfill(&pool).await {
        tracing::warn!("could not record costs for older history: {e}");
    }
    // An entry of several spools left in a printer from before a printer
    // slot held one spool is split up, once: one spool per slot, the rest
    // on the shelf.
    match rollcall::repo::spools::tidy(&pool).await {
        Ok(0) => {}
        Ok(n) => tracing::info!("took {n} spools out of their entries for the printers they're in"),
        Err(e) => tracing::warn!("could not tidy spools in printers: {e}"),
    }
    // Every account has its shelf: one from before that was so gets it, once.
    match rollcall::repo::lookups::make_shelves(&pool).await {
        Ok(0) => {}
        Ok(n) => tracing::info!("made a shelf for {n} accounts that had none"),
        Err(e) => tracing::warn!("could not make shelves: {e}"),
    }

    // Commands: `rollcall reset-password USERNAME` for a locked-out account,
    // `rollcall backup`, and `rollcall restore FILE`.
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
        ["restore", file, flags @ ..] => {
            let options = restore_options(flags)?;
            let r =
                rollcall::backup::restore_opts(&pool, &config.upload_dir, file.as_ref(), &options)
                    .await
                    .map_err(|e| match e {
                        // The page asks for the password; here it's a file.
                        rollcall::error::AppError::Ask { message, .. } => anyhow::anyhow!(
                            "{message} Give it with --password-file FILE (- reads it from \
                             standard input)."
                        ),
                        e => e.into(),
                    })?;
            rollcall::secrets::migrate_and_log(&pool).await;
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
             rollcall reset-password USERNAME\n  rollcall backup\n  rollcall restore FILE [--without-secrets] [--password-file FILE]\n  rollcall health\n  rollcall openapi\n  rollcall --version"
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
    match rollcall::repo::library::remove_orphan_files(&pool, &config.upload_dir).await {
        Ok(0) => {}
        Ok(n) => tracing::info!("removed {n} model files left from unfinished uploads"),
        Err(e) => tracing::warn!("could not clean up model files: {e}"),
    }

    // Whatever was running in the background when Rollcall last stopped.
    rollcall::jobs::recover(&pool).await;
    let events = rollcall::events::Events::default();
    // The connected connectors, which printer connections go through.
    let connectors = rollcall::connectors::Tunnels::new();
    let printers =
        rollcall::connect::Connections::new(pool.clone(), events.clone(), connectors.clone());
    let notify = rollcall::notify::Notifier::new(pool.clone(), config.public_url.clone());
    notify.watch_printers(printers.clone());
    notify.start(&events);
    rollcall::metrics::set_token(rollcall::config::var("METRICS_TOKEN")?);
    // A new install: only someone who can read this log may create the
    // admin account, not whoever reaches the sign-in page first.
    let setup_code = if rollcall::repo::accounts::user_count(&pool).await? == 0 {
        let code = rollcall::auth::SetupCode::new(config.setup_code_path.as_deref());
        let line = format!(
            "No account yet. To create the admin account, open Rollcall and enter the setup code {}",
            code.code()
        );
        tracing::warn!("{line}");
        // Also straight to the console, so a log level set above warnings
        // can't hide it and leave the install with no way to claim it.
        if !tracing::enabled!(tracing::Level::WARN) {
            eprintln!("{line}");
        }
        Some(code)
    } else {
        if let Some(file) = &config.setup_code_path {
            rollcall::auth::SetupCode::forget(file);
        }
        None
    };
    let state = AppState {
        notify,
        pool,
        scraper: Arc::new(ScraperService::new(
            &config.scraper,
            config.llm.clone(),
            Arc::new(rollcall::scraper::ocr::OcrModels::new(
                config.ocr.clone(),
                rollcall::scraper::ocr::client()?,
            )),
        )?),
        uploads: Arc::new(config.upload_dir.clone()),
        backups: Arc::new(config.backup_dir.clone()),
        library: Arc::new(config.library_dir.clone()),
        catalog: Arc::new(rollcall::catalog::Catalog::new(config.catalog.clone())?),
        events,
        printers,
        logging,
        setup_code,
        rates: rollcall::repo::rates::Fetcher::new(config.exchange_rates_url.clone()),
        discovery: Arc::new(rollcall::discover::Discovery::network()),
        connectors,
    };
    state.logging.spawn();
    state.printers.start_all().await;
    // The filament catalog, so the first scan of a box can find it there.
    state.catalog.load();
    rollcall::about::started();
    rollcall::update::spawn(config.update_check, &state.events);
    rollcall::repo::drying::spawn(state.pool.clone(), &state.events);
    rollcall::repo::retention::spawn(state.pool.clone(), &state.events);
    state.rates.spawn(state.pool.clone(), &state.events);
    // 3MFs added before Rollcall read what they're set up to print on.
    {
        let (pool, uploads, library) = (
            state.pool.clone(),
            state.uploads.clone(),
            state.library.clone(),
        );
        tokio::spawn(async move {
            match rollcall::repo::library::fill_print_settings(&pool, &uploads, &library, None)
                .await
            {
                Ok(0) => {}
                Ok(n) => tracing::info!("read the print settings of {n} 3MF files"),
                Err(e) => tracing::warn!("reading 3MF print settings: {e:#}"),
            }
        });
    }
    // Model files added before Rollcall measured them.
    {
        let (pool, uploads, library) = (
            state.pool.clone(),
            state.uploads.clone(),
            state.library.clone(),
        );
        tokio::spawn(async move {
            match rollcall::repo::library::fill_sizes(&pool, &uploads, &library, None).await {
                Ok(0) => {}
                Ok(n) => tracing::info!("measured {n} model files"),
                Err(e) => tracing::warn!("measuring model files: {e:#}"),
            }
        });
    }
    rollcall::etsy::spawn(state.pool.clone(), &state.events);
    rollcall::repo::ai::apply(&state.pool, &state.scraper).await?;
    rollcall::backup::spawn_schedule(
        state.pool.clone(),
        config.upload_dir.clone(),
        config.backup_dir.clone(),
        state.events.clone(),
    );
    let events = state.events.clone();
    let connectors = state.connectors.clone();
    let web = match &config.static_dir {
        Some(dir) => Some(rollcall::web::WebApp::load(dir, &config.base_path)?),
        None => None,
    };
    let app = routes::router(state, &config, web);

    #[cfg(not(windows))]
    let bound = tokio::net::TcpListener::bind(&config.bind_addr).await;
    #[cfg(windows)]
    let bound = windows::listen::bind(&config.bind_addr).await;
    let listener = bound.with_context(|| format!("binding {}", config.bind_addr))?;
    tracing::info!(
        "Rollcall listening on http://{}{}/",
        config.bind_addr,
        config.base_path
    );
    if let Some(file) = &config.status_path {
        rollcall::status_file::Status::new(listener.local_addr()?, &config.base_path)
            .write(file)
            .with_context(|| format!("writing STATUS_PATH {}", file.display()))?;
    }
    rollcall::phone::listens(listener.local_addr()?, &config.base_path);
    listening();
    serve(listener, app, events, connectors, stop).await
}

/// Answers requests until a signal or `stop`, and then for [`GRACE`] at most.
async fn serve(
    listener: tokio::net::TcpListener,
    app: axum::Router,
    events: rollcall::events::Events,
    connectors: Arc<rollcall::connectors::Tunnels>,
    stop: CancellationToken,
) -> anyhow::Result<()> {
    // The client's address, for the sign-in limits.
    let serve = axum::serve(
        listener,
        app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
    )
    .with_graceful_shutdown({
        let events = events.clone();
        async move {
            tokio::select! {
                () = shutdown_signal() => {}
                () = stop.cancelled() => tracing::info!("shutting down"),
            }
            // Ends the live update streams, which would keep the server up
            // for as long as a page is open, and stops the background jobs.
            events.close();
            // The connectors are told Rollcall is stopping, so each connects
            // again when it is back instead of waiting to find out.
            connectors.shut_down().await;
        }
    })
    .into_future();
    tokio::select! {
        served = serve => served?,
        _ = async {
            events.closed().await;
            tokio::time::sleep(GRACE).await;
        } => tracing::warn!(
            "requests were still running {} seconds after the signal; stopping anyway",
            GRACE.as_secs()
        ),
    }
    Ok(())
}

/// What follows `rollcall restore FILE`: `--without-secrets`, and
/// `--password-file FILE` for a protected backup, where `-` reads the
/// password from standard input. The password is the file's first line.
fn restore_options(flags: &[&str]) -> anyhow::Result<rollcall::backup::RestoreOptions> {
    let mut options = rollcall::backup::RestoreOptions::default();
    let mut flags = flags.iter();
    while let Some(flag) = flags.next() {
        match *flag {
            "--without-secrets" => options.without_secrets = true,
            "--password-file" => {
                let file = flags
                    .next()
                    .context("--password-file needs a file (or - for standard input)")?;
                let text = if *file == "-" {
                    let mut line = String::new();
                    std::io::stdin()
                        .read_line(&mut line)
                        .context("reading the backup password from standard input")?;
                    line
                } else {
                    std::fs::read_to_string(file)
                        .with_context(|| format!("reading the backup password from {file}"))?
                };
                let password = text.lines().next().unwrap_or("").trim_end_matches('\r');
                anyhow::ensure!(!password.is_empty(), "the password file is empty");
                options.password = Some(password.to_string());
            }
            other => anyhow::bail!(
                "unknown option {other}. Use: rollcall restore FILE [--without-secrets] \
                 [--password-file FILE]"
            ),
        }
    }
    Ok(options)
}

/// Gives the account a new random password, prints it, signs it out
/// everywhere, and revokes its API tokens.
async fn reset_password(pool: &db::Db, username: &str) -> anyhow::Result<()> {
    let user = rollcall::repo::accounts::find_by_username(pool, username)
        .await?
        .with_context(|| format!("no account named {username}"))?;
    let password = rollcall::auth::new_secret()[..16].to_string();
    let hash = rollcall::auth::hash_password(&password).await?;
    rollcall::repo::accounts::set_password(pool, user.id, &hash, None, None).await?;
    println!("New password for {}: {password}", user.username);
    Ok(())
}

/// `rollcall health`: exits 0 when the server at BIND_ADDR answers
/// `/api/health`, for Docker's HEALTHCHECK.
async fn health() -> anyhow::Result<()> {
    use rollcall::config::{base_path, var};
    let bind = var("BIND_ADDR")?.unwrap_or_else(|| "0.0.0.0:8080".into());
    let mut addr: std::net::SocketAddr = bind
        .parse()
        .with_context(|| format!("BIND_ADDR {bind} isn't an address and port"))?;
    if addr.ip().is_unspecified() {
        addr.set_ip(match addr {
            std::net::SocketAddr::V4(_) => std::net::Ipv4Addr::LOCALHOST.into(),
            std::net::SocketAddr::V6(_) => std::net::Ipv6Addr::LOCALHOST.into(),
        });
    }
    let base = base_path(var("BASE_PATH")?.as_deref().unwrap_or(""))?;
    let url = format!("http://{addr}{base}/api/health");
    let res = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(5))
        .build()?
        .get(&url)
        .send()
        .await
        .with_context(|| format!("asking {url}"))?;
    anyhow::ensure!(res.status().is_success(), "{url} answered {}", res.status());
    println!("ok");
    Ok(())
}

/// Waits for Ctrl-C or, on Unix, SIGTERM: what `docker stop`, systemd and
/// `service rollcall stop` send. As process 1 of a container Rollcall gets
/// SIGTERM only when it asks for it, so without this Docker waited its 10
/// seconds and then killed it.
async fn shutdown_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        match signal(SignalKind::terminate()) {
            Ok(mut terminate) => tokio::select! {
                _ = tokio::signal::ctrl_c() => {}
                _ = terminate.recv() => {}
            },
            Err(e) => {
                tracing::warn!("can't listen for SIGTERM: {e}");
                let _ = tokio::signal::ctrl_c().await;
            }
        }
    }
    #[cfg(not(unix))]
    let _ = tokio::signal::ctrl_c().await;
    tracing::info!("shutting down");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn it_stops_when_it_is_told_to_with_a_page_left_open() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let events = rollcall::events::Events::default();
        // As the live updates do: an answer that goes on until the server
        // stops.
        let app = axum::Router::new().fallback({
            let events = events.clone();
            move || async move {
                axum::body::Body::from_stream(futures_util::stream::unfold(true, move |first| {
                    let events = events.clone();
                    async move {
                        if !first {
                            events.closed().await;
                            return None;
                        }
                        Some((Ok::<_, std::io::Error>("open"), false))
                    }
                }))
            }
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let at = listener.local_addr().unwrap();
        let stop = CancellationToken::new();
        let server = tokio::spawn(serve(
            listener,
            app,
            events,
            rollcall::connectors::Tunnels::new(),
            stop.clone(),
        ));
        let mut page = tokio::net::TcpStream::connect(at).await.unwrap();
        page.write_all(b"GET /live HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n")
            .await
            .unwrap();
        let mut got = [0; 1024];
        assert!(page.read(&mut got).await.unwrap() > 0);

        stop.cancel();
        let ended = tokio::time::timeout(GRACE, server).await;
        ended.expect("within the grace").unwrap().unwrap();
        let mut rest = Vec::new();
        page.read_to_end(&mut rest).await.unwrap();
    }

    #[test]
    fn restore_takes_its_password_from_a_file() {
        let none = restore_options(&[]).unwrap();
        assert!(!none.without_secrets && none.password.is_none());

        let file = std::env::temp_dir().join(format!("rollcall-pw-{}", uuid::Uuid::new_v4()));
        std::fs::write(&file, "caf\u{e9} au lait 100%\r\nnot this line\n").unwrap();
        let path = file.to_str().unwrap();
        let both = restore_options(&["--password-file", path, "--without-secrets"]).unwrap();
        assert!(both.without_secrets);
        assert_eq!(both.password.as_deref(), Some("caf\u{e9} au lait 100%"));

        std::fs::write(&file, "\n").unwrap();
        assert!(
            restore_options(&["--password-file", path]).is_err(),
            "empty"
        );
        std::fs::remove_file(&file).unwrap();
        assert!(restore_options(&["--password-file", path]).is_err(), "gone");
        assert!(
            restore_options(&["--password-file"]).is_err(),
            "no file named"
        );
        assert!(
            restore_options(&["--password", "x"]).is_err(),
            "unknown option"
        );
    }
}
