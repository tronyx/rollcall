//! One app at a time for a signed-in user. A second start has the first
//! open its page, and `--quit` has it stop.

use super::wide;
use std::io;
use std::time::Duration;
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, WAIT_ABANDONED, WAIT_OBJECT_0,
};
use windows_sys::Win32::System::Threading::{
    CreateEventW, CreateMutexW, EVENT_MODIFY_STATE, OpenEventW, OpenMutexW, ReleaseMutex,
    SYNCHRONIZATION_SYNCHRONIZE, SetEvent, WaitForMultipleObjects, WaitForSingleObject,
};

/// `Local\`: for this sign-in to Windows only.
const RUNNING: &str = r"Local\Rollcall-Connector-running";
const OPEN: &str = r"Local\Rollcall-Connector-open";
const QUIT: &str = r"Local\Rollcall-Connector-quit";
/// How long the running app has to quit.
const QUIT_WAIT: Duration = Duration::from_secs(20);

struct Handle(HANDLE);

// SAFETY: a handle to an event or a mutex may be used from any thread.
unsafe impl Send for Handle {}
unsafe impl Sync for Handle {}

impl Handle {
    fn new(handle: HANDLE) -> io::Result<Handle> {
        if handle.is_null() {
            Err(io::Error::last_os_error())
        } else {
            Ok(Handle(handle))
        }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: it is this one's own, and open.
        unsafe { CloseHandle(self.0) };
    }
}

/// What a later start asked of the running app.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Asked {
    Open,
    Quit,
}

/// The app that is running: this one, for as long as it is kept.
pub struct First {
    mutex: Handle,
    events: std::sync::Arc<[Handle; 2]>,
}

impl First {
    /// Makes this the running app, or asks the one that is to open its
    /// page (`None`).
    pub fn claim() -> io::Result<Option<First>> {
        // The events first: once the mutex is there, so are they.
        let events = [event(OPEN)?, event(QUIT)?];
        let name = wide(RUNNING);
        // SAFETY: `name` ends in a zero; the last error is read at once.
        let (mutex, taken) = unsafe {
            let mutex = CreateMutexW(std::ptr::null(), 1, name.as_ptr());
            (mutex, GetLastError() == ERROR_ALREADY_EXISTS)
        };
        let mutex = Handle::new(mutex)?;
        if taken {
            // SAFETY: the event is open.
            unsafe { SetEvent(events[0].0) };
            return Ok(None);
        }
        Ok(Some(First {
            mutex,
            events: std::sync::Arc::new(events),
        }))
    }

    /// Calls `tell` for everything asked, from a thread of its own.
    pub fn listen(&self, tell: impl Fn(Asked) + Send + 'static) -> io::Result<()> {
        let events = self.events.clone();
        std::thread::Builder::new()
            .name("asked".into())
            .spawn(move || {
                loop {
                    let handles = [events[0].0, events[1].0];
                    // SAFETY: both are open for as long as `events` is.
                    let which = unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, u32::MAX) };
                    match which {
                        WAIT_OBJECT_0 => tell(Asked::Open),
                        n if n == WAIT_OBJECT_0 + 1 => tell(Asked::Quit),
                        _ => return,
                    }
                }
            })?;
        Ok(())
    }
}

impl Drop for First {
    fn drop(&mut self) {
        // SAFETY: made by this thread, which has it.
        unsafe { ReleaseMutex(self.mutex.0) };
    }
}

/// An event that wakes one waiter and is then unset again.
fn event(name: &str) -> io::Result<Handle> {
    let name = wide(name);
    // SAFETY: `name` ends in a zero.
    Handle::new(unsafe { CreateEventW(std::ptr::null(), 0, 0, name.as_ptr()) })
}

/// Has the running app quit and waits until it has. True when none is
/// running, or no longer.
pub fn quit_running() -> bool {
    let (running, quit) = (wide(RUNNING), wide(QUIT));
    // SAFETY: both names end in a zero.
    let Ok(running) =
        Handle::new(unsafe { OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, 0, running.as_ptr()) })
    else {
        return true;
    };
    let Ok(quit) = Handle::new(unsafe { OpenEventW(EVENT_MODIFY_STATE, 0, quit.as_ptr()) }) else {
        return false;
    };
    // SAFETY: both are open. The mutex is given up when the app ends.
    unsafe {
        SetEvent(quit.0);
        let waited = WaitForSingleObject(running.0, QUIT_WAIT.as_millis() as u32);
        let over = matches!(waited, WAIT_OBJECT_0 | WAIT_ABANDONED);
        if over {
            ReleaseMutex(running.0);
        }
        over
    }
}
