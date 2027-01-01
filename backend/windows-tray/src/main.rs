// No console window behind the icon.
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    rollcall_windows_tray::windows::run()
}

#[cfg(not(windows))]
fn main() -> std::process::ExitCode {
    eprintln!("This is Rollcall's icon for Windows. Elsewhere, open Rollcall in a browser.");
    std::process::ExitCode::FAILURE
}
