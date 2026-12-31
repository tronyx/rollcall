//! The app on Windows. The icon and its menu are on the main thread, where
//! Windows wants them, and the helper itself runs on a second one.

mod credential;
mod instance;
mod shell;
mod startup;
mod tray;

use crate::log_file::LogFile;
use crate::text;
use rollcall_helper::link::{self, LinkStatus, TlsConnector};
use rollcall_helper::state::Store;
use rollcall_helper::watch;
use rollcall_helper::web::{self, Api, Local, static_files};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::net::TcpListener;
use tokio::sync::watch as channel;
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;

/// The helper's built page (build.rs).
const PAGE: &[(&str, &[u8])] = include!(concat!(env!("OUT_DIR"), "/page.rs"));
/// How long the tunnel and the page have to close once the app is told to
/// quit.
const STOP_TIMEOUT: Duration = Duration::from_secs(5);

pub fn run() -> ExitCode {
    let has = |arg: &str| std::env::args_os().skip(1).any(|a| a == arg);
    if has(text::QUIT) {
        return if instance::quit_running() {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        };
    }
    let first = match instance::First::claim() {
        Ok(Some(first)) => first,
        // The one that is running opens its page.
        Ok(None) => return ExitCode::SUCCESS,
        Err(error) => return cant_run(&error.to_string()),
    };
    match start(&first, !has(text::BACKGROUND)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            // Before the message: while it is open, the app can be started
            // again.
            drop(first);
            cant_run(&error.to_string())
        }
    }
}

fn cant_run(why: &str) -> ExitCode {
    tracing::error!("the app can't run: {why}");
    shell::message(&format!("{} can't run. {why}", text::NAME));
    ExitCode::FAILURE
}

/// Runs the app until it is told to quit.
fn start(first: &instance::First, open: bool) -> Result<(), Box<dyn std::error::Error>> {
    let dir = data_dir()?;
    // Never as detailed as someone asks for: there is nobody to ask.
    rollcall_helper::logging::init_to_file(Mutex::new(LogFile::open(&dir)?));
    tracing::info!(
        version = rollcall_helper::VERSION,
        "Rollcall Connector for Windows"
    );
    // There is no console to see it on.
    std::panic::set_hook(Box::new(|what| tracing::error!("{what}")));
    let store = Arc::new(Store::open_with(
        &dir,
        Box::new(credential::Credential::new()),
    )?);

    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let listener = runtime.block_on(web::listen_local())?;
    let port = listener.local_addr()?.port();
    tracing::info!("the helper's page is on 127.0.0.1:{port}, opened from the icon");
    let local = Local::new(port);
    let (status, status_out) = channel::channel(LinkStatus::Connecting);
    let shutdown = CancellationToken::new();
    let helper = std::thread::Builder::new().name("helper".into()).spawn({
        let (local, status_out, shutdown) = (local.clone(), status_out.clone(), shutdown.clone());
        move || {
            runtime.block_on(serve(store, listener, local, status, status_out, shutdown));
            // Not dropped: that waits for a name being looked up, for as
            // long as Windows takes.
            runtime.shutdown_background();
        }
    })?;

    let shown = tray::run(first, &local, status_out, &dir, open);
    tracing::info!("stopping");
    shutdown.cancel();
    let _ = helper.join();
    shown
}

/// The helper itself, until `shutdown`. It also ends when a part of it does,
/// which none does by itself: the icon then sees `status` go.
async fn serve(
    store: Arc<Store>,
    listener: TcpListener,
    local: Local,
    status: channel::Sender<LinkStatus>,
    status_out: channel::Receiver<LinkStatus>,
    shutdown: CancellationToken,
) {
    let app = web::local_app(
        local,
        Api::new(store.clone(), status_out),
        static_files::embedded(PAGE),
    );
    let connector = Arc::new(TlsConnector::new(store.clone()));
    let mut parts = JoinSet::new();
    parts.spawn(watch::run(store.clone(), shutdown.clone()));
    parts.spawn(link::run(store, connector, status, shutdown.clone()));
    parts.spawn(web::serve_local(listener, app, shutdown.clone()));
    tokio::select! {
        () = shutdown.cancelled() => {}
        _ = parts.join_next() => {
            tracing::error!("a part of the app stopped");
            shutdown.cancel();
        }
    }
    // Whatever is left after this ends with the runtime.
    let stop = STOP_TIMEOUT.max(web::DRAIN + Duration::from_secs(1));
    let _ = tokio::time::timeout(stop, async { while parts.join_next().await.is_some() {} }).await;
}

/// `%LOCALAPPDATA%\Rollcall Connector`: this user's, on this computer.
fn data_dir() -> Result<PathBuf, &'static str> {
    std::env::var_os("LOCALAPPDATA")
        .filter(|dir| !dir.is_empty())
        .map(|dir| PathBuf::from(dir).join(text::NAME))
        .ok_or("Windows doesn't say where this user's files are (LOCALAPPDATA).")
}

/// Text as Windows takes it.
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
