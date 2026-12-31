//! Opening things, and saying that something went wrong.

use super::wide;
use std::ptr::null;
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    MB_ICONERROR, MB_OK, MB_SETFOREGROUND, MessageBoxW, SW_SHOWNORMAL,
};

/// Opens a file or a web address with whatever the user opens it with.
/// Whether Windows did. What it was is never logged: the page's address
/// has a code in it.
pub fn open(what: &str) -> bool {
    let (verb, what) = (wide("open"), wide(what));
    // SAFETY: both texts end in a zero, and the rest may be null.
    let done = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            what.as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        )
    };
    // More than 32 is success.
    done as usize > 32
}

/// Says `text` in a window, and waits until it is closed.
pub fn message(text: &str) {
    let (text, title) = (wide(text), wide(crate::text::NAME));
    // SAFETY: both texts end in a zero.
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            text.as_ptr(),
            title.as_ptr(),
            MB_OK | MB_ICONERROR | MB_SETFOREGROUND,
        )
    };
}
