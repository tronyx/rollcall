// The Rollcall Connector: a small program on someone's own network that
// connects out to Rollcall. What Settings › Apps and printers tells the
// person to enter in it.

/**
 * The address the connector program is given to find this Rollcall: the
 * page's own address, with the base path Rollcall is served under.
 */
export function connectorAddress(origin: string, base: string): string {
	return `${origin}${base}`.replace(/\/+$/, '');
}

/** Whether a host name reaches only the computer the browser runs on. */
export function onlyThisComputer(hostname: string): boolean {
	return ['localhost', '127.0.0.1', '[::1]', '::1'].includes(hostname.toLowerCase());
}

/** "9:05" for the seconds a pairing code has left; "0:00" once it has none. */
export function codeClock(seconds: number): string {
	const s = Math.max(Math.ceil(seconds), 0);
	return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}`;
}
