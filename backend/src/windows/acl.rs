//! Who may read and change Rollcall's data folder.
//!
//! `%ProgramData%` is open to every user of the PC: each can read what is in
//! it, and make a folder of any name there before Rollcall does. So the
//! folder is made with its permissions from the first moment, and one that
//! is already there counts only if an administrator made it so.
//!
//! What is there already is only ever looked at, never given permissions:
//! the service can change most of the folder, and could have put a link
//! there to something it may not change itself.

use super::wide;
use anyhow::{Context, Result, bail};
use std::fs::File;
use std::io::{self, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle};
use std::path::Path;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{ERROR_ALREADY_EXISTS, INVALID_HANDLE_VALUE, LocalFree};
use windows_sys::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, GetSecurityInfo,
    SDDL_REVISION_1, SE_FILE_OBJECT,
};
use windows_sys::Win32::Security::{
    DACL_SECURITY_INFORMATION, GetSecurityDescriptorControl, LookupAccountNameW,
    OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID, SE_DACL_PROTECTED, SECURITY_ATTRIBUTES,
};
use windows_sys::Win32::Storage::FileSystem::{
    CREATE_NEW, CreateDirectoryW, CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_ATTRIBUTE_REPARSE_POINT,
    FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_GENERIC_WRITE, READ_CONTROL,
};

/// The Administrators group and Windows itself.
const ADMINISTRATORS: &str = "S-1-5-32-544";
const SYSTEM: &str = "S-1-5-18";

/// Windows and administrators may do everything, and nothing comes from the
/// folder above.
const BASE: &str = "O:BAG:BAD:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)";
/// "Modify": everything but the permissions and the owner.
const MODIFY: &str = "0x1301bf";
/// The same without deleting, for the folder itself: whoever may delete it
/// may also put another in its place.
const MODIFY_NOT_DELETE: &str = "0x1201bf";
const READ: &str = "0x1200a9";

/// The data folder: the service may change what is in it.
pub fn data(service: &str) -> String {
    format!("{BASE}(A;;{MODIFY_NOT_DELETE};;;{service})(A;OICIIO;{MODIFY};;;{service})")
}

/// The part of it that every user of the PC may read.
pub fn public(service: &str) -> String {
    format!("{}(A;OICI;{READ};;;BU)", data(service))
}

/// The settings: the service only reads them. Rollcall's commands run by an
/// administrator go by them too.
pub fn settings(service: &str) -> String {
    format!("O:BAG:BAD:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;{READ};;;{service})")
}

/// Permissions in memory that Windows made.
struct Descriptor(PSECURITY_DESCRIPTOR);

impl Descriptor {
    fn new(sddl: &str) -> io::Result<Descriptor> {
        let mut made = null_mut();
        // SAFETY: the text ends in a zero, and `made` is somewhere to write to.
        let ok = unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                wide(sddl).as_ptr(),
                SDDL_REVISION_1,
                &mut made,
                null_mut(),
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Descriptor(made))
    }

    fn attributes(&self) -> SECURITY_ATTRIBUTES {
        SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: self.0,
            bInheritHandle: 0,
        }
    }
}

impl Drop for Descriptor {
    fn drop(&mut self) {
        // SAFETY: Windows allocated it, for this to free.
        unsafe { LocalFree(self.0) };
    }
}

/// Makes the folder with these permissions, or checks the one that is there
/// ([`check`]). True when it was made.
pub fn folder(path: &Path, sddl: &str) -> Result<bool> {
    let permissions = Descriptor::new(sddl)?;
    // SAFETY: the path ends in a zero, and the permissions outlive the call.
    let made = unsafe { CreateDirectoryW(wide(path).as_ptr(), &permissions.attributes()) };
    if made != 0 {
        return Ok(true);
    }
    let error = io::Error::last_os_error();
    if error.raw_os_error() != Some(ERROR_ALREADY_EXISTS as i32) {
        return Err(error).with_context(|| format!("making the folder {}", path.display()));
    }
    check(path)?;
    Ok(false)
}

/// Makes the file, which must not be there, with these permissions.
pub fn file(path: &Path, sddl: &str, text: &str) -> Result<()> {
    let permissions = Descriptor::new(sddl)?;
    // SAFETY: the path ends in a zero, and the permissions outlive the call.
    let handle = unsafe {
        CreateFileW(
            wide(path).as_ptr(),
            FILE_GENERIC_WRITE,
            0,
            &permissions.attributes(),
            CREATE_NEW,
            FILE_ATTRIBUTE_NORMAL,
            null_mut(),
        )
    };
    let made = if handle == INVALID_HANDLE_VALUE {
        Err(io::Error::last_os_error())
    } else {
        // SAFETY: the handle is new, and this file's own from here on.
        unsafe { File::from_raw_handle(handle) }.write_all(text.as_bytes())
    };
    made.with_context(|| format!("writing {}", path.display()))
}

/// Whether Rollcall can trust what is there: it is no link to another place,
/// an administrator or Windows owns it, and it doesn't take permissions from
/// the folder above, where every user has some.
pub fn check(path: &Path) -> Result<()> {
    let opened = std::fs::OpenOptions::new()
        .access_mode(READ_CONTROL)
        // The link itself, and also a folder.
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)
        .with_context(|| format!("looking at {}", path.display()))?;
    use std::os::windows::fs::MetadataExt;
    let link = opened.metadata()?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0;
    let (owner, protected) = owner(&opened)?;
    if link || !protected || ![ADMINISTRATORS, SYSTEM].contains(&owner.as_str()) {
        bail!(
            "{} is there already, and Rollcall's installer didn't make it: another user of this \
             PC may have. Look at what is in it, then move or delete it and try again.",
            path.display()
        );
    }
    Ok(())
}

/// Who owns it, and whether its permissions are its own alone.
fn owner(file: &File) -> Result<(String, bool)> {
    let (mut owner, mut all): (PSID, PSECURITY_DESCRIPTOR) = (null_mut(), null_mut());
    // SAFETY: the file is open, and both are somewhere to write to. `owner`
    // points into `all`, which is freed after its last use.
    unsafe {
        let error = GetSecurityInfo(
            file.as_raw_handle(),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
            &mut owner,
            null_mut(),
            null_mut(),
            null_mut(),
            &mut all,
        );
        if error != 0 {
            return Err(io::Error::from_raw_os_error(error as i32).into());
        }
        let all = Descriptor(all);
        let (mut control, mut revision) = (0, 0);
        if GetSecurityDescriptorControl(all.0, &mut control, &mut revision) == 0 {
            return Err(io::Error::last_os_error().into());
        }
        Ok((sid_text(owner)?, control & SE_DACL_PROTECTED != 0))
    }
}

/// # Safety
/// `sid` must be a valid one.
unsafe fn sid_text(sid: PSID) -> io::Result<String> {
    let mut text = null_mut();
    // SAFETY: `text` is somewhere to write to. What is written there ends in
    // a zero, and is freed after the copy.
    unsafe {
        if ConvertSidToStringSidW(sid, &mut text) == 0 {
            return Err(io::Error::last_os_error());
        }
        let length = (0..).take_while(|&n| *text.add(n) != 0).count();
        let read = String::from_utf16_lossy(std::slice::from_raw_parts(text, length));
        LocalFree(text.cast());
        Ok(read)
    }
}

/// An account's SID as text, such as the one Windows makes for a service.
pub fn account(name: &str) -> Result<String> {
    // More than any SID or name needs; as numbers, for its alignment.
    let mut sid = [0u32; 32];
    let mut domain = [0u16; 512];
    let (mut sid_size, mut domain_size) = (size_of_val(&sid) as u32, domain.len() as u32);
    let mut kind = 0;
    // SAFETY: the name ends in a zero, and the sizes are the buffers' own.
    unsafe {
        if LookupAccountNameW(
            null(),
            wide(name).as_ptr(),
            sid.as_mut_ptr().cast(),
            &mut sid_size,
            domain.as_mut_ptr(),
            &mut domain_size,
            &mut kind,
        ) == 0
        {
            return Err(io::Error::last_os_error())
                .with_context(|| format!("Windows doesn't know the account {name}"));
        }
        Ok(sid_text(sid.as_mut_ptr().cast())?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn me() -> String {
        account(&std::env::var("USERNAME").unwrap()).unwrap()
    }

    fn path() -> std::path::PathBuf {
        std::env::temp_dir().join(format!("rollcall-acl-{}", uuid::Uuid::new_v4()))
    }

    #[test]
    fn the_permissions_are_ones_windows_takes() {
        let service = "S-1-5-80-1-2-3-4-5";
        for sddl in [data(service), public(service), settings(service)] {
            Descriptor::new(&sddl).unwrap_or_else(|e| panic!("{sddl}: {e}"));
        }
        assert_eq!(account(r"NT AUTHORITY\SYSTEM").unwrap(), SYSTEM);
    }

    #[test]
    fn a_folder_an_ordinary_user_made_is_refused() {
        let (dir, me) = (path(), me());
        // Its permissions could be right: whose it is counts.
        let sddl = format!("O:{me}D:P(A;OICI;FA;;;{me})");
        assert!(folder(&dir, &sddl).unwrap());
        let error = folder(&dir, &sddl).unwrap_err().to_string();
        assert!(error.contains(dir.to_str().unwrap()), "{error}");
        assert!(error.contains("another user"), "{error}");
        std::fs::remove_dir(&dir).unwrap();
    }

    #[test]
    fn the_settings_are_made_only_once() {
        let (at, me) = (path(), me());
        let sddl = format!("O:{me}D:P(A;;FA;;;{me})");
        file(&at, &sddl, "A=1").unwrap();
        assert!(file(&at, &sddl, "A=2").is_err());
        assert_eq!(std::fs::read_to_string(&at).unwrap(), "A=1");
        let (owner, protected) = owner(&File::open(&at).unwrap()).unwrap();
        assert_eq!((owner, protected), (me, true));
        std::fs::remove_file(&at).unwrap();
    }
}
