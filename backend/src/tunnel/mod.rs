//! The tunnel between Rollcall and a home helper (protocol version 1).
//!
//! A helper on a home network connects out to Rollcall over one WebSocket.
//! Rollcall then asks it to open TCP connections to printers on the helper's
//! own approved list, and the two relay bytes. This module is the protocol
//! alone: the frames ([`frame`]) and the multiplexer that carries many byte
//! streams over the one message channel ([`mux`]). The WebSocket, the helper's
//! key and the list of who may dial what are not here.
//!
//! Nothing in this module uses anything else of Rollcall's (no `crate::`
//! paths outside `tunnel`), so the helper program can share it as it is.

pub mod frame;
pub mod mux;

/// What a helper is told, in the WebSocket close (code 1002), when it speaks
/// a protocol version this server doesn't.
pub const NEEDS_UPDATE: &str = "This helper needs an update.";
