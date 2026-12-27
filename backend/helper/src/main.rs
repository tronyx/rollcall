use rollcall_helper::link::{self, LinkStatus, TlsConnector};
use rollcall_helper::state::Store;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

/// Where the helper keeps its files when `HELPER_DATA` doesn't say.
const DEFAULT_DATA: &str = "/data";
/// How long the tunnel has to close once the helper is told to stop.
const STOP_TIMEOUT: Duration = Duration::from_secs(5);

fn main() -> ExitCode {
    // To stderr, at "info" unless `RUST_LOG` says otherwise.
    rollcall_helper::logging::init(std::env::var("RUST_LOG").ok().as_deref());

    let dir = std::env::var_os("HELPER_DATA")
        .filter(|dir| !dir.is_empty())
        .map_or_else(|| PathBuf::from(DEFAULT_DATA), PathBuf::from);
    let store = match Store::open(&dir) {
        Ok(store) => Arc::new(store),
        Err(error) => {
            eprintln!("Rollcall Helper can't start. {error}");
            return ExitCode::FAILURE;
        }
    };
    tracing::info!(version = rollcall_helper::VERSION, "Rollcall Helper");
    if store.key().is_none() {
        // Pairing is done in the helper's page, which this version doesn't
        // have yet.
        tracing::info!("not paired: nothing to do");
        return ExitCode::SUCCESS;
    }

    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("Rollcall Helper can't start. {error}");
            return ExitCode::FAILURE;
        }
    };
    runtime.block_on(async {
        let shutdown = CancellationToken::new();
        let (status, _) = watch::channel(LinkStatus::Connecting);
        let connector = Arc::new(TlsConnector::new(store.clone()));
        let tunnel = tokio::spawn(link::run(store, connector, status, shutdown.clone()));
        stop_signal().await;
        tracing::info!("stopping");
        shutdown.cancel();
        // The tunnel says goodbye to Rollcall on its way out.
        let _ = tokio::time::timeout(STOP_TIMEOUT, tunnel).await;
    });
    ExitCode::SUCCESS
}

/// Waits until the helper is told to stop: Ctrl-C, or what Docker sends a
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
