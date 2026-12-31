//! Rollcall Connector for Windows: the connector (`rollcall-connector`) as an
//! app with an icon near the clock, for people who don't run Docker.
//!
//! It runs while its user is signed in. Its page is on this computer only
//! and is opened from the icon; its key for Rollcall is in Windows
//! Credential Manager. [`text`] is what the icon says and [`log_file`] is
//! its log; `windows` is the rest.

pub mod log_file;
pub mod text;
#[cfg(windows)]
pub mod windows;
