//! Opening things, running something as an administrator, and saying that
//! something went wrong.

use crate::{App, wide};
use std::io;
use std::path::Path;
use std::ptr::null;
use windows_sys::Win32::Foundation::{CloseHandle, ERROR_CANCELLED, WAIT_OBJECT_0};
use windows_sys::Win32::System::Threading::{GetExitCodeProcess, INFINITE, WaitForSingleObject};
use windows_sys::Win32::UI::Shell::{
    SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW, ShellExecuteW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    IDYES, MB_ICONERROR, MB_ICONINFORMATION, MB_ICONQUESTION, MB_OK, MB_SETFOREGROUND, MB_YESNO,
    MESSAGEBOX_RESULT, MESSAGEBOX_STYLE, MessageBoxW, SW_SHOWNORMAL,
};

/// Opens a file or a web address with whatever the user opens it with.
/// Whether Windows did. What it was is never logged: a page's address can
/// have a code in it.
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

/// Says that something went wrong in a window of the app's, and waits until
/// it is closed.
pub fn message(app: &App, text: &str) {
    window(app, text, MB_OK | MB_ICONERROR);
}

/// The same for something that didn't go wrong.
pub fn tell(app: &App, text: &str) {
    window(app, text, MB_OK | MB_ICONINFORMATION);
}

/// Asks a question. True for Yes.
pub fn ask(app: &App, text: &str) -> bool {
    window(app, text, MB_YESNO | MB_ICONQUESTION) == IDYES
}

fn window(app: &App, text: &str, kind: MESSAGEBOX_STYLE) -> MESSAGEBOX_RESULT {
    let (text, title) = (wide(text), wide(app.name));
    // SAFETY: both texts end in a zero.
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            text.as_ptr(),
            title.as_ptr(),
            kind | MB_SETFOREGROUND,
        )
    }
}

/// Runs `exe` as an administrator, which Windows asks the user about, waits
/// until it ends and gives its exit code. A user who says No is an error of
/// its own: see [`said_no`].
///
/// Other programs of this user can read the arguments: never put a secret
/// there.
pub fn run_elevated(exe: &Path, args: &[&str]) -> io::Result<u32> {
    let verb = wide("runas");
    let file = wide(
        exe.to_str()
            .ok_or_else(|| io::Error::other("a program with an odd path"))?,
    );
    let args = wide(&command_line(args));
    // SAFETY: zeros are a valid value of each of its fields.
    let mut info: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
    info.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
    info.fMask = SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC;
    info.lpVerb = verb.as_ptr();
    info.lpFile = file.as_ptr();
    info.lpParameters = args.as_ptr();
    // It may have something to say.
    info.nShow = SW_SHOWNORMAL;
    // SAFETY: the texts end in a zero and live until the call is over.
    if unsafe { ShellExecuteExW(&mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    if info.hProcess.is_null() {
        return Err(io::Error::other("Windows didn't say how it went"));
    }
    let mut code = 0;
    // SAFETY: the process's handle is this function's to use and to close.
    unsafe {
        let ended = WaitForSingleObject(info.hProcess, INFINITE) == WAIT_OBJECT_0
            && GetExitCodeProcess(info.hProcess, &mut code) != 0;
        let error = io::Error::last_os_error();
        CloseHandle(info.hProcess);
        if ended { Ok(code) } else { Err(error) }
    }
}

/// Whether [`run_elevated`] failed because the user said No.
pub fn said_no(error: &io::Error) -> bool {
    error.raw_os_error() == Some(ERROR_CANCELLED as i32)
}

/// One text of `args`, which the program that is started reads as the same
/// arguments again (the rules of `CommandLineToArgvW`, which Rust's own
/// `std::env::args` follows).
pub(crate) fn command_line(args: &[&str]) -> String {
    let mut line = String::new();
    for arg in args {
        if !line.is_empty() {
            line.push(' ');
        }
        if !arg.is_empty() && !arg.contains([' ', '\t', '\n', '\x0b', '"']) {
            line.push_str(arg);
            continue;
        }
        line.push('"');
        let mut backslashes = 0;
        for c in arg.chars() {
            match c {
                '\\' => backslashes += 1,
                // Each one before a quote counts double, and one more is
                // for the quote itself.
                '"' => {
                    line.extend(std::iter::repeat_n('\\', backslashes + 1));
                    backslashes = 0;
                }
                _ => backslashes = 0,
            }
            line.push(c);
        }
        // The closing quote.
        line.extend(std::iter::repeat_n('\\', backslashes));
        line.push('"');
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::UI::Shell::CommandLineToArgvW;

    /// The arguments Windows itself reads in `line`.
    fn read(line: &str) -> Vec<String> {
        // The first is the program, which has rules of its own.
        let line = wide(&format!("program.exe {line}"));
        let mut count = 0;
        // SAFETY: `line` ends in a zero. What comes back is `count` texts
        // that each end in one, freed once they are copied.
        unsafe {
            let args = CommandLineToArgvW(line.as_ptr(), &mut count);
            assert!(!args.is_null());
            let read = (1..count as usize)
                .map(|i| {
                    let arg = *args.add(i);
                    let length = (0..).take_while(|&n| *arg.add(n) != 0).count();
                    String::from_utf16(std::slice::from_raw_parts(arg, length)).unwrap()
                })
                .collect();
            LocalFree(args.cast());
            read
        }
    }

    #[test]
    fn a_path_with_spaces_is_one_argument() {
        assert_eq!(
            command_line(&["--data", r"C:\Program Data\Rollcall\", "on"]),
            r#"--data "C:\Program Data\Rollcall\\" on"#
        );
    }

    #[test]
    fn arguments_are_read_as_they_were_given() {
        for args in [
            &["service", "phone", "on"][..],
            &[r"C:\Program Files\Rollcall\rollcall.exe", "--background"],
            &["", "after an empty one"],
            &[r"C:\ends in a backslash\", "next"],
            &[r#"a "quoted" word"#, r#"back\"slash"#, r#"two\\"slashes"#],
            &["tab\there", r"\\server\share", r"plain\"],
        ] {
            assert_eq!(read(&command_line(args)), args, "{args:?}");
        }
    }
}
