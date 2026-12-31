/**
 * Where to go after signing in: a path on this site, never another site.
 * `home` is the app's own front page, which includes any base path.
 */
export function safeNext(next: string | null, home = '/'): string {
	return next && onThisSite(next) ? next : home;
}

/** A control character (a browser drops tabs and newlines from an address) or a backslash (a slash to it). */
// eslint-disable-next-line no-control-regex
const NOT_IN_A_PATH = /[\u0000-\u001f\u007f\\]/;

/**
 * Whether `next` is a path a browser reads as one on this site. It starts
 * with one slash; its path, the part before any `?` or `#`, has no control
 * character or backslash, as written or percent-encoded (a search may hold
 * either: it can't change which site it is); and the whole resolves to
 * this site's own origin.
 */
function onThisSite(next: string): boolean {
	if (!next.startsWith('/') || next.startsWith('//')) return false;
	const path = next.split(/[?#]/, 1)[0];
	if (NOT_IN_A_PATH.test(path)) return false;
	try {
		if (NOT_IN_A_PATH.test(decodeURIComponent(path))) return false;
	} catch {
		// Not valid percent-encoding: not a path of this app's.
		return false;
	}
	const origin = globalThis.location?.origin ?? 'http://rollcall.invalid';
	try {
		return new URL(next, origin).origin === new URL(origin).origin;
	} catch {
		return false;
	}
}

/** What the pages need of an account to tell what it may do. */
interface Account {
	role?: string | null;
}

/**
 * Whether an account may change things: everyone but a view-only account
 * (role `viewer`). Nobody signed in changes nothing.
 */
export function mayWrite(user: Account | null | undefined): boolean {
	return !!user && user.role !== 'viewer';
}

/** The roles an admin picks from, with what each one means. */
export const ROLES = [
	{
		value: 'admin',
		label: 'Admin',
		hint: 'Everything, including accounts, backups and server settings.'
	},
	{
		value: 'member',
		label: 'Member',
		hint: 'Their own inventory, and what others share with them.'
	},
	{
		value: 'viewer',
		label: 'View only',
		hint: 'Sees what is shared with them and changes nothing.'
	}
] as const;

/** A role's name on the page. */
export function roleLabel(role: string | null | undefined): string {
	return ROLES.find((r) => r.value === role)?.label ?? 'Member';
}

/** What an API token may do, in the order they are offered. */
export const TOKEN_SCOPES = [
	{
		value: 'write',
		label: 'Read and write',
		hint: 'For the slicer script, a scale or an AI assistant. No backups, accounts or server settings.'
	},
	{
		value: 'read',
		label: 'Read only',
		hint: 'For a dashboard or anything else that only looks.'
	},
	{
		value: 'full',
		label: 'Full access',
		hint: 'Everything your account can do, admin features included. For a backup script.'
	}
] as const;

/** A token scope's name on the page. */
export function scopeLabel(scope: string | null | undefined): string {
	return TOKEN_SCOPES.find((s) => s.value === scope)?.label ?? 'Full access';
}

/** How long a new token can last, in days; 0 for no expiry. */
export const TOKEN_LIFETIMES = [
	{ days: 0, label: 'Never expires' },
	{ days: 7, label: '7 days' },
	{ days: 30, label: '30 days' },
	{ days: 90, label: '90 days' },
	{ days: 365, label: '1 year' }
] as const;

/**
 * What a token's line says about when it ends: nothing for one that
 * doesn't, "Expired" with the day once it has, otherwise the day it will.
 * `day` writes a date the way the page does.
 */
export function expiryNote(
	token: { expires_at: string | null; expired?: boolean },
	day: (iso: string) => string,
	now: Date = new Date()
): string | null {
	if (!token.expires_at) return null;
	const ended = token.expired || new Date(token.expires_at).getTime() <= now.getTime();
	return ended ? `Expired ${day(token.expires_at)}` : `Expires ${day(token.expires_at)}`;
}

/** Whether a token is past its last day. */
export function tokenExpired(
	token: { expires_at: string | null; expired?: boolean },
	now: Date = new Date()
): boolean {
	return (
		!!token.expired || (!!token.expires_at && new Date(token.expires_at).getTime() <= now.getTime())
	);
}
