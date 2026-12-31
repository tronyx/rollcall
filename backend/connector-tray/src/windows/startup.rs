//! Starting when the user signs in: a value under this user's `Run` key,
//! the one the installer writes too.

use super::wide;
use std::io;
use windows_sys::Win32::Foundation::ERROR_FILE_NOT_FOUND;
use windows_sys::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
};

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

pub fn is_on() -> bool {
    on(RUN)
}

/// Turns it on, for the program that is running, or off.
pub fn set(on: bool) -> io::Result<()> {
    let exe = std::env::current_exe()?;
    put(
        RUN,
        on.then(|| crate::text::startup_command(&exe.to_string_lossy())),
    )
}

fn on(key: &str) -> bool {
    let (key, name) = (wide(key), wide(crate::text::NAME));
    // SAFETY: both names end in a zero; nothing is asked to be written.
    let found = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    found == 0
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
    use windows_sys::Win32::System::Registry::RegDeleteTreeW;

    #[test]
    fn on_and_off() {
        // A key of its own: never the user's `Run`.
        let key = format!(r"Software\Rollcall-Connector-test-{}", std::process::id());
        assert!(!on(&key));
        put(&key, None).unwrap();
        put(&key, Some("one".into())).unwrap();
        assert!(on(&key));
        put(&key, None).unwrap();
        assert!(!on(&key));
        let key = wide(&key);
        // SAFETY: the name ends in a zero.
        unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, key.as_ptr()) };
    }
}
