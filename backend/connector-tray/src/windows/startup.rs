//! Starting when the user signs in: a value under this user's `Run` key,
//! the one the installer writes too. Task Manager and Settings turn it off
//! in a key of their own, and leave that value.

use super::wide;
use std::io;
use windows_sys::Win32::Foundation::ERROR_FILE_NOT_FOUND;
use windows_sys::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_ROUTINE_FLAGS, REG_SZ, RRF_RT_REG_BINARY, RRF_RT_REG_SZ,
    RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
};

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
/// What Task Manager and Settings say of each value there.
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
/// More than any path has, in bytes.
const LONGEST: usize = 128 * 1024;

/// Whether Windows starts this program, not another copy of it, at sign-in.
pub fn is_on() -> bool {
    command().is_ok_and(|command| on(RUN, APPROVED, &command))
}

/// Turns it on, for the program that is running, or off.
pub fn set(on: bool) -> io::Result<()> {
    if on {
        // Without a word there, it is on.
        put(APPROVED, None)?;
    }
    put(RUN, if on { Some(command()?) } else { None })
}

fn command() -> io::Result<String> {
    let exe = std::env::current_exe()?;
    Ok(crate::text::startup_command(&exe.to_string_lossy()))
}

fn on(run: &str, approved: &str, command: &str) -> bool {
    let command: Vec<u8> = wide(command)
        .into_iter()
        .flat_map(u16::to_le_bytes)
        .collect();
    // The first byte is odd when the user turned it off there.
    let off = get(approved, RRF_RT_REG_BINARY)
        .is_some_and(|value| value.first().is_some_and(|first| first % 2 == 1));
    !off && get(run, RRF_RT_REG_SZ) == Some(command)
}

/// The app's value under `key`, a text with its zero.
fn get(key: &str, kind: REG_ROUTINE_FLAGS) -> Option<Vec<u8>> {
    let (key, name) = (wide(key), wide(crate::text::NAME));
    let mut value = vec![0u8; LONGEST];
    let mut length = value.len() as u32;
    // SAFETY: both names end in a zero, and `length` is what `value` holds.
    let found = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            kind,
            std::ptr::null_mut(),
            value.as_mut_ptr().cast(),
            &mut length,
        )
    };
    value.truncate(length as usize);
    (found == 0).then_some(value)
}

fn put(key: &str, command: Option<String>) -> io::Result<()> {
    let (key, name) = (wide(key), wide(crate::text::NAME));
    let done = match command {
        Some(command) => {
            let command = wide(&command);
            // SAFETY: the names end in a zero, and the length is the text's
            // in bytes, its zero included.
            unsafe {
                RegSetKeyValueW(
                    HKEY_CURRENT_USER,
                    key.as_ptr(),
                    name.as_ptr(),
                    REG_SZ,
                    command.as_ptr().cast(),
                    (command.len() * 2) as u32,
                )
            }
        }
        // SAFETY: both names end in a zero.
        None => match unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr()) }
        {
            ERROR_FILE_NOT_FOUND => 0,
            other => other,
        },
    };
    if done == 0 {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(done as i32))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::System::Registry::{REG_BINARY, RegDeleteTreeW};

    #[test]
    fn on_and_off() {
        // A key of its own: never the user's `Run`.
        let key = format!(r"Software\Rollcall-Connector-test-{}", std::process::id());
        let (run, approved) = (format!(r"{key}\Run"), format!(r"{key}\Approved"));
        let is_on = || on(&run, &approved, "one");
        assert!(!is_on());
        put(&run, None).unwrap();
        put(&run, Some("one".into())).unwrap();
        assert!(is_on());
        // Another copy of the program doesn't count.
        assert!(!on(&run, &approved, "two"));

        // Turned off, and on again, in Task Manager.
        let says = |first: u8| {
            let (key, name) = (wide(&approved), wide(crate::text::NAME));
            let value = [first, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
            // SAFETY: the names end in a zero, and the length is the value's.
            let done = unsafe {
                RegSetKeyValueW(
                    HKEY_CURRENT_USER,
                    key.as_ptr(),
                    name.as_ptr(),
                    REG_BINARY,
                    value.as_ptr().cast(),
                    value.len() as u32,
                )
            };
            assert_eq!(done, 0);
        };
        says(3);
        assert!(!is_on());
        says(2);
        assert!(is_on());
        says(3);
        put(&approved, None).unwrap();
        assert!(is_on());

        put(&run, None).unwrap();
        assert!(!is_on());
        let key = wide(&key);
        // SAFETY: the name ends in a zero.
        unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, key.as_ptr()) };
    }
}
