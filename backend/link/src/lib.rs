//! What Rollcall and its home connector share: the tunnel between them
//! ([`tunnel`]), finding printers on a local network ([`discover`]), TLS to
//! a printer ([`tls`]), what an address in a connector's list is ([`addr`]),
//! and the codes people type to set up either ([`code`]).
//!
//! Nothing here knows of Rollcall's routes, database or settings, nor of the
//! connector's.

pub mod addr;
pub mod code;
pub mod discover;
mod kind;
pub mod tls;
pub mod tunnel;

pub use kind::ConnectionKind;
