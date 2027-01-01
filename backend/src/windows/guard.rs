//! What a command does before it does something as an administrator. The
//! service may change what is in its data folder, and an ordinary user's
//! programs what is in the environment: neither may lead a command somewhere.

use anyhow::{Context, Result};
use std::io;
use windows_sys::Win32::System::Threading::{
    ProcessRedirectionTrustPolicy, SetProcessMitigationPolicy,
};

/// EnforceRedirectionTrust of PROCESS_MITIGATION_REDIRECTION_TRUST_POLICY.
const ENFORCE: u32 = 1;

/// From here on this program follows no junction that wasn't made by an
/// administrator: opening a path through one fails. Without it, a "logs" or
/// "backups" that is really a way into Windows' own folder would have an
/// administrator's command write there.
pub fn follow_no_links() -> Result<()> {
    let policy = ENFORCE;
    // SAFETY: the policy is these four bytes, and they outlive the call.
    let done = unsafe {
        SetProcessMitigationPolicy(
            ProcessRedirectionTrustPolicy,
            (&raw const policy).cast(),
            size_of_val(&policy),
        )
    };
    if done == 0 {
        return Err(io::Error::last_os_error()).context(
            "This version of Windows is too old for Rollcall. Install Windows' updates first",
        );
    }
    Ok(())
}

/// What Windows itself needs. The settings are only in Rollcall's file.
const KEPT: [&str; 8] = [
    "SystemRoot",
    "SystemDrive",
    "windir",
    "TEMP",
    "TMP",
    "PATH",
    "PATHEXT",
    "NUMBER_OF_PROCESSORS",
];

/// Takes everything else out of the environment. Call it before there is a
/// second thread.
pub fn forget_the_environment() {
    for (name, _) in std::env::vars_os() {
        if !KEPT.iter().any(|kept| name.eq_ignore_ascii_case(kept)) {
            // SAFETY: there is only this thread.
            unsafe { std::env::remove_var(name) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// For this whole test program from then on. No other test follows a
    /// junction.
    #[test]
    fn it_follows_only_an_administrators_junction() {
        let dir = std::env::temp_dir().join(format!("rollcall-guard-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("real")).unwrap();
        std::fs::write(dir.join("real").join("file"), "x").unwrap();
        let made = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J", "link", "real"])
            .current_dir(&dir)
            .output()
            .unwrap();
        assert!(made.status.success());
        let through = dir.join("link").join("file");
        assert!(std::fs::read(&through).is_ok());
        follow_no_links().unwrap();
        // On GitHub's machines the tests are an administrator's.
        let administrator = std::process::Command::new("fltmc")
            .output()
            .unwrap()
            .status
            .success();
        assert_eq!(std::fs::read(&through).is_ok(), administrator);
        assert_eq!(std::fs::write(&through, "y").is_ok(), administrator);
        std::fs::remove_dir(dir.join("link")).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
