//! The tunnel between Rollcall and a home connector (protocol version 1).
//!
//! A connector on a home network connects out to Rollcall over one WebSocket.
//! Rollcall then asks it to open TCP connections to printers on the connector's
//! own approved list, and the two relay bytes. This module is the protocol
//! alone: the frames ([`frame`]) and the multiplexer that carries many byte
//! streams over the one message channel ([`mux`]). The WebSocket, the
//! connector's key and the list of who may dial what are not here.
//!
//! Nothing in this module uses anything of Rollcall's: it is in this crate
//! so that Rollcall and the connector program share it as it is. The one thing
//! it takes from beside it is how text is cleaned ([`crate::discover::clean`]).

pub mod frame;
pub mod mux;

/// What a connector is told, in the WebSocket close (code 1002), when it speaks
/// a protocol version this server doesn't.
pub const NEEDS_UPDATE: &str = "This Rollcall Connector needs an update.";

/// What a connector is told, in the WebSocket close (code 1008), when it was
/// removed from Rollcall: its key is gone, and connecting again is answered
/// with 401.
pub const REMOVED: &str = "This Rollcall Connector was removed from Rollcall.";
