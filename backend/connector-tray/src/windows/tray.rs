//! The icon near the clock and its menu, on the thread that calls
//! [`run`].

use super::instance::{Asked, First};
use super::{shell, startup};
use crate::{log_file, text};
use rollcall_connector::link::LinkStatus;
use rollcall_connector::web::Local;
use std::error::Error;
use std::path::Path;
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};
use tokio::sync::watch::Receiver;
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetMessageW, KillTimer, MSG, PM_NOREMOVE, PeekMessageW, PostThreadMessageW,
    SetTimer, TranslateMessage, WM_APP,
};

/// The icons' numbers in build.rs.
const CONNECTED: u16 = 1;
const NOT_CONNECTED: u16 = 2;
/// Where the newest version is, and how to install it.
const LATEST: &str = "https://docs.rollcallapp.dev/connector/";
/// How long until an icon Windows didn't take is tried again.
const TRY_AGAIN: Duration = Duration::from_secs(3);

enum Event {
    Asked(Asked),
    Menu(MenuEvent),
    Clicked,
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
    // SAFETY: neither has a condition. The second makes this thread's
    // message queue, so that nothing posted to it from here on is lost.
    let thread = unsafe {
        let mut msg: MSG = std::mem::zeroed();
        PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_NOREMOVE);
        GetCurrentThreadId()
    };
    let (events, asked) = mpsc::channel();
    // Whatever happens elsewhere goes in the channel, and a message wakes
    // the loop below to look.
    let tell = move |event: Event| {
        if events.send(event).is_ok() {
            // SAFETY: a thread that is gone makes this fail, no more.
            unsafe { PostThreadMessageW(thread, WM_APP, 0, 0) };
        }
    };

    let now = status.borrow_and_update().clone();
    let state = MenuItem::new(text::status(&now), false, None);
    let page = MenuItem::new("Open Rollcall Connector", true, None);
    let start = CheckMenuItem::new("Start when I sign in", true, startup::is_on(), None);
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
    let icon = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .with_tooltip(text::tooltip(&now))
        .with_icon(icons.of(&now))
        .build()?;

    MenuEvent::set_event_handler(Some({
        let tell = tell.clone();
        Arc::new(move |event| tell(Event::Menu(event)))
    }));
    TrayIconEvent::set_event_handler(Some({
        let tell = tell.clone();
        move |event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                tell(Event::Clicked);
            }
        }
    }));
    first.listen({
        let tell = tell.clone();
        move |asked| tell(Event::Asked(asked))
    })?;
    std::thread::Builder::new()
        .name("status".into())
        .spawn(move || follow(status, tell))?;

    let show = || {
        if !shell::open(&local.open_url()) {
            shell::message("The page couldn't be opened. Is there a default browser?");
        }
    };
    if open {
        show();
    }
    // The first of a double-click's two clicks opens the page.
    // SAFETY: it has no condition.
    let double_click = Duration::from_millis(unsafe { GetDoubleClickTime() }.into());
    let mut clicked: Option<Instant> = None;
    // What the icon doesn't show yet, and the timer that wakes the loop to
    // try again. Windows takes no change while there is no taskbar: early
    // in a sign-in, or while Explorer starts again.
    let mut unshown: Option<LinkStatus> = None;
    let mut timer = 0;
    // SAFETY: `msg` is this thread's own, written by each call before the
    // next ones read it.
    let mut msg: MSG = unsafe { std::mem::zeroed() };
    while unsafe { GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) } > 0 {
        unsafe {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        for event in asked.try_iter() {
            match event {
                Event::Asked(Asked::Open) => {
                    show();
                    first.opened();
                }
                Event::Clicked => {
                    if clicked.is_none_or(|at| at.elapsed() > double_click) {
                        clicked = Some(Instant::now());
                        show();
                    }
                }
                Event::Asked(Asked::Quit) => return Ok(()),
                Event::Status(now) => {
                    state.set_text(text::status(&now));
                    unshown = Some(now);
                }
                Event::Stopped => {
                    return Err("A part of it stopped working. The log says more.".into());
                }
                Event::Menu(event) if event.id == page.id() => show(),
                Event::Menu(event) if event.id == start.id() => {
                    // Windows has already changed the tick.
                    if let Err(error) = startup::set(start.is_checked()) {
                        tracing::warn!(%error, "starting at sign-in couldn't be changed");
                        shell::message(&format!("That couldn't be changed: {error}"));
                    }
                    start.set_checked(startup::is_on());
                }
                Event::Menu(event) if event.id == log.id() => {
                    let log = dir.join(log_file::FILE);
                    if !shell::open(&log.to_string_lossy()) {
                        shell::message(&format!(
                            "The log couldn't be opened. It is {}.",
                            log.display()
                        ));
                    }
                }
                Event::Menu(event) if event.id == latest.id() => {
                    if !shell::open(LATEST) {
                        shell::message(&format!("The page couldn't be opened. It is {LATEST}"));
                    }
                }
                Event::Menu(event) if event.id == quit.id() => return Ok(()),
                Event::Menu(_) => {}
            }
        }
        if let Some(now) = &unshown {
            // SAFETY: the timer is this thread's own, and has no window.
            unsafe { KillTimer(std::ptr::null_mut(), timer) };
            if let Err(error) = change(&icon, &icons, now) {
                if timer == 0 {
                    tracing::info!(%error, "Windows can't change the icon yet; trying again");
                }
                let wait = TRY_AGAIN.as_millis() as u32;
                // SAFETY: as above.
                timer = unsafe { SetTimer(std::ptr::null_mut(), 0, wait, None) };
            } else {
                (unshown, timer) = (None, 0);
            }
        }
    }
    Ok(())
}

/// Tells of each change of the status, until the connector stops.
fn follow(mut status: Receiver<LinkStatus>, tell: impl Fn(Event)) {
    let Ok(runtime) = tokio::runtime::Builder::new_current_thread().build() else {
        return;
    };
    runtime.block_on(async {
        while status.changed().await.is_ok() {
            let now = status.borrow_and_update().clone();
            tell(Event::Status(now));
        }
        tell(Event::Stopped);
    });
}

/// Has the icon show `now`.
fn change(icon: &TrayIcon, icons: &Icons, now: &LinkStatus) -> tray_icon::Result<()> {
    icon.set_tooltip(Some(text::tooltip(now)))?;
    icon.set_icon(Some(icons.of(now)))
}

struct Icons {
    connected: Icon,
    not_connected: Icon,
}

impl Icons {
    fn load() -> Result<Icons, tray_icon::BadIcon> {
        Ok(Icons {
            connected: Icon::from_resource(CONNECTED, None)?,
            not_connected: Icon::from_resource(NOT_CONNECTED, None)?,
        })
    }

    fn of(&self, status: &LinkStatus) -> Icon {
        match status {
            LinkStatus::Connected { .. } => self.connected.clone(),
            _ => self.not_connected.clone(),
        }
    }
}
