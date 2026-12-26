// Whether this Rollcall is hosted (`ROLLCALL_HOSTED` on the server). A
// hosted one connects only to internet addresses, to no printer itself, and
// doesn't look for printers: the server refuses each of those, and the pages
// ask here so they leave them out instead of showing the refusal. What it
// says in their place is in $lib/util/hosted.

import { api } from '#lib/api/client.ts';
import type { AuthStatus } from '#lib/api/types.ts';

/**
 * Not hosted until the server says so, with who is signed in. `known` once
 * it has said.
 */
export const hosting = $state<{ hosted: boolean; known: boolean }>({
	hosted: false,
	known: false
});

/**
 * Takes it from the auth status, which the root layout and the login page
 * wait for before they show anything. Only a signed-in account is told, so
 * a status without one changes nothing: it is the same for every account,
 * and can't change while the server runs. False when the status didn't say.
 */
export function noteHosting(status: Pick<AuthStatus, 'user' | 'hosted'>): boolean {
	if (!status.user || status.hosted == null) return false;
	hosting.hosted = status.hosted;
	hosting.known = true;
	return true;
}

/**
 * Asks the server, for right after signing in: the status read before had
 * nobody signed in, so it didn't say. `told` when it is known now,
 * `signed-out` when the server says nobody is signed in, `failed` when it
 * couldn't be asked.
 */
export async function askHosting(): Promise<'told' | 'signed-out' | 'failed'> {
	try {
		const status = await api.authStatus();
		if (!status.user) return 'signed-out';
		return noteHosting(status) ? 'told' : 'failed';
	} catch {
		return 'failed';
	}
}
