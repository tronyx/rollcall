//! What Rollcall's programs with an icon near the Windows clock share: the
//! icon itself, one running app at a time, starting at sign-in, and opening
//! other things. The Rollcall Connector's app is built on it.
#![cfg(windows)]

pub mod elevation;
pub mod instance;
pub mod shell;
pub mod startup;
pub mod tray;

/// The icon and menu crate, so that each app uses the version this one does.
pub use tray_icon;

/// One of the programs.
#[derive(Clone, Copy, Debug)]
pub struct App {
    /// What it is called wherever Windows shows a name, and in the registry.
    pub name: &'static str,
    /// What the names it is found by while it runs are made from. An
    /// installer can rely on both, so neither may change.
    pub id: &'static str,
}

/// Text as Windows takes it.
pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
