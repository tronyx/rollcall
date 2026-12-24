// Merging the spools picked in select mode into one entry: whether they can
// be, and what the server will do (`POST /api/spools/{id}/merge`).
import type { Spool } from '#lib/api/types.ts';

export type MergePlan =
	| {
			ok: true;
			/** The oldest entry, which the others fold into. */
			into: Spool;
			from: Spool[];
			/** The spools in all. */
			spools: number;
			/**
			 * Spools with no price, counted at the priced ones' average; null when none
			 * are. `each` is null when the prices are in several currencies.
			 */
			filled: { spools: number; each: number | null; currency: string } | null;
			/**
			 * Prices in other currencies, which the server converts to the oldest
			 * entry's at today's exchange rates; null when there is one currency.
			 */
			converted: { from: string[]; to: string } | null;
	  }
	| { ok: false; reason: string };

export function mergePlan(spools: Spool[]): MergePlan {
	const no = (reason: string): MergePlan => ({ ok: false, reason });
	if (spools.length < 2) return no('Select two or more entries to merge.');
	if (spools.some((s) => s.access !== 'owner')) return no('Only your own spools can be merged.');
	if (spools.some((s) => s.status !== 'sealed'))
		return no('Only sealed spools can be merged: an open one is tracked by itself.');
	const [first] = spools;
	if (spools.some((s) => s.filament_id !== first.filament_id))
		return no('Only spools of the same filament can be merged.');
	if (spools.some((s) => s.is_refill !== first.is_refill))
		return no("A spool and a refill can't be merged.");
	// As the server: within a gram a spool.
	if (spools.some((s) => Math.abs(s.spool_weight_g - first.spool_weight_g) > 1))
		return no("Spools of different sizes can't be merged.");
	const priced = spools.filter((s) => s.purchase_price != null);
	const [into, ...from] = [...spools].sort(
		(a, b) => a.created_at.localeCompare(b.created_at) || a.id.localeCompare(b.id)
	);
	const currencies = new Set(priced.map((s) => s.currency));
	const converted =
		currencies.size > 1
			? { from: [...currencies].filter((c) => c !== into.currency).sort(), to: into.currency }
			: null;
	const unpriced = spools.filter((s) => s.purchase_price == null);
	let filled = null;
	if (priced.length && unpriced.length) {
		const price = priced.reduce((t, s) => t + (s.purchase_price ?? 0), 0);
		const grams = priced.reduce((t, s) => t + s.initial_weight_g, 0);
		filled = {
			spools: unpriced.reduce((t, s) => t + s.spool_count, 0),
			each: converted ? null : Math.round((price / grams) * first.spool_weight_g * 100) / 100,
			currency: converted ? converted.to : priced[0].currency
		};
	}
	return {
		ok: true,
		into,
		from,
		spools: spools.reduce((t, s) => t + s.spool_count, 0),
		filled,
		converted
	};
}
