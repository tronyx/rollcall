//! Rollcall Connector: a program on the customer's own network that holds a
//! tunnel to Rollcall and passes on connections to printers, and only to
//! the printers on its own approved list.
//!
//! [`state`] is what it keeps between starts; [`list`] is the list and the
//! rules for what may be connected to. [`trust`] is which certificates it
//! takes as Rollcall's, [`pair`] is how it gets its key, [`link`] holds the
//! tunnel open, and [`relay`] connects to a printer for it. [`slices`] keeps
//! what the slicer script handed over until Rollcall has it. [`web`] is its
//! own page, where the customer sets it up. [`logging`] is what its log
//! leaves out.

pub mod link;
pub mod list;
pub mod logging;
pub mod pair;
pub mod relay;
pub mod slices;
pub mod state;
pub mod trust;
pub mod watch;
pub mod web;

// A tunnel without TLS is for tests on one machine. A build that can be
// released is never one that has it.
#[cfg(all(feature = "test-plain", not(debug_assertions)))]
compile_error!("the `test-plain` feature is for tests only: it can't be in a release build");

/// The connector's version, as it tells Rollcall.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The system the connector runs on, as it tells Rollcall: `linux-x86_64` or
/// `linux-aarch64` in the images that are published.
pub fn platform() -> String {
    format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH)
}
