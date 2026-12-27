//! Rollcall Helper: a program on the customer's own network that holds a
//! tunnel to Rollcall and passes on connections to printers, and only to
//! the printers on its own approved list.
//!
//! [`state`] is what it keeps between starts; [`list`] is the list and the
//! rules for what may be connected to.

pub mod list;
pub mod state;
