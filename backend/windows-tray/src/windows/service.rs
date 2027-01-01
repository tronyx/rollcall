//! Whether the service runs, which every user may ask.

use crate::text::State;
use windows_service::Error;
use windows_service::service::{ServiceAccess, ServiceState};
use windows_service::service_manager::{ServiceManager, ServiceManagerAccess};

/// ERROR_SERVICE_DOES_NOT_EXIST
const NO_SERVICE: i32 = 1060;

/// None when Windows doesn't say.
pub fn state() -> Option<State> {
    let ask = || {
        let manager = ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT)?;
        let service = manager.open_service("Rollcall", ServiceAccess::QUERY_STATUS)?;
        service.query_status()
    };
    match ask() {
        Ok(status) => Some(match status.current_state {
            ServiceState::Running => State::Running,
            ServiceState::StartPending => State::Starting,
            _ => State::Stopped,
        }),
        Err(Error::Winapi(e)) if e.raw_os_error() == Some(NO_SERVICE) => Some(State::Missing),
        Err(_) => None,
    }
}
