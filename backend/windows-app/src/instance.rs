//! One app at a time for a signed-in user. A second start has the first
//! open its page, and `--quit` has it stop.

use crate::{App, wide};
use std::io;
use std::time::Duration;
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, ERROR_FILE_NOT_FOUND, GetLastError, HANDLE, WAIT_ABANDONED,
    WAIT_OBJECT_0,
};
use windows_sys::Win32::System::Threading::{
    CreateEventW, CreateMutexW, EVENT_MODIFY_STATE, OpenEventW, OpenMutexW, ReleaseMutex,
    ResetEvent, SYNCHRONIZATION_SYNCHRONIZE, SetEvent, WaitForMultipleObjects, WaitForSingleObject,
};

const RUNNING: &str = "running";
const OPEN: &str = "open";
const QUIT: &str = "quit";
const OPENED: &str = "opened";
/// How long the running app has to open its page, or, when it is on its way
/// out, to be gone.
const OPEN_WAIT: Duration = Duration::from_secs(15);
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
    opened: Handle,
}

impl First {
    /// Makes this the running app, or asks the one that is to open its
    /// page (`None`). One that is quitting doesn't open it any more: this
    /// is the running app once that one is gone.
    pub fn claim(app: &App) -> io::Result<Option<First>> {
        // The events first: once the mutex is there, so are they.
        let events = [event(app, OPEN)?, event(app, QUIT)?];
        let opened = event(app, OPENED)?;
        let name = named(app, RUNNING);
        // SAFETY: `name` ends in a zero; the last error is read at once.
        let (mutex, taken) = unsafe {
            let mutex = CreateMutexW(std::ptr::null(), 1, name.as_ptr());
            (mutex, GetLastError() == ERROR_ALREADY_EXISTS)
        };
        let mutex = Handle::new(mutex)?;
        if taken {
            let handles = [opened.0, mutex.0];
            // SAFETY: all of them are open.
            let which = unsafe {
                // From a start that had stopped waiting for it.
                ResetEvent(opened.0);
                SetEvent(events[0].0);
                WaitForMultipleObjects(2, handles.as_ptr(), 0, OPEN_WAIT.as_millis() as u32)
            };
            let gone = which == WAIT_OBJECT_0 + 1 || which == WAIT_ABANDONED + 1;
            if !gone {
                return Ok(None);
            }
            // SAFETY: the event is open. What was asked of the other app
            // isn't asked of this one, which opens the page by itself.
            unsafe { ResetEvent(events[0].0) };
        }
        Ok(Some(First {
            mutex,
            events: std::sync::Arc::new(events),
            opened,
        }))
    }

    /// Tells the start that asked for the page that it was opened.
    pub fn opened(&self) {
        // SAFETY: the event is open.
        unsafe { SetEvent(self.opened.0) };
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

/// The names the app is found by while it runs: what says it is running,
/// then what asks it to open its page, to quit, and what says it opened it.
pub fn names(app: &App) -> [String; 4] {
    [RUNNING, OPEN, QUIT, OPENED].map(|name| name_of(app, name))
}

/// `Local\`: for this sign-in to Windows only.
fn name_of(app: &App, name: &str) -> String {
    format!(r"Local\{}-{name}", app.id)
}

fn named(app: &App, name: &str) -> Vec<u16> {
    wide(&name_of(app, name))
}

/// An event that wakes one waiter and is then unset again.
fn event(app: &App, name: &str) -> io::Result<Handle> {
    let name = named(app, name);
    // SAFETY: `name` ends in a zero.
    Handle::new(unsafe { CreateEventW(std::ptr::null(), 0, 0, name.as_ptr()) })
}

/// Has the running app quit and waits until it has. True when none is
/// running, or no longer.
pub fn quit_running(app: &App) -> bool {
    let (running, quit) = (named(app, RUNNING), named(app, QUIT));
    // SAFETY: both names end in a zero.
    let running =
        Handle::new(unsafe { OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, 0, running.as_ptr()) });
    let running = match running {
        Ok(running) => running,
        // Anything else and one may be running.
        Err(error) => return error.raw_os_error() == Some(ERROR_FILE_NOT_FOUND as i32),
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    /// An app with names of its own: never the one the user runs. It runs
    /// on a thread, which is what has the mutex, until `quit` is sent to.
    fn running(app: App) -> (mpsc::Receiver<Asked>, mpsc::Sender<bool>) {
        let (tell, asked) = mpsc::channel();
        let (quit, quitting) = mpsc::channel();
        let (ready, started) = mpsc::channel();
        std::thread::spawn(move || {
            let first = First::claim(&app).unwrap().expect("the first");
            first.listen(move |what| tell.send(what).unwrap()).unwrap();
            ready.send(()).unwrap();
            while quitting.recv() == Ok(true) {
                first.opened();
            }
        });
        started.recv().unwrap();
        (asked, quit)
    }

    fn app(test: &str) -> App {
        let id = format!("Rollcall-app-test-{}-{test}", std::process::id());
        App {
            name: "Rollcall app test",
            id: id.leak(),
        }
    }

    #[test]
    fn a_second_start_has_the_first_open_its_page() {
        let app = app("open");
        assert!(quit_running(&app), "none is running");
        let (asked, opens) = running(app);
        let second = std::thread::spawn(move || First::claim(&app).unwrap().is_none());
        assert_eq!(asked.recv().unwrap(), Asked::Open);
        opens.send(true).unwrap();
        assert!(second.join().unwrap());
        drop(opens);
        assert!(quit_running(&app));
    }

    #[test]
    fn a_start_while_the_first_quits_takes_its_place() {
        let app = app("quit");
        let (asked, quit) = running(app);
        let second = std::thread::spawn(move || First::claim(&app).unwrap().is_some());
        // It hears of it, and is on its way out.
        assert_eq!(asked.recv().unwrap(), Asked::Open);
        drop(quit);
        assert!(second.join().unwrap());
    }

    #[test]
    fn quit_waits_until_the_first_is_gone() {
        let app = app("wait");
        let (asked, quit) = running(app);
        let quitter = std::thread::spawn(move || quit_running(&app));
        assert_eq!(asked.recv().unwrap(), Asked::Quit);
        std::thread::sleep(Duration::from_millis(50));
        assert!(!quitter.is_finished());
        drop(quit);
        assert!(quitter.join().unwrap());
    }
}
