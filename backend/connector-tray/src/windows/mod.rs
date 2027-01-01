//! The app on Windows. The icon and its menu are on the main thread, where
//! Windows wants them, and the connector itself runs on a second one.

mod credential;
mod pipe;
mod tray;

use crate::log_file::LogFile;
use crate::text;
use rollcall_connector::link::{self, LinkStatus, TlsTransport};
use rollcall_connector::slices::Slices;
use rollcall_connector::state::{KeyStore, Store};
use rollcall_connector::watch;
use rollcall_connector::web::{self, Api, Local, Taking, static_files};
use rollcall_windows_app::{App, instance, shell, startup};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::net::TcpListener;
use tokio::sync::watch as channel;
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;

const APP: App = App {
    name: text::NAME,
    id: "Rollcall-Connector",
};
/// The connector's built page (build.rs).
const PAGE: &[(&str, &[u8])] = include!(concat!(env!("OUT_DIR"), "/page.rs"));
/// How long the tunnel and the page have to close once the app is told to
/// quit.
const STOP_TIMEOUT: Duration = Duration::from_secs(5);

pub fn run() -> ExitCode {
    let has = |arg: &str| std::env::args_os().skip(1).any(|a| a == arg);
    if has(text::QUIT) {
        return if instance::quit_running(&APP) {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        };
    }
    if has(text::FORGET) {
        let forgotten = instance::quit_running(&APP)
            && data_dir().is_ok_and(|dir| forget(&dir, &credential::Credential::new()));
        return if forgotten {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        };
    }
    let first = match instance::First::claim(&APP) {
        Ok(Some(first)) => first,
        // The one that is running opens its page.
        Ok(None) => return ExitCode::SUCCESS,
        Err(error) => return cant_run(&error.to_string()),
    };
    match start(&first, !has(startup::BACKGROUND)) {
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
    shell::message(&APP, &format!("{} can't run. {why}", text::NAME));
    ExitCode::FAILURE
}

/// Runs the app until it is told to quit.
fn start(first: &instance::First, open: bool) -> Result<(), Box<dyn std::error::Error>> {
    let dir = data_dir()?;
    // Never as detailed as someone asks for: there is nobody to ask.
    rollcall_connector::logging::init_to_file(Mutex::new(LogFile::open(&dir)?));
    tracing::info!(
        version = rollcall_connector::VERSION,
        "Rollcall Connector for Windows"
    );
    // There is no console to see it on.
    std::panic::set_hook(Box::new(|what| tracing::error!("{what}")));
    let store = Arc::new(Store::open_with(
        &dir,
        Box::new(credential::Credential::new()),
    )?);
    let slices = Slices::open(store.clone())?;

    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let listener = runtime.block_on(web::listen_local())?;
    let port = listener.local_addr()?.port();
    tracing::info!("the Rollcall Connector's page is on 127.0.0.1:{port}, opened from the icon");
    let local = Local::new(port);
    let (status, status_out) = channel::channel(LinkStatus::Connecting);
    let shutdown = CancellationToken::new();
    let connector = std::thread::Builder::new()
        .name("connector".into())
        .spawn({
            let (local, status_out, shutdown) =
                (local.clone(), status_out.clone(), shutdown.clone());
            move || {
                runtime.block_on(serve(
                    store, slices, listener, local, status, status_out, shutdown,
                ));
                // Not dropped: that waits for a name being looked up, for as
                // long as Windows takes.
                runtime.shutdown_background();
            }
        })?;

    let shown = tray::run(first, &local, status_out, &dir, open);
    tracing::info!("stopping");
    shutdown.cancel();
    let _ = connector.join();
    shown
}

/// The connector itself, until `shutdown`. It also ends when a part of it does,
/// which none does by itself: the icon then sees `status` go.
async fn serve(
    store: Arc<Store>,
    slices: Arc<Slices>,
    listener: TcpListener,
    local: Local,
    status: channel::Sender<LinkStatus>,
    status_out: channel::Receiver<LinkStatus>,
    shutdown: CancellationToken,
) {
    let taking = Taking::local(store.clone(), slices.clone());
    let app = web::local_app(
        local,
        Api::new(store.clone(), status_out).taking_slices(taking.clone()),
        static_files::embedded(PAGE),
    );
    let transport = Arc::new(TlsTransport::new(store.clone()));
    let mut parts = JoinSet::new();
    parts.spawn(watch::run(store.clone(), shutdown.clone()));
    parts.spawn(link::run_with_slices(
        store,
        transport,
        status,
        shutdown.clone(),
        slices.clone(),
    ));
    parts.spawn(slices.run(shutdown.clone()));
    parts.spawn(pipe::serve(taking, shutdown.clone()));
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

/// Deletes the key and everything in `dir`. True when neither is left.
fn forget(dir: &Path, keys: &dyn KeyStore) -> bool {
    let key = keys.clear().is_ok();
    // The app that just quit can still have its log open for a moment.
    for _ in 0..20 {
        match std::fs::remove_dir_all(dir) {
            Ok(()) => return key,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return key,
            Err(_) => std::thread::sleep(Duration::from_millis(250)),
        }
    }
    false
}

/// `%LOCALAPPDATA%\Rollcall Connector`: this user's, on this computer.
fn data_dir() -> Result<PathBuf, &'static str> {
    std::env::var_os("LOCALAPPDATA")
        .filter(|dir| !dir.is_empty())
        .map(|dir| PathBuf::from(dir).join(text::NAME))
        .ok_or("Windows doesn't say where this user's files are (LOCALAPPDATA).")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The installer (packaging/windows/connector.iss) and versions of the
    /// app that are already installed go by these.
    #[test]
    fn the_names_windows_knows_the_app_by_stay_the_same() {
        assert_eq!(APP.name, "Rollcall Connector");
        assert_eq!(
            instance::names(&APP),
            [
                r"Local\Rollcall-Connector-running",
                r"Local\Rollcall-Connector-open",
                r"Local\Rollcall-Connector-quit",
                r"Local\Rollcall-Connector-opened",
            ]
        );
        assert_eq!(
            startup::command(r"C:\Programs\Rollcall Connector\Rollcall Connector.exe"),
            r#""C:\Programs\Rollcall Connector\Rollcall Connector.exe" --background"#
        );
        assert_eq!(startup::BACKGROUND, "--background");
    }

    #[test]
    fn forgetting_leaves_no_key_and_no_file() {
        let _turn = credential::one_at_a_time();
        let name = format!("Rollcall Connector forget test {}", std::process::id());
        let dir = std::env::temp_dir().join(&name);
        let keys = credential::Credential::named(&name);
        // Nothing there is fine.
        assert!(forget(&dir, &keys));

        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("state.json"), "{}").unwrap();
        keys.set("key").unwrap();
        // Something still has a file open for a moment.
        let log = LogFile::open(&dir).unwrap();
        let closing = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            drop(log);
        });
        assert!(forget(&dir, &keys));
        closing.join().unwrap();
        assert!(!dir.exists());
        assert_eq!(keys.get().unwrap(), None);
    }
}
