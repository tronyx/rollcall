//! The icon near the clock, on the thread that makes it: its clicks and its
//! menu, what other threads tell it, and Windows' message loop.

use crate::instance::{Asked, First};
use std::error::Error;
use std::ops::ControlFlow;
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};
use tray_icon::menu::{Menu, MenuEvent};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetMessageW, KillTimer, MSG, PM_NOREMOVE, PeekMessageW, PostThreadMessageW,
    SetTimer, TranslateMessage, WM_APP,
};

/// How long until an icon Windows didn't take is tried again.
const TRY_AGAIN: Duration = Duration::from_secs(3);

/// What the icon hears of. `T` is what the app itself tells it.
pub enum Event<T> {
    /// A later start of the app asked for this.
    Asked(Asked),
    /// Something in the menu was chosen.
    Menu(MenuEvent),
    /// The icon was clicked, once also for a double-click.
    Clicked,
    /// The app's own, from [`Tell`].
    App(T),
}

/// How the icon looks.
pub struct Look {
    /// Windows keeps 127 characters of it.
    pub tooltip: String,
    pub icon: Icon,
}

/// Tells the icon something, from any thread.
pub struct Tell<T> {
    events: mpsc::Sender<Event<T>>,
    thread: u32,
}

impl<T> Clone for Tell<T> {
    fn clone(&self) -> Tell<T> {
        Tell {
            events: self.events.clone(),
            thread: self.thread,
        }
    }
}

impl<T> Tell<T> {
    pub fn tell(&self, what: T) {
        self.event(Event::App(what));
    }

    /// What happens elsewhere goes in the channel, and a message wakes the
    /// loop to look.
    fn event(&self, event: Event<T>) {
        if self.events.send(event).is_ok() {
            // SAFETY: a thread that is gone makes this fail, no more.
            unsafe { PostThreadMessageW(self.thread, WM_APP, 0, 0) };
        }
    }
}

/// An icon that is shown for as long as this is kept.
pub struct Tray<T> {
    icon: TrayIcon,
    tell: Tell<T>,
    events: mpsc::Receiver<Event<T>>,
}

impl<T: Send + 'static> Tray<T> {
    /// Shows the icon. It hears of everything from here on, and answers in
    /// [`run`](Tray::run), which must be called on the same thread.
    pub fn show(first: &First, menu: Menu, look: Look) -> Result<Tray<T>, Box<dyn Error>> {
        // SAFETY: neither has a condition. The first makes this thread's
        // message queue, so that nothing posted to it from here on is lost.
        let thread = unsafe {
            let mut msg: MSG = std::mem::zeroed();
            PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_NOREMOVE);
            GetCurrentThreadId()
        };
        let (sender, events) = mpsc::channel();
        let tell = Tell {
            events: sender,
            thread,
        };
        let icon = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .with_tooltip(look.tooltip)
            .with_icon(look.icon)
            .build()?;
        MenuEvent::set_event_handler(Some({
            let tell = tell.clone();
            Arc::new(move |event| tell.event(Event::Menu(event)))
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
                    tell.event(Event::Clicked);
                }
            }
        }));
        first.listen({
            let tell = tell.clone();
            move |asked| tell.event(Event::Asked(asked))
        })?;
        Ok(Tray { icon, tell, events })
    }

    pub fn teller(&self) -> Tell<T> {
        self.tell.clone()
    }

    /// Calls `on` for each event until it says to stop. A look that it
    /// gives back is what the icon shows from then on.
    pub fn run<R>(self, mut on: impl FnMut(Event<T>) -> ControlFlow<R, Option<Look>>) -> Option<R> {
        // The first of a double-click's two clicks counts.
        // SAFETY: it has no condition.
        let double_click = Duration::from_millis(unsafe { GetDoubleClickTime() }.into());
        let mut clicked: Option<Instant> = None;
        // What the icon doesn't show yet, and the timer that wakes the loop
        // to try again. Windows takes no change while there is no taskbar:
        // early in a sign-in, or while Explorer starts again.
        let mut unshown: Option<Look> = None;
        let mut timer = 0;
        // SAFETY: `msg` is this thread's own, written by each call before
        // the next ones read it.
        let mut msg: MSG = unsafe { std::mem::zeroed() };
        while unsafe { GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) } > 0 {
            unsafe {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            for event in self.events.try_iter() {
                if matches!(event, Event::Clicked) {
                    if clicked.is_some_and(|at| at.elapsed() <= double_click) {
                        continue;
                    }
                    clicked = Some(Instant::now());
                }
                match on(event) {
                    ControlFlow::Break(result) => return Some(result),
                    ControlFlow::Continue(Some(look)) => unshown = Some(look),
                    ControlFlow::Continue(None) => {}
                }
            }
            if let Some(look) = &unshown {
                // SAFETY: the timer is this thread's own, and has no window.
                unsafe { KillTimer(std::ptr::null_mut(), timer) };
                if let Err(error) = change(&self.icon, look) {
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
        None
    }
}

fn change(icon: &TrayIcon, look: &Look) -> tray_icon::Result<()> {
    icon.set_tooltip(Some(&look.tooltip))?;
    icon.set_icon(Some(look.icon.clone()))
}
