/**
 * The address a printer is given as its Spoolman server, for Rollcall's
 * Spoolman-compatible API: Rollcall's own address (with its base path)
 * and `/spoolman/<token>`. Moonraker and the U1 firmware add `/api/v1/...`.
 */
export function spoolmanServer(origin: string, base: string, secret: string): string {
	const root = `${origin}${base}`.replace(/\/+$/, '');
	return `${root}/spoolman/${secret}`;
}

/** The lines for Moonraker's `moonraker.conf`, for this server. */
export function moonrakerConfig(server: string): string {
	return `[spoolman]\nserver: ${server}\nsync_rate: 5`;
}
