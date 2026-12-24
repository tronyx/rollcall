import { api } from '#lib/api/client.ts';
import type { AppSettings } from '#lib/api/types.ts';
import { DEFAULT_QUICK, quickAmounts } from '#lib/util/deduct.ts';

/**
 * The account's settings that many places on a page use at once (every
 * spool card has the quick-deduct buttons), loaded once by the layout
 * instead of by each of them.
 */
export const prefs = $state<{
	quick: [number, number];
	orders: boolean;
	/** Whether `orders` came from the server, not the default. */
	ordersKnown: boolean;
	/** Whether a filament's page offers to share it with the Rollcall Filament Database. */
	shareFilaments: boolean;
	/** After how many months a spool not checked is flagged; null for never. */
	stocktakeMonths: number | null;
}>({
	quick: [...DEFAULT_QUICK],
	orders: false,
	ordersKnown: false,
	shareFilaments: true,
	stocktakeMonths: 6
});

/** Takes them from settings that were just loaded or saved. */
export function applyPrefs(s: AppSettings) {
	prefs.quick = quickAmounts(s);
	prefs.shareFilaments = s.share_filaments ?? true;
	prefs.stocktakeMonths = s.stocktake_flag_months === undefined ? 6 : s.stocktake_flag_months;
}

/** Loads them; on a failure the last known ones stay. */
export async function loadPrefs() {
	try {
		applyPrefs(await api.settings());
	} catch {
		// The buttons keep the amounts they had.
	}
	try {
		prefs.orders = (await api.orderSettings()).enabled;
		prefs.ordersKnown = true;
	} catch {
		// The menu keeps what it had.
	}
}
