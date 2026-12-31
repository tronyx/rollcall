//! The connector's key for Rollcall in Windows Credential Manager, where only
//! this user's own programs can read it.

use rollcall_connector::state::{KeyStore, StateError};
use rollcall_windows_app::wide;
use std::io;
use std::time::Duration;
use windows_sys::Win32::Foundation::ERROR_NOT_FOUND;
use windows_sys::Win32::Security::Credentials::{
    CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW, CredDeleteW, CredFree, CredReadW,
    CredWriteW,
};

pub struct Credential {
    /// What it is called in Credential Manager.
    name: String,
}

impl Credential {
    pub fn new() -> Credential {
        Credential {
            name: crate::text::NAME.to_owned(),
        }
    }

    /// One of a test's own, never the app's.
    #[cfg(test)]
    pub fn named(name: &str) -> Credential {
        Credential {
            name: name.to_owned(),
        }
    }
}

fn failed(action: &'static str) -> StateError {
    StateError::KeyStore {
        action,
        reason: io::Error::last_os_error().to_string(),
    }
}

fn not_there() -> bool {
    io::Error::last_os_error().raw_os_error() == Some(ERROR_NOT_FOUND as i32)
}

/// How often a change is made again when it didn't stay, and how long another
/// program gets to undo it before that is checked.
const TRIES: u32 = 20;
const SETTLE: Duration = Duration::from_millis(50);

/// Makes a change until `read` gives `want`. When two programs change
/// Credential Manager at the same moment, Windows can drop one of the changes
/// and still say it was made: a key that was removed is then there again.
fn until_it_stays(
    action: &'static str,
    want: Option<&str>,
    change: impl Fn() -> Result<(), StateError>,
    read: impl Fn() -> Result<Option<String>, StateError>,
) -> Result<(), StateError> {
    for _ in 0..TRIES {
        change()?;
        std::thread::sleep(SETTLE);
        if read()?.as_deref() == want {
            return Ok(());
        }
    }
    Err(StateError::KeyStore {
        action,
        reason: "another program keeps changing Credential Manager".to_owned(),
    })
}

impl Credential {
    fn write(&self, key: &str) -> Result<(), StateError> {
        let mut name = wide(&self.name);
        let mut user = wide("connector");
        let mut blob = key.as_bytes().to_vec();
        // SAFETY: a credential of all zeros is a valid one (null pointers).
        let mut credential: CREDENTIALW = unsafe { std::mem::zeroed() };
        credential.Type = CRED_TYPE_GENERIC;
        credential.TargetName = name.as_mut_ptr();
        credential.UserName = user.as_mut_ptr();
        credential.CredentialBlobSize = blob.len() as u32;
        credential.CredentialBlob = blob.as_mut_ptr();
        // On this computer only: it isn't copied to others with the user's
        // profile.
        credential.Persist = CRED_PERSIST_LOCAL_MACHINE;
        // SAFETY: every pointer in it is to something that outlives the call.
        if unsafe { CredWriteW(&credential, 0) } == 0 {
            return Err(failed("kept in Credential Manager"));
        }
        Ok(())
    }

    fn delete(&self) -> Result<(), StateError> {
        let name = wide(&self.name);
        // SAFETY: `name` ends in a zero.
        if unsafe { CredDeleteW(name.as_ptr(), CRED_TYPE_GENERIC, 0) } == 0 && !not_there() {
            return Err(failed("removed from Credential Manager"));
        }
        Ok(())
    }
}

impl KeyStore for Credential {
    fn place(&self) -> String {
        format!("{} in Credential Manager", self.name)
    }

    fn get(&self) -> Result<Option<String>, StateError> {
        let name = wide(&self.name);
        let mut found: *mut CREDENTIALW = std::ptr::null_mut();
        // SAFETY: `name` ends in a zero and `found` is somewhere to write to.
        if unsafe { CredReadW(name.as_ptr(), CRED_TYPE_GENERIC, 0, &mut found) } == 0 {
            return if not_there() {
                Ok(None)
            } else {
                Err(failed("read from Credential Manager"))
            };
        }
        // SAFETY: the call succeeded, so `found` is a credential whose blob
        // is as long as it says, until it is freed, which is after the copy.
        let bytes = unsafe {
            let credential = &*found;
            let bytes = if credential.CredentialBlobSize == 0 {
                Vec::new()
            } else {
                std::slice::from_raw_parts(
                    credential.CredentialBlob,
                    credential.CredentialBlobSize as usize,
                )
                .to_vec()
            };
            CredFree(found.cast());
            bytes
        };
        // What isn't text is no key: the connector is then not paired.
        Ok(Some(String::from_utf8_lossy(&bytes).into_owned()))
    }

    fn set(&self, key: &str) -> Result<(), StateError> {
        until_it_stays(
            "kept in Credential Manager",
            Some(key),
            || self.write(key),
            || self.get(),
        )
    }

    fn clear(&self) -> Result<(), StateError> {
        until_it_stays(
            "removed from Credential Manager",
            None,
            || self.delete(),
            || self.get(),
        )
    }
}

/// Tests change the real Credential Manager one at a time, or Windows drops
/// some of their changes (see `until_it_stays`).
#[cfg(test)]
pub fn one_at_a_time() -> std::sync::MutexGuard<'static, ()> {
    static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());
    TURN.lock().unwrap_or_else(|failed| failed.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_goes_in_and_comes_out() {
        let _turn = one_at_a_time();
        // A name of its own: never the app's.
        let kept = Credential::named(&format!("Rollcall Connector test {}", std::process::id()));
        assert_eq!(kept.get().unwrap(), None);
        kept.clear().unwrap();
        kept.set("first").unwrap();
        kept.set("second").unwrap();
        assert_eq!(kept.get().unwrap().as_deref(), Some("second"));
        kept.clear().unwrap();
        assert_eq!(kept.get().unwrap(), None);
    }

    /// Removes a key that comes back after each of the first `times` removals,
    /// as when another program saves something: the outcome, and the tries.
    fn remove_with_undone(times: u32) -> (Result<(), StateError>, u32) {
        let tries = std::cell::Cell::new(0);
        let removed = until_it_stays(
            "removed",
            None,
            || {
                tries.set(tries.get() + 1);
                Ok(())
            },
            || Ok((tries.get() <= times).then(|| "key".to_owned())),
        );
        (removed, tries.get())
    }

    #[test]
    fn a_change_that_did_not_stay_is_made_again() {
        let (removed, tries) = remove_with_undone(2);
        assert!(removed.is_ok());
        assert_eq!(tries, 3);
    }

    #[test]
    fn a_change_that_never_stays_is_an_error() {
        let (removed, tries) = remove_with_undone(TRIES);
        assert!(removed.is_err());
        assert_eq!(tries, TRIES);
    }
}
