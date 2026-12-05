import { api } from '#lib/api/client.ts';
import type { AppSettings } from '#lib/api/types.ts';
import { DEFAULT_QUICK, quickAmounts } from '#lib/util/deduct.ts';

/**
 * The account's settings that many places on a page use at once (every
 * spool card has the quick-deduct buttons), loaded once by the layout
 * instead of by each of them.
 */
export const prefs = $state<{ quick: [number, number] }>({ quick: [...DEFAULT_QUICK] });

/** Takes them from settings that were just loaded or saved. */
export function applyPrefs(s: AppSettings) {
	prefs.quick = quickAmounts(s);
}

/** Loads them; on a failure the last known ones stay. */
export async function loadPrefs() {
	try {
		applyPrefs(await api.settings());
	} catch {
		// The buttons keep the amounts they had.
	}
}
