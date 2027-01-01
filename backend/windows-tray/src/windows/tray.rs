//! The icon near the clock and its menu, on the thread that calls [`run`].

use super::{APP, SERVICE, SETUP_CODE, network, service, status_file};
use crate::place::Place;
use crate::text::{self, State};
use rollcall_windows_app::instance::{Asked, First};
use rollcall_windows_app::shell;
use rollcall_windows_app::tray::{Event, Look, Tell, Tray};
use rollcall_windows_app::tray_icon::menu::{Menu, MenuItem, PredefinedMenuItem};
use rollcall_windows_app::tray_icon::{BadIcon, Icon};
use std::error::Error;
use std::ops::ControlFlow;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::Duration;

/// The icons' numbers in build.rs.
const RUNNING: u16 = 1;
const STOPPED: u16 = 2;
/// Where the newest version is, and how to install it.
const LATEST: &str = "https://docs.rollcallapp.dev/windows/";
/// How often the service is looked at, and how often while it starts or isn't
/// there yet.
const LOOK: Duration = Duration::from_secs(5);
const LOOK_SOON: Duration = Duration::from_secs(1);
/// How long after Windows started the icon a page waits for the service.
const OPEN_WAIT: Duration = Duration::from_secs(60);

/// What the icon knows.
#[derive(Clone, Debug, PartialEq)]
struct Now {
    state: State,
    /// Where Rollcall is. Only while it runs: the port can be another
    /// program's otherwise.
    place: Option<Place>,
    /// There is no account yet.
    new: bool,
}

/// Shows the icon until it is told to quit. `open` opens Rollcall at once.
pub fn run(first: &First, open: bool) -> Result<(), Box<dyn Error>> {
    let mut now = Now {
        state: service::state().unwrap_or(State::Stopped),
        place: None,
        new: false,
    };
    let state = MenuItem::new(text::status(now.state), false, None);
    let page = MenuItem::new("Open Rollcall", false, None);
    let phone = MenuItem::new("Use on your phone", false, None);
    let code = MenuItem::new("Show the setup code", true, None);
    let turn = MenuItem::new(text::start_or_stop(now.state), false, None);
    let restart = MenuItem::new("Restart Rollcall", false, None);
    let latest = MenuItem::new("Get the latest version", true, None);
    let quit = MenuItem::new("Quit icon (Rollcall keeps running)", true, None);
    let menu = Menu::with_items(&[
        &state,
        &PredefinedMenuItem::separator(),
        &page,
        &phone,
        &PredefinedMenuItem::separator(),
        &turn,
        &restart,
        &PredefinedMenuItem::separator(),
        &latest,
        &quit,
    ])?;
    // After "Use on your phone", while there is no account.
    const CODE_AT: usize = 4;
    let mut code_shown = false;
    let icons = Icons::load()?;
    let tray = Tray::show(first, menu.clone(), icons.look(now.state))?;
    let (look_again, looks) = mpsc::channel();
    std::thread::Builder::new().name("status".into()).spawn({
        let tell = tray.teller();
        move || follow(&looks, &tell)
    })?;
    // One thing at a time that takes a while or asks something.
    let work = Work {
        busy: Arc::new(AtomicBool::new(false)),
        look_again,
    };

    // Asked for before Rollcall was known to run.
    let mut open_later = open.then(std::time::Instant::now);
    let ended = tray.run(|event| {
        match event {
            Event::App(new) => {
                let new: Now = new;
                state.set_text(text::status(new.state));
                turn.set_text(text::start_or_stop(new.state));
                page.set_enabled(new.place.is_some());
                phone.set_enabled(new.place.is_some());
                turn.set_enabled(matches!(new.state, State::Running | State::Stopped));
                restart.set_enabled(new.state == State::Running);
                if new.new != code_shown {
                    let changed = if new.new {
                        menu.insert(&code, CODE_AT)
                    } else {
                        menu.remove(&code)
                    };
                    if changed.is_ok() {
                        code_shown = new.new;
                    }
                }
                now = new;
                if let Some(since) = open_later
                    && (now.place.is_some()
                        || matches!(now.state, State::Stopped | State::Missing)
                        || since.elapsed() > OPEN_WAIT)
                {
                    open_later = None;
                    show(&now, &work);
                }
                return ControlFlow::Continue(Some(icons.look(now.state)));
            }
            Event::Asked(Asked::Open) => {
                show(&now, &work);
                first.opened();
            }
            Event::Clicked => show(&now, &work),
            Event::Asked(Asked::Quit) => return ControlFlow::Break(()),
            Event::Menu(event) if event.id == page.id() => show(&now, &work),
            Event::Menu(event) if event.id == phone.id() => {
                if let Some(place) = now.place.clone() {
                    work.start(move || on_a_phone(&place));
                }
            }
            Event::Menu(event) if event.id == code.id() => work.start(|| elevated(&[SETUP_CODE])),
            Event::Menu(event) if event.id == turn.id() => {
                let command = match now.state {
                    State::Running => "stop",
                    _ => "start",
                };
                work.start(move || elevated(&[SERVICE, command]));
            }
            Event::Menu(event) if event.id == restart.id() => {
                work.start(|| elevated(&[SERVICE, "restart"]));
            }
            Event::Menu(event) if event.id == latest.id() => open_page(LATEST),
            Event::Menu(event) if event.id == quit.id() => return ControlFlow::Break(()),
            Event::Menu(_) => {}
        }
        ControlFlow::Continue(None)
    });
    let _ = ended;
    Ok(())
}

/// Opens Rollcall, or offers to start it.
fn show(now: &Now, work: &Work) {
    if let Some(place) = &now.place {
        return open_page(&place.page("/"));
    }
    let last = now.state;
    work.start(move || {
        // What the icon knows can be seconds old, and the installer starts it
        // just before the service is there.
        if let Some(place) = place() {
            return open_page(&place.page("/"));
        }
        match service::state().unwrap_or(last) {
            State::Stopped => {
                if shell::ask(
                    &APP,
                    "Rollcall is stopped. Start it?\n\nWindows asks for an administrator.",
                ) {
                    elevated(&[SERVICE, "start"]);
                    if let Some(place) = place() {
                        open_page(&place.page("/"));
                    }
                }
            }
            State::Missing => shell::message(&APP, &format!("{}.", text::status(State::Missing))),
            _ => shell::tell(&APP, "Rollcall is still starting. Try again in a moment."),
        }
    });
}

/// Makes sure that a phone can reach Rollcall, then opens the page with the
/// address and its QR code.
fn on_a_phone(place: &Place) {
    let mut place = place.clone();
    if !place.network {
        let turn_on = shell::ask(
            &APP,
            "Only this PC can open Rollcall now. Let phones and other devices on your home network open it too?\n\nWindows asks for an administrator, and Rollcall restarts.",
        );
        if !turn_on {
            return;
        }
        elevated(&[SERVICE, "phone", "on"]);
        match self::place() {
            Some(new) if new.network => place = new,
            // Whoever said No knows, and a failure was shown.
            _ => return,
        }
    }
    if network::is_private() == Some(false) {
        let settings = shell::ask(
            &APP,
            "Windows doesn't let phones reach this PC on this network, because it isn't marked as private.\n\nIf this is your home network, choose Yes to open Windows' network settings. Open the network you are on there, and choose \"Private network\". Then choose \"Use on your phone\" again.",
        );
        if settings {
            open_page(network::SETTINGS);
        }
        return;
    }
    open_page(&place.page("/settings#phone"));
}

fn open_page(address: &str) {
    if !shell::open(address) {
        shell::message(
            &APP,
            &format!("The page couldn't be opened. It is {address}"),
        );
    }
}

/// Runs this program again as an administrator, which says itself what went
/// wrong. Saying No to Windows' question is an answer and not an error.
fn elevated(args: &[&str]) {
    let done = std::env::current_exe().and_then(|exe| shell::run_elevated(&exe, args));
    if let Err(error) = done
        && !shell::said_no(&error)
    {
        shell::message(
            &APP,
            &format!("Windows couldn't start it as an administrator: {error}"),
        );
    }
}

/// Where Rollcall is, if it runs.
fn place() -> Option<Place> {
    if service::state() != Some(State::Running) {
        return None;
    }
    Place::read(&status_file()?)
}

/// Things that wait for an answer, away from the icon's own thread.
struct Work {
    busy: Arc<AtomicBool>,
    look_again: mpsc::Sender<()>,
}

impl Work {
    /// Does nothing while something else is going on: its question is still
    /// on the screen.
    fn start(&self, what: impl FnOnce() + Send + 'static) {
        if self.busy.swap(true, Ordering::AcqRel) {
            return;
        }
        let (busy, look_again) = (self.busy.clone(), self.look_again.clone());
        let started = std::thread::Builder::new()
            .name("work".into())
            .spawn(move || {
                what();
                busy.store(false, Ordering::Release);
                let _ = look_again.send(());
            });
        if started.is_err() {
            self.busy.store(false, Ordering::Release);
        }
    }
}

/// Looks at the service and tells the icon what changed, for as long as the
/// icon is there. A word through `looks` has it look at once.
fn follow(looks: &mpsc::Receiver<()>, tell: &Tell<Now>) {
    let mut last: Option<Now> = None;
    loop {
        // Windows not saying is no news.
        if let Some(state) = service::state() {
            let place = (state == State::Running)
                .then(|| Place::read(&status_file()?))
                .flatten();
            let new = place.as_ref().and_then(Place::needs_an_account).unwrap_or(
                last.as_ref()
                    .is_some_and(|last| last.new && place.is_some()),
            );
            let now = Now { state, place, new };
            if last.as_ref() != Some(&now) {
                tell.tell(now.clone());
                last = Some(now);
            }
        }
        let wait = match last.as_ref().map(|now| now.state) {
            Some(State::Starting | State::Missing) => LOOK_SOON,
            _ => LOOK,
        };
        if looks.recv_timeout(wait) == Err(mpsc::RecvTimeoutError::Disconnected) {
            return;
        }
    }
}

struct Icons {
    running: Icon,
    stopped: Icon,
}

impl Icons {
    fn load() -> Result<Icons, BadIcon> {
        Ok(Icons {
            running: Icon::from_resource(RUNNING, None)?,
            stopped: Icon::from_resource(STOPPED, None)?,
        })
    }

    fn look(&self, state: State) -> Look {
        let icon = match state {
            State::Running => &self.running,
            _ => &self.stopped,
        };
        Look {
            tooltip: text::tooltip(state),
            icon: icon.clone(),
        }
    }
}
