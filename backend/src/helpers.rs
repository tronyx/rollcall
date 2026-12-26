//! The helpers that are connected right now: each paired helper keeps one
//! tunnel open to Rollcall, and this is where the rest of Rollcall asks
//! about them.
//!
//! There are no tunnels yet, so no helper is ever connected and there is
//! nothing to close. What is here is what the routes already call: the
//! tunnel fills it in.

use std::sync::Arc;
use uuid::Uuid;

/// The open tunnels, one for each connected helper.
#[derive(Default)]
pub struct Tunnels {}

impl Tunnels {
    pub fn new() -> Arc<Self> {
        Arc::default()
    }

    /// Whether `helper` is connected right now.
    pub fn connected(&self, _helper: Uuid) -> bool {
        false
    }

    /// Closes `helper`'s tunnel at once, when it has one: its key was just
    /// taken away.
    pub fn close(&self, _helper: Uuid) {}
}
