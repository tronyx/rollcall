// Checks on what is typed for a deduction or a weigh-in, before it is sent:
// a slip of the finger should be caught on the page, and using a spool up
// should be something you meant.

import type { AppSettings, Spool } from '../api/types.ts';

type Weights = Pick<Spool, 'initial_weight_g' | 'remaining_weight_g' | 'spool_count'>;

/** The quick-deduct buttons' grams when the settings haven't loaded or say nothing. */
export const DEFAULT_QUICK: [number, number] = [10, 50];

/** The two quick-deduct amounts from the account's settings. */
export function quickAmounts(
	s: Pick<AppSettings, 'quick_deduct_1_g' | 'quick_deduct_2_g'> | null | undefined
): [number, number] {
	const ok = (v: number | null | undefined, fallback: number) =>
		typeof v === 'number' && Number.isFinite(v) && v > 0 ? v : fallback;
	return [ok(s?.quick_deduct_1_g, DEFAULT_QUICK[0]), ok(s?.quick_deduct_2_g, DEFAULT_QUICK[1])];
}

/** "−10g", "−2.5g": what a quick-deduct button says. */
export function quickLabel(g: number): string {
	return `−${Number(g.toFixed(1))}g`;
}

/**
 * The most a deduction typed by hand can be: what the entry could ever have
 * held, with the 10% the server allows for an overfilled spool. More is
 * refused there too.
 */
export function maxDeduct(s: Pick<Spool, 'initial_weight_g'>): number {
	return Math.round(s.initial_weight_g * 1.1 * 100) / 100;
}

/**
 * What taking `grams` off a spool would do: `ok`, `empties` (more than is
 * left, so it would take the rest and mark the spool used up: ask first),
 * or `impossible` (more than the spool ever held: a typo).
 */
export function checkDeduct(
	s: Pick<Spool, 'initial_weight_g' | 'remaining_weight_g'>,
	grams: number
): 'ok' | 'empties' | 'impossible' {
	if (grams > maxDeduct(s)) return 'impossible';
	return grams > s.remaining_weight_g ? 'empties' : 'ok';
}

/** Grams on the spool in use: an entry of several keeps the others full. */
export function inUseWeight(s: Weights): number {
	const count = Math.max(1, s.spool_count);
	if (count === 1) return s.remaining_weight_g;
	const each = s.initial_weight_g / count;
	if (each <= 0 || s.remaining_weight_g <= 0) return 0;
	const left = Math.min(count, Math.max(1, Math.ceil(s.remaining_weight_g / each - 1e-9)));
	return Math.round((s.remaining_weight_g - each * (left - 1)) * 100) / 100;
}

/**
 * What the scale should read for the spool as Rollcall knows it: the
 * filament on the spool in use plus the empty spool. Null without an empty
 * spool weight.
 */
export function expectedGross(s: Weights, tare: number | null | undefined): number | null {
	if (tare == null || Number.isNaN(tare)) return null;
	return Math.round((inUseWeight(s) + tare) * 10) / 10;
}

export interface ReadingCheck {
	/** Filament the reading leaves on the spool in use. */
	net: number;
	/**
	 * `ok`; `below_empty`: the reading is under the empty spool's weight,
	 * which can't be right for this spool; `empties`: it is exactly the empty
	 * spool, so nothing is left; `too_much`: more than a full spool holds
	 * (the server refuses it).
	 */
	kind: 'ok' | 'below_empty' | 'empties' | 'too_much';
}

/** What a scale reading would do to the spool, given the empty spool's weight. */
export function checkReading(s: Weights, gross: number, tare: number): ReadingCheck {
	const net = Math.max(0, Math.round((gross - tare) * 100) / 100);
	if (gross < tare) return { net, kind: 'below_empty' };
	if (net === 0) return { net, kind: 'empties' };
	// The whole entry may hold 10% over its label weight.
	const others = s.remaining_weight_g - inUseWeight(s);
	if (net + others > maxDeduct(s)) return { net, kind: 'too_much' };
	return { net, kind: 'ok' };
}
