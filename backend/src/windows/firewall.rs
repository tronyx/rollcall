//! Windows Firewall's rules for Rollcall. Both are for this program alone, on
//! networks Windows has marked as private, and for devices on the same
//! network.

use anyhow::{Context, Result, ensure};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Lets other devices open Rollcall.
const WEB: &str = "Rollcall (phones and other devices)";
/// Lets Rollcall hear printers that say where they are.
const DISCOVERY: &str = "Rollcall (finding printers)";

/// Has the rules fit: `port` is the one other devices may open, if any.
pub fn set(program: &Path, port: Option<u16>) -> Result<()> {
    clear()?;
    if let Some(port) = port {
        add(
            program,
            WEB,
            &["protocol=TCP", &format!("localport={port}")],
        )?;
    }
    add(program, DISCOVERY, &["protocol=UDP"])
}

/// Removes both.
pub fn clear() -> Result<()> {
    for name in [WEB, DISCOVERY] {
        // It fails when there is none.
        netsh(&["delete", "rule", &format!("name={name}")])?;
    }
    Ok(())
}

fn add(program: &Path, name: &str, more: &[&str]) -> Result<()> {
    let program = program.to_str().context("Rollcall is in an odd folder")?;
    let (name, program) = (format!("name={name}"), format!("program={program}"));
    let mut args = vec![
        "add",
        "rule",
        &name,
        "dir=in",
        "action=allow",
        &program,
        "profile=private",
        "remoteip=localsubnet",
    ];
    args.extend(more);
    ensure!(
        netsh(&args)?,
        "Windows Firewall didn't take the rule for Rollcall. Is the Windows Firewall service running?"
    );
    Ok(())
}

/// Whether it did what it was asked. What it says is in the user's language.
fn netsh(args: &[&str]) -> Result<bool> {
    let done = Command::new(system_folder()?.join("netsh.exe"))
        .args(["advfirewall", "firewall"])
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .context("Windows Firewall's settings can't be changed")?;
    Ok(done.success())
}

/// Windows' own programs, asked for from Windows and not from the
/// environment.
fn system_folder() -> Result<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    let mut path = [0u16; 1024];
    // SAFETY: the length is `path`'s.
    let length = unsafe {
        windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW(
            path.as_mut_ptr(),
            path.len() as u32,
        )
    } as usize;
    ensure!(
        (1..path.len()).contains(&length),
        "Windows doesn't say where its programs are"
    );
    Ok(std::ffi::OsString::from_wide(&path[..length]).into())
}

#[cfg(test)]
mod tests {
    #[test]
    fn netsh_is_where_windows_says() {
        assert!(super::system_folder().unwrap().join("netsh.exe").is_file());
    }
}
