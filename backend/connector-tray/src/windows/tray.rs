//! The icon near the clock and its menu, on the thread that calls
//! [`run`].

use super::instance::{Asked, First};
use super::{shell, startup};
use crate::{log_file, text};
use rollcall_helper::link::LinkStatus;
use rollcall_helper::web::Local;
use std::error::Error;
use std::path::Path;
use std::sync::{Arc, mpsc};
use tokio::sync::watch::Receiver;
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetMessageW, MSG, PM_NOREMOVE, PeekMessageW, PostThreadMessageW,
    TranslateMessage, WM_APP,
};

/// The icons' numbers in build.rs.
const CONNECTED: u16 = 1;
const NOT_CONNECTED: u16 = 2;
/// Where the newest version is, and how to install it.
const LATEST: &str = "https://docs.rollcallapp.dev/helper/";

enum Event {
    Asked(Asked),
    Menu(MenuEvent),
    Clicked,
    Status(LinkStatus),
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
    let icon = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .with_tooltip(text::tooltip(&now))
        .with_icon(icon_for(&now)?)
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
                Event::Asked(Asked::Open) | Event::Clicked => show(),
                Event::Asked(Asked::Quit) => return Ok(()),
                Event::Status(now) => {
                    state.set_text(text::status(&now));
                    icon.set_tooltip(Some(text::tooltip(&now)))?;
                    icon.set_icon(Some(icon_for(&now)?))?;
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
                    shell::open(&dir.join(log_file::FILE).to_string_lossy());
                }
                Event::Menu(event) if event.id == latest.id() => {
                    shell::open(LATEST);
                }
                Event::Menu(event) if event.id == quit.id() => return Ok(()),
                Event::Menu(_) => {}
            }
        }
    }
    Ok(())
}

/// Tells of each change of the status, until the helper stops.
fn follow(mut status: Receiver<LinkStatus>, tell: impl Fn(Event)) {
    let Ok(runtime) = tokio::runtime::Builder::new_current_thread().build() else {
        return;
    };
    runtime.block_on(async {
        while status.changed().await.is_ok() {
            let now = status.borrow_and_update().clone();
            tell(Event::Status(now));
        }
    });
}

fn icon_for(status: &LinkStatus) -> Result<Icon, tray_icon::BadIcon> {
    let which = match status {
        LinkStatus::Connected { .. } => CONNECTED,
        _ => NOT_CONNECTED,
    };
    Icon::from_resource(which, None)
}
