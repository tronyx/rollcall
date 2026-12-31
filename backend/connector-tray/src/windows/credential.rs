//! The connector's key for Rollcall in Windows Credential Manager, where only
//! this user's own programs can read it.

use rollcall_connector::state::{KeyStore, StateError};
use rollcall_windows_app::wide;
use std::io;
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

    fn clear(&self) -> Result<(), StateError> {
        let name = wide(&self.name);
        // SAFETY: `name` ends in a zero.
        if unsafe { CredDeleteW(name.as_ptr(), CRED_TYPE_GENERIC, 0) } == 0 && !not_there() {
            return Err(failed("removed from Credential Manager"));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_goes_in_and_comes_out() {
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
}
