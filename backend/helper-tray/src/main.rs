// No console window behind the icon.
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    rollcall_helper_tray::windows::run()
}

#[cfg(not(windows))]
fn main() -> std::process::ExitCode {
    eprintln!("This is the Rollcall Helper for Windows. Elsewhere it runs in Docker.");
    std::process::ExitCode::FAILURE
}
