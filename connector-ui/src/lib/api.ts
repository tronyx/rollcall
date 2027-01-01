// The connector's own API (backend/connector/src/web): the page's sign-in, the
// connector's state, pairing, its name and its list of printers.

/** What every request that changes something carries in `X-Requested-With`. */
export const REQUESTED_WITH = 'rollcall-connector';

export type Kind = 'bambu' | 'moonraker' | 'octoprint' | 'prusalink';

/** Each kind, as the page names it. */
export const KINDS: { kind: Kind; label: string }[] = [
	{ kind: 'bambu', label: 'Bambu Lab' },
	{ kind: 'moonraker', label: 'Moonraker' },
	{ kind: 'octoprint', label: 'OctoPrint' },
	{ kind: 'prusalink', label: 'PrusaLink' }
];

export function kindLabel(kind: Kind): string {
	return KINDS.find((k) => k.kind === kind)?.label ?? kind;
}

/** A printer on the connector's list. */
export interface Entry {
	id: string;
	kind: Kind;
	/** A bare address, with no port. */
	host: string;
	ports: number[];
	name?: string | null;
	serial?: string | null;
	model?: string | null;
}

/** A printer discovery found. */
export interface Found {
	kind: Kind;
	/** An address, or address:port when not the kind's usual port. */
	host: string;
	name: string | null;
	serial: string | null;
	model: string | null;
}

/** A printer discovery found that isn't on the list as it is. */
export interface Suggestion {
	id: string;
	found: Found;
	/** The entry this is, heard at a new address. */
	moves: string | null;
	seen: string;
	/**
	 * How it was found: a Bambu Lab announcement (`ssdp`), an mDNS answer
	 * (`mdns`, sender unknown) or a scan (`scan`, the connector connected to it).
	 */
	via: 'ssdp' | 'mdns' | 'scan';
	/** Who sent the announcement, when not the address it names. */
	sender: string | null;
	/** The ports Rollcall would reach it on. */
	ports: number[];
}

/** How the tunnel to Rollcall is. Times are RFC 3339. */
export type Status =
	| { state: 'unpaired' }
	| { state: 'connecting' }
	| { state: 'connected'; since: string }
	| { state: 'waiting'; until: string; reason: string }
	| { state: 'removed'; reason?: string }
	| { state: 'needs_update' };

/** Slices from the slicer script on their way to Rollcall. Times are RFC 3339. */
export interface Slices {
	/** An app on this computer: it takes slices from here only, with no code. */
	local: boolean;
	/** The computers that may hand over slices. */
	computers: { id: string; name: string; added: string }[];
	waiting: number;
	/** Why they wait, while Rollcall doesn't take them. */
	why: string | null;
	/** The last one Rollcall took since the connector started. */
	last: { name: string; at: string } | null;
	/** What became of the last one that was dropped. */
	dropped: string | null;
}

export interface ConnectorState {
	name: string;
	address: string | null;
	status: Status;
	list: Entry[];
	suggestions: Suggestion[];
	/** Whether a certificate for Rollcall is saved. */
	trust: boolean;
	version: string;
	/** None when this connector takes no slices. */
	slices: Slices | null;
}

export interface Session {
	setup_needed: boolean;
	signed_in: boolean;
	/**
	 * The connector is an app on this computer: its page has no password, and
	 * is opened from the app's icon.
	 */
	local?: boolean;
}

export type NewEntry =
	{ suggestion: string } | { kind: Kind; host: string; port?: number; name?: string };

/** An answer the connector refused, in its words. */
export class ApiError extends Error {
	constructor(
		message: string,
		readonly status: number,
		readonly code: string,
		/** Seconds to wait, from a 429's `Retry-After`. */
		readonly retryAfter: number | null = null
	) {
		super(message);
		this.name = 'ApiError';
	}
}

let signedOut: (() => void) | null = null;

/** Who to tell when the session has ended (`null` for nobody). */
export function onSignedOut(fn: (() => void) | null) {
	signedOut = fn;
}

/**
 * An app's session, which the page keeps itself, for this tab: a cookie
 * would go to every program on this computer that serves a page.
 */
const SESSION_KEY = 'connector-session';

async function request<T>(method: string, path: string, body?: unknown): Promise<T> {
	const headers: Record<string, string> = { accept: 'application/json' };
	if (method !== 'GET') headers['x-requested-with'] = REQUESTED_WITH;
	if (body !== undefined) headers['content-type'] = 'application/json';
	const kept = sessionStorage.getItem(SESSION_KEY);
	if (kept) headers['x-connector-session'] = kept;
	const res = await fetch(`/api${path}`, {
		method,
		headers,
		body: body === undefined ? undefined : JSON.stringify(body),
		credentials: 'same-origin'
	});
	if (res.ok) {
		if (res.status === 204) return null as T;
		return (await res.json()) as T;
	}
	let code = 'unknown';
	let message = 'Something went wrong. Try again.';
	try {
		const got = (await res.json()) as { error?: { code?: string; message?: string } };
		code = got.error?.code ?? code;
		message = got.error?.message ?? message;
	} catch (_) {
		// Not the connector's error shape: the text above stands.
	}
	const wait = Number(res.headers.get('retry-after'));
	const error = new ApiError(
		message,
		res.status,
		code,
		res.status === 429 && wait > 0 ? wait : null
	);
	// A wrong password is a 401 too; only an ended session signs the page out.
	if (res.status === 401 && code === 'signed_out') signedOut?.();
	throw error;
}

export const api = {
	session: () => request<Session>('GET', '/session'),
	/** Swaps the code an app opened the page with for a session. */
	open: async (code: string) => {
		const { session } = await request<{ session: string }>('POST', '/open', { code });
		sessionStorage.setItem(SESSION_KEY, session);
	},
	/** Forgets an app's session: the app that gave it is gone. */
	forget: () => sessionStorage.removeItem(SESSION_KEY),
	setup: (code: string, password: string) => request<null>('POST', '/setup', { code, password }),
	login: (password: string) => request<null>('POST', '/login', { password }),
	logout: () => request<null>('POST', '/logout'),
	password: (current: string, next: string) =>
		request<null>('PUT', '/password', { current, new: next }),
	state: () => request<ConnectorState>('GET', '/state'),
	pair: (body: { address: string; code: string; trust_pem?: string }) =>
		request<null>('POST', '/pair', body),
	unpair: () => request<null>('POST', '/unpair'),
	name: (name: string) => request<null>('PUT', '/name', { name }),
	add: (body: NewEntry) => request<Entry>('POST', '/list', body),
	remove: (id: string) => request<null>('DELETE', `/list/${encodeURIComponent(id)}`),
	move: (id: string, suggestion: string) =>
		request<Entry>('POST', `/list/${encodeURIComponent(id)}/move`, { suggestion }),
	/** Its code is given this once. */
	addComputer: (name: string) =>
		request<{ id: string; code: string; fingerprint: string }>('POST', '/computers', { name }),
	removeComputer: (id: string) => request<null>('DELETE', `/computers/${encodeURIComponent(id)}`),
	scan: (range: string) => request<{ found: number }>('POST', '/scan', { range })
};

/** A wait in seconds, in words: seconds under a minute, else whole minutes. */
export function waitText(seconds: number): string {
	if (seconds < 60) return seconds === 1 ? '1 second' : `${seconds} seconds`;
	const minutes = Math.ceil(seconds / 60);
	return minutes === 1 ? '1 minute' : `${minutes} minutes`;
}

/** What to show for a request that failed. */
export function errorText(e: unknown): string {
	if (!(e instanceof ApiError))
		return "Can't reach the Rollcall Connector. Check that it's running.";
	// Too many passwords, setup codes or pairing tries: one sentence with the
	// wait the connector gave, instead of its own words about when.
	if (e.code === 'too_many_requests' && e.retryAfter !== null)
		return `Too many tries. Try again in ${waitText(e.retryAfter)}.`;
	return e.message;
}

/** A time from the API, in the browser's language and time zone. */
export function timeText(iso: string): string {
	return new Date(iso).toLocaleString(undefined, { dateStyle: 'medium', timeStyle: 'short' });
}
