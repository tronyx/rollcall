// What a hosted Rollcall (`ROLLCALL_HOSTED` on the server) says, in the
// server's own words (backend/src/net.rs), for where a page says them
// before anything is asked. Whether this Rollcall is hosted is in
// $lib/state/hosting.svelte.

/** Why an address on the local network is refused. */
export const HOSTED_ONLY =
	'This Rollcall is hosted, so it connects only to internet addresses, not to local network ones.';
/** In place of the switch that lets everyone use local network addresses. */
export const HOSTED_LOCAL_OFF =
	'This Rollcall is hosted, so local network addresses are always off.';
/** In place of a printer's connection form. */
export const HOSTED_PRINTERS =
	"On a hosted Rollcall, printers connect through a Rollcall helper on your own network. Choose the helper in the printer's connection.";
