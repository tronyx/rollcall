use rollcall_connector::link::{self, LinkStatus, TlsTransport};
use rollcall_connector::slices::Slices;
use rollcall_connector::state::Store;
use rollcall_connector::watch;
use rollcall_connector::web::{self, Api, Auth, Taking, static_files};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;
use tokio_util::sync::CancellationToken;

/// Where the connector keeps its files when `CONNECTOR_DATA` doesn't say.
const DEFAULT_DATA: &str = "/data";
/// How long the tunnel has to close once the connector is told to stop.
const STOP_TIMEOUT: Duration = Duration::from_secs(5);

fn main() -> ExitCode {
    // To stderr, at "info" unless `RUST_LOG` says otherwise.
    rollcall_connector::logging::init(std::env::var("RUST_LOG").ok().as_deref());

    let dir = std::env::var_os("CONNECTOR_DATA")
        .filter(|dir| !dir.is_empty())
        .map_or_else(|| PathBuf::from(DEFAULT_DATA), PathBuf::from);
    let store = match Store::open(&dir) {
        Ok(store) => Arc::new(store),
        Err(error) => {
            eprintln!("Rollcall Connector can't start. {error}");
            return ExitCode::FAILURE;
        }
    };
    tracing::info!(version = rollcall_connector::VERSION, "Rollcall Connector");

    let port = match std::env::var("CONNECTOR_PORT") {
        Err(_) => web::DEFAULT_PORT,
        Ok(port) if port.trim().is_empty() => web::DEFAULT_PORT,
        Ok(port) => match port.trim().parse::<u16>() {
            Ok(port) if port > 0 => port,
            _ => {
                eprintln!("Rollcall Connector can't start. CONNECTOR_PORT isn't a port: {port}");
                return ExitCode::FAILURE;
            }
        },
    };
    let ui = std::env::var_os("CONNECTOR_STATIC")
        .filter(|dir| !dir.is_empty())
        .map_or_else(|| PathBuf::from(static_files::DEFAULT_DIR), PathBuf::from);
    // Logs the setup code while no password is set.
    let auth = match Auth::new(store.clone()) {
        Ok(auth) => auth,
        Err(error) => {
            eprintln!("Rollcall Connector can't start. {error}");
            return ExitCode::FAILURE;
        }
    };
    let (tls, fingerprint) = match web::tls(&dir) {
        Ok(tls) => tls,
        Err(error) => {
            eprintln!("Rollcall Connector can't start. {error}");
            return ExitCode::FAILURE;
        }
    };
    let slices = match Slices::open(store.clone()) {
        Ok(slices) => slices,
        Err(error) => {
            eprintln!("Rollcall Connector can't start. {error}");
            return ExitCode::FAILURE;
        }
    };
    let taking = Taking::new(store.clone(), slices.clone(), fingerprint);
    // How the tunnel is, for the page.
    let (status, status_out) = tokio::sync::watch::channel(LinkStatus::Connecting);
    let api = Api::new(store.clone(), status_out).taking_slices(taking);
    let app = web::app(auth, api, &ui);

    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("Rollcall Connector can't start. {error}");
            return ExitCode::FAILURE;
        }
    };
    runtime.block_on(async {
        // Every address of the machine, IPv6 included where it has it.
        let listener = match web::listen(port) {
            Ok(listener) => listener,
            Err(error) => {
                eprintln!("Rollcall Connector can't start. Port {port} couldn't be used: {error}");
                return ExitCode::FAILURE;
            }
        };
        tracing::info!("the Rollcall Connector's page is on https://<this machine>:{port}/");
        let shutdown = CancellationToken::new();
        let transport = Arc::new(TlsTransport::new(store.clone()));
        // Listens for printers all the time, paired or not.
        let watching = tokio::spawn(watch::run(store.clone(), shutdown.clone()));
        // Not paired, the tunnel waits until the connector is.
        let tunnel = tokio::spawn(link::run_with_slices(
            store,
            transport,
            status,
            shutdown.clone(),
            slices.clone(),
        ));
        let sending = tokio::spawn(slices.run(shutdown.clone()));
        let page = tokio::spawn(web::serve(listener, tls, app, shutdown.clone()));
        stop_signal().await;
        tracing::info!("stopping");
        shutdown.cancel();
        // The tunnel says goodbye to Rollcall on its way out, and the page
        // finishes what it was answering (up to `web::DRAIN`).
        let _ = tokio::join!(
            tokio::time::timeout(STOP_TIMEOUT, tunnel),
            tokio::time::timeout(web::DRAIN + Duration::from_secs(1), page),
            tokio::time::timeout(STOP_TIMEOUT, watching),
            tokio::time::timeout(STOP_TIMEOUT, sending),
        );
        ExitCode::SUCCESS
    })
}

/// Waits until the connector is told to stop: Ctrl-C, or what Docker sends a
/// container (SIGTERM).
async fn stop_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        match signal(SignalKind::terminate()) {
            Ok(mut terminate) => {
                tokio::select! {
                    _ = tokio::signal::ctrl_c() => {}
                    _ = terminate.recv() => {}
                }
            }
            Err(_) => {
                let _ = tokio::signal::ctrl_c().await;
            }
        }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}
