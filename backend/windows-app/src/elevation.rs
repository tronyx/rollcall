//! Not running as an administrator without a need: an installer that was
//! itself started as one hands that on to the app it starts.

use crate::wide;
use std::io;
use std::path::Path;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::Security::{
    DuplicateTokenEx, GetTokenInformation, IsWellKnownSid, SecurityImpersonation, TOKEN_ALL_ACCESS,
    TOKEN_DUPLICATE, TOKEN_ELEVATION_TYPE, TOKEN_INFORMATION_CLASS, TOKEN_QUERY, TOKEN_USER,
    TokenElevationType, TokenElevationTypeFull, TokenPrimary, TokenUser, WinLocalSystemSid,
};
use windows_sys::Win32::System::Threading::{
    CreateProcessWithTokenW, GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_INFORMATION,
    PROCESS_QUERY_LIMITED_INFORMATION, STARTUPINFOW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetShellWindow, GetWindowThreadProcessId};

/// Whether this program has more rights than its user has without being
/// asked: it is an administrator's after Windows asked, or Windows' own. On a
/// PC that never asks, an administrator always has them, which is not that.
pub fn is_raised() -> bool {
    // SAFETY: this is always this program itself, and needs no closing.
    Token::of(unsafe { GetCurrentProcess() }, TOKEN_QUERY).is_ok_and(|token| token.is_raised())
}

/// Starts `exe` as the user whose desktop this is, with that user's
/// ordinary rights.
pub fn run_as_the_user(exe: &Path, args: &[&str]) -> io::Result<()> {
    let token = shell()?;
    if token.is_raised() {
        // It would only be started like this one.
        return Err(io::Error::other("the desktop itself has those rights"));
    }
    let program = exe
        .to_str()
        .ok_or_else(|| io::Error::other("a program with an odd path"))?;
    // The program itself is the first argument.
    let mut line = vec![program];
    line.extend(args);
    let mut line = wide(&crate::shell::command_line(&line));
    let file = wide(program);
    // SAFETY: zeros are a valid value of each of their fields.
    let (mut start, mut started): (STARTUPINFOW, PROCESS_INFORMATION) =
        unsafe { std::mem::zeroed() };
    start.cb = size_of::<STARTUPINFOW>() as u32;
    // SAFETY: the texts end in a zero, the line may be written to, and all of
    // it outlives the call. The two handles it gives are closed once.
    unsafe {
        let done = CreateProcessWithTokenW(
            token.0,
            0,
            file.as_ptr(),
            line.as_mut_ptr(),
            0,
            null(),
            null(),
            &start,
            &mut started,
        );
        if done == 0 {
            return Err(io::Error::last_os_error());
        }
        CloseHandle(started.hThread);
        CloseHandle(started.hProcess);
    }
    Ok(())
}

/// The rights of the program that shows the desktop, to start another with.
fn shell() -> io::Result<Token> {
    let mut id = 0;
    // SAFETY: `id` is somewhere to write to, and no window gives 0.
    unsafe { GetWindowThreadProcessId(GetShellWindow(), &mut id) };
    if id == 0 {
        return Err(io::Error::other("there is no desktop"));
    }
    // SAFETY: it has no condition. The handle is closed once, after its use.
    let theirs = unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, id);
        if process.is_null() {
            return Err(io::Error::last_os_error());
        }
        let token = Token::of(process, TOKEN_QUERY | TOKEN_DUPLICATE);
        CloseHandle(process);
        token?
    };
    let mut copy = null_mut();
    // SAFETY: the token is open, and `copy` is somewhere to write to.
    let done = unsafe {
        DuplicateTokenEx(
            theirs.0,
            TOKEN_ALL_ACCESS,
            null(),
            SecurityImpersonation,
            TokenPrimary,
            &mut copy,
        )
    };
    if done == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(Token(copy))
}

/// The rights a program runs with.
struct Token(HANDLE);

impl Token {
    fn of(process: HANDLE, access: u32) -> io::Result<Token> {
        let mut token = null_mut();
        // SAFETY: the process is open, and `token` is somewhere to write to.
        if unsafe { OpenProcessToken(process, access, &mut token) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Token(token))
    }

    fn is_raised(&self) -> bool {
        // As 8-byte numbers, for its alignment. A user takes 88 bytes at most.
        let mut found = [0u64; 32];
        if self.ask(TokenElevationType, &mut found)
            // SAFETY: Windows wrote one there.
            && unsafe { *found.as_ptr().cast::<TOKEN_ELEVATION_TYPE>() } == TokenElevationTypeFull
        {
            return true;
        }
        self.ask(TokenUser, &mut found)
            // SAFETY: Windows wrote one there, whose SID is further on in
            // the same place.
            && unsafe {
                let user = &*found.as_ptr().cast::<TOKEN_USER>();
                IsWellKnownSid(user.User.Sid, WinLocalSystemSid) != 0
            }
    }

    fn ask(&self, what: TOKEN_INFORMATION_CLASS, into: &mut [u64]) -> bool {
        let mut length = 0;
        // SAFETY: the token is open, and `into` is as long as is said.
        unsafe {
            GetTokenInformation(
                self.0,
                what,
                into.as_mut_ptr().cast(),
                size_of_val(into) as u32,
                &mut length,
            ) != 0
        }
    }
}

impl Drop for Token {
    fn drop(&mut self) {
        // SAFETY: it is this one's own.
        unsafe { CloseHandle(self.0) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_can_tell() {
        // SAFETY: as above.
        let own = Token::of(unsafe { GetCurrentProcess() }, TOKEN_QUERY).unwrap();
        let mut found = [0u64; 32];
        assert!(own.ask(TokenElevationType, &mut found));
        assert!(own.ask(TokenUser, &mut found));
        assert_eq!(is_raised(), own.is_raised());
    }

    #[test]
    fn the_desktops_rights_can_be_had() {
        // A machine without a desktop has none.
        if let Ok(shell) = shell() {
            assert!(!shell.is_raised());
        }
    }
}
