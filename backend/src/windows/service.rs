//! The service: what Windows starts at boot and stops.

use super::NAME;
use anyhow::{Context, Result};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;
use windows_service::service::{
    ServiceControl, ServiceControlAccept, ServiceExitCode, ServiceState, ServiceStatus, ServiceType,
};
use windows_service::service_control_handler::{
    self, ServiceControlHandlerResult, ServiceStatusHandle,
};
use windows_service::{define_windows_service, service_dispatcher};

/// How often Windows hears that a start, or a backup, is still going on.
const BEAT: Duration = Duration::from_secs(2);
/// How long Windows is told to wait for the next beat.
const START_WAIT: Duration = Duration::from_secs(30);
/// How long it is told that stopping can take: more than
/// [`GRACE`](crate::GRACE) and [`EXIT_WAIT`](crate::EXIT_WAIT) together.
const STOP_WAIT: Duration = Duration::from_secs(15);

static SETTINGS: OnceLock<PathBuf> = OnceLock::new();

define_windows_service!(ffi_main, main);

/// `rollcall service run SETTINGS`: hands this program to Windows' service
/// manager, until the service has stopped.
pub fn dispatch(settings: &Path) -> Result<()> {
    SETTINGS.set(settings.to_owned()).expect("only once");
    service_dispatcher::start(NAME, ffi_main).context(
        "Only Windows itself can start the service. Start \"Rollcall\" in the Services app",
    )
}

/// `args` are the ones the service was started with: its name first, and
/// after it a command to run in place of the server (`backup`), which
/// [`setup`](super::setup) gives it.
fn main(args: Vec<OsString>) {
    let stop = CancellationToken::new();
    let handler = {
        let stop = stop.clone();
        move |control| match control {
            ServiceControl::Stop | ServiceControl::Shutdown => {
                stop.cancel();
                ServiceControlHandlerResult::NoError
            }
            ServiceControl::Interrogate => ServiceControlHandlerResult::NoError,
            _ => ServiceControlHandlerResult::NotImplemented,
        }
    };
    let Ok(status) = service_control_handler::register(NAME, handler) else {
        return;
    };
    let args = args
        .iter()
        .skip(1)
        .map(|a| a.to_string_lossy().into_owned())
        .collect::<Vec<_>>();
    report(status, ServiceState::StartPending, 1, 0);
    let ok = work(status, &args, stop).is_ok();
    // Why is in the log. A stop with an error has Windows start it again.
    report(status, ServiceState::Stopped, 0, u32::from(!ok));
}

fn work(status: ServiceStatusHandle, args: &[String], stop: CancellationToken) -> Result<()> {
    let settings = SETTINGS.get().expect("set before the service starts");
    // A service starts in Windows' own folder. A path in the settings that
    // isn't a whole one, such as LIBRARY_DIR's default, is in the data's.
    if let Some(data) = settings.parent() {
        std::env::set_current_dir(data)?;
    }
    let runtime = crate::runtime()?;
    let result = runtime.block_on(async {
        let listening = Arc::new(Notify::new());
        tokio::spawn(follow(status, listening.clone(), stop.clone()));
        crate::run(args, Some(settings), stop, move || listening.notify_one()).await
    });
    runtime.shutdown_timeout(crate::EXIT_WAIT);
    result
}

/// Tells Windows how far the service is: starting until it listens, then
/// running until it is told to stop.
async fn follow(status: ServiceStatusHandle, listening: Arc<Notify>, stop: CancellationToken) {
    let mut beat = 1;
    loop {
        tokio::select! {
            () = listening.notified() => break,
            () = stop.cancelled() => break,
            () = tokio::time::sleep(BEAT) => {
                beat += 1;
                report(status, ServiceState::StartPending, beat, 0);
            }
        }
    }
    if !stop.is_cancelled() {
        report(status, ServiceState::Running, 0, 0);
        stop.cancelled().await;
    }
    report(status, ServiceState::StopPending, 1, 0);
}

fn report(status: ServiceStatusHandle, state: ServiceState, checkpoint: u32, code: u32) {
    let pending = checkpoint > 0;
    let sent = status.set_service_status(ServiceStatus {
        service_type: ServiceType::OWN_PROCESS,
        current_state: state,
        // Also while it starts: a long start can be stopped too.
        controls_accepted: match state {
            ServiceState::Running | ServiceState::StartPending => {
                ServiceControlAccept::STOP | ServiceControlAccept::SHUTDOWN
            }
            _ => ServiceControlAccept::empty(),
        },
        exit_code: match code {
            0 => ServiceExitCode::NO_ERROR,
            code => ServiceExitCode::ServiceSpecific(code),
        },
        checkpoint,
        wait_hint: match state {
            _ if !pending => Duration::ZERO,
            ServiceState::StopPending => STOP_WAIT,
            _ => START_WAIT,
        },
        process_id: None,
    });
    if let Err(e) = sent {
        tracing::warn!("couldn't tell Windows how the service is: {e}");
    }
}
