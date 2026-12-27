//! What Rollcall and its home helper share: the tunnel between them
//! ([`tunnel`]), finding printers on a local network ([`discover`]), TLS to
//! a printer ([`tls`]), what an address in a helper's list is ([`addr`]),
//! and the codes people type to set up either ([`code`]).
//!
//! Nothing here knows of Rollcall's routes, database or settings, nor of the
//! helper's.

pub mod addr;
pub mod code;
pub mod discover;
mod kind;
pub mod tls;
pub mod tunnel;

pub use kind::ConnectionKind;
