//! The icon near the clock and its menu, on the thread that calls
//! [`run`].

use super::APP;
use crate::{log_file, text};
use rollcall_connector::link::LinkStatus;
use rollcall_connector::web::Local;
use rollcall_windows_app::instance::{Asked, First};
use rollcall_windows_app::tray::{Event, Look, Tell, Tray};
use rollcall_windows_app::tray_icon::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use rollcall_windows_app::tray_icon::{BadIcon, Icon};
use rollcall_windows_app::{shell, startup};
use std::error::Error;
use std::ops::ControlFlow;
use std::path::Path;
use tokio::sync::watch::Receiver;

/// The icons' numbers in build.rs.
const CONNECTED: u16 = 1;
const NOT_CONNECTED: u16 = 2;
/// Where the newest version is, and how to install it.
const LATEST: &str = "https://docs.rollcallapp.dev/connector/";

/// What the connector tells the icon.
enum Told {
    Status(LinkStatus),
    /// The connector is no longer running.
    Stopped,
}

/// Shows the icon until the app is told to quit. `open` opens the page at
/// once.
pub fn run(
    first: &First,
    local: &Local,
    mut status: Receiver<LinkStatus>,
    dir: &Path,
    open: bool,
) -> Result<(), Box<dyn Error>> {
    let now = status.borrow_and_update().clone();
    let state = MenuItem::new(text::status(&now), false, None);
    let page = MenuItem::new("Open Rollcall Connector", true, None);
    let start = CheckMenuItem::new("Start when I sign in", true, startup::is_on(&APP), None);
    let log = MenuItem::new("Open the log", true, None);
    let latest = MenuItem::new("Get the latest version", true, None);
    let quit = MenuItem::new("Quit", true, None);
    let menu = Menu::with_items(&[
        &state,
        &PredefinedMenuItem::separator(),
        &page,
        &start,
        &log,
        &latest,
        &PredefinedMenuItem::separator(),
        &quit,
    ])?;
    let icons = Icons::load()?;
    let tray = Tray::show(first, menu, icons.look(&now))?;
    let tell = tray.teller();
    std::thread::Builder::new()
        .name("status".into())
        .spawn(move || follow(status, &tell))?;

    let show = || {
        if !shell::open(&local.open_url()) {
            shell::message(
                &APP,
                "The page couldn't be opened. Is there a default browser?",
            );
        }
    };
    if open {
        show();
    }
    let ended = tray.run(|event| {
        match event {
            Event::Asked(Asked::Open) => {
                show();
                first.opened();
            }
            Event::Clicked => show(),
            Event::Asked(Asked::Quit) => return ControlFlow::Break(Ok(())),
            Event::App(Told::Status(now)) => {
                state.set_text(text::status(&now));
                return ControlFlow::Continue(Some(icons.look(&now)));
            }
            Event::App(Told::Stopped) => {
                return ControlFlow::Break(Err(
                    "A part of it stopped working. The log says more.".into()
                ));
            }
            Event::Menu(event) if event.id == page.id() => show(),
            Event::Menu(event) if event.id == start.id() => {
                // Windows has already changed the tick.
                if let Err(error) = startup::set(&APP, start.is_checked()) {
                    tracing::warn!(%error, "starting at sign-in couldn't be changed");
                    shell::message(&APP, &format!("That couldn't be changed: {error}"));
                }
                start.set_checked(startup::is_on(&APP));
            }
            Event::Menu(event) if event.id == log.id() => {
                let log = dir.join(log_file::FILE);
                if !shell::open(&log.to_string_lossy()) {
                    shell::message(
                        &APP,
                        &format!("The log couldn't be opened. It is {}.", log.display()),
                    );
                }
            }
            Event::Menu(event) if event.id == latest.id() => {
                if !shell::open(LATEST) {
                    shell::message(
                        &APP,
                        &format!("The page couldn't be opened. It is {LATEST}"),
                    );
                }
            }
            Event::Menu(event) if event.id == quit.id() => return ControlFlow::Break(Ok(())),
            Event::Menu(_) => {}
        }
        ControlFlow::Continue(None)
    });
    ended.unwrap_or(Ok(()))
}

/// Tells of each change of the status, until the connector stops.
fn follow(mut status: Receiver<LinkStatus>, tell: &Tell<Told>) {
    let Ok(runtime) = tokio::runtime::Builder::new_current_thread().build() else {
        return;
    };
    runtime.block_on(async {
        while status.changed().await.is_ok() {
            let now = status.borrow_and_update().clone();
            tell.tell(Told::Status(now));
        }
        tell.tell(Told::Stopped);
    });
}

struct Icons {
    connected: Icon,
    not_connected: Icon,
}

impl Icons {
    fn load() -> Result<Icons, BadIcon> {
        Ok(Icons {
            connected: Icon::from_resource(CONNECTED, None)?,
            not_connected: Icon::from_resource(NOT_CONNECTED, None)?,
        })
    }

    fn look(&self, status: &LinkStatus) -> Look {
        let icon = match status {
            LinkStatus::Connected { .. } => &self.connected,
            _ => &self.not_connected,
        };
        Look {
            tooltip: text::tooltip(status),
            icon: icon.clone(),
        }
    }
}
