import type { Spool } from '#lib/api/types.ts';
import { dayOf } from './format.ts';

/** The choices for flagging spools not checked, in months; null is never. */
export const STOCKTAKE_MONTHS = [
	{ value: 3, label: 'After 3 months' },
	{ value: 6, label: 'After 6 months' },
	{ value: 12, label: 'After 12 months' },
	{ value: null, label: 'Never' }
] as const;

type Checked = Pick<Spool, 'last_checked_at' | 'created_at' | 'status'>;

/** When the spool was last checked, or added if it never was. */
export function checkedSince(s: Checked): string {
	return s.last_checked_at ?? s.created_at;
}

/**
 * Whether a spool in stock has gone unchecked longer than `months` (in a
 * stocktake or by weighing). One never checked counts from when it was
 * added, as the server's `not_checked` filter does.
 */
export function checkOverdue(s: Checked, months: number | null, now = new Date()): boolean {
	if (months == null || s.status === 'empty' || s.status === 'archived') return false;
	const cutoff = new Date(now);
	// The server clamps to the month's last day (31 December less 6 months is
	// 30 June); this rolls over to 1 July. A day apart at most.
	cutoff.setMonth(cutoff.getMonth() - months);
	return new Date(checkedSince(s)) < cutoff;
}

/** "Not checked since Nov 27, 2026". */
export function notCheckedSince(s: Checked): string {
	return `Not checked since ${dayOf(checkedSince(s))}`;
}

/** A stocktake under way, kept for the tab so leaving the page doesn't lose it. */
export interface StocktakeSession {
	locationId: string;
	/** When it started: a spool checked since then was seen in it. */
	startedAt: string;
	step: 'count' | 'summary';
	/** The spools marked seen, by id. */
	seen: string[];
	/** The spools found here that Rollcall keeps elsewhere, by id. */
	elsewhere: string[];
}

const SESSION_KEY = 'rollcall.stocktake';

/** How long an unfinished stocktake is kept: one left longer is forgotten. */
const KEEP_MS = 12 * 3600_000;

export function loadSession(now = Date.now()): StocktakeSession | null {
	try {
		const raw = sessionStorage.getItem(SESSION_KEY);
		const s = raw ? (JSON.parse(raw) as StocktakeSession) : null;
		if (!s || typeof s.locationId !== 'string' || typeof s.startedAt !== 'string') return null;
		const age = now - new Date(s.startedAt).getTime();
		if (!(age <= KEEP_MS)) {
			clearSession();
			return null;
		}
		return s;
	} catch {
		return null;
	}
}

export function saveSession(s: StocktakeSession) {
	try {
		sessionStorage.setItem(SESSION_KEY, JSON.stringify(s));
	} catch {
		// A private window may refuse: the stocktake still works on this page.
	}
}

export function clearSession() {
	try {
		sessionStorage.removeItem(SESSION_KEY);
	} catch {
		// Nothing was kept.
	}
}

/**
 * The spools seen in a stocktake that started at `startedAt`: those marked
 * seen here, and any checked since it started (on another page, say).
 */
export function seenSince(spools: Spool[], startedAt: string, marked: string[]): string[] {
	const since = new Date(startedAt).getTime();
	return spools
		.filter(
			(s) =>
				marked.includes(s.id) ||
				(s.last_checked_at != null && new Date(s.last_checked_at).getTime() >= since)
		)
		.map((s) => s.id);
}
