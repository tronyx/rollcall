import { api } from '#lib/api/client.ts';
import type { AppSettings, ShopAccess } from '#lib/api/types.ts';
import { canWrite } from '#lib/state/session.svelte.ts';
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
	/** The shop this login works in: its own, or one it was added to. */
	shop: ShopAccess | null;
}>({
	quick: [...DEFAULT_QUICK],
	orders: false,
	ordersKnown: false,
	shareFilaments: true,
	stocktakeMonths: 6,
	shop: null
});

/** Whether this login may change the shop's orders, customers and payments. */
export function canWorkShop(): boolean {
	return canWrite() && prefs.shop?.role !== 'viewer';
}

/** Whether this login owns the shop it works in, and so sets it up. */
export function ownsShop(): boolean {
	return !prefs.shop || prefs.shop.role === 'owner';
}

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
		prefs.shop = await api.orderShop();
	} catch {
		// The menu keeps what it had.
	}
}
