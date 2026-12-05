// What a model takes to print, from a sliced 3MF or its last print, and
// whether the spools in stock cover it. Doesn't need a browser.

import type { ModelFile, Print, Spool } from '#lib/api/types.ts';
import { colorDistance } from '#lib/util/prints.ts';

/** One filament a model needs. */
export interface Need {
	filament_type: string | null;
	color_hex: string | null;
	grams: number;
}

/** A need, with the spools that can print it. */
export interface NeedInStock extends Need {
	/** Spools of this material and color still in stock, likeliest first. */
	spools: Spool[];
	/** Grams left across them. */
	have: number;
	/** 'yes' when there's enough, 'short' when some but not enough, 'no' when none. */
	stock: 'yes' | 'short' | 'no';
	/** What the grams cost, from the first spool with a price (or the
	 *  material's average when none in this color has one). */
	cost: { amount: number; currency: string; estimate: boolean } | null;
}

/** How far apart a slicer's color and a spool's can be and still match. */
export const SAME_COLOR = 40;

const IN_STOCK = new Set(['active', 'drying', 'sealed']);

/** Where the needs come from, for the page to say. */
export type NeedsSource =
	{ kind: 'plates'; file: ModelFile; plate: number | null } | { kind: 'print'; print: Print };

/**
 * The sliced 3MF files of a model and the plates in each, then the model's
 * last print with grams, as places its needs can come from.
 */
export function needsSources(files: ModelFile[], prints: Print[]): NeedsSource[] {
	const out: NeedsSource[] = [];
	for (const f of files) {
		if (!f.plates.length) continue;
		out.push({ kind: 'plates', file: f, plate: null });
	}
	const last = prints.find((p) => p.slots.some((s) => s.grams != null && s.status !== 'skipped'));
	if (last) out.push({ kind: 'print', print: last });
	return out;
}

/** The filaments a source says the model takes, the same color added up. */
export function needsOf(source: NeedsSource): Need[] {
	const raw: Need[] =
		source.kind === 'plates'
			? source.file.plates
					.filter((p) => source.plate == null || p.plate === source.plate)
					.flatMap((p) => p.filaments)
			: source.print.slots
					.filter((s) => s.grams != null && s.status !== 'skipped')
					.map((s) => ({
						filament_type: s.filament_type,
						color_hex: s.color_hex ?? s.spool?.color_hex ?? null,
						grams: s.grams!
					}));
	const out: Need[] = [];
	for (const n of raw) {
		const same = out.find(
			(o) =>
				(o.filament_type ?? '').toUpperCase() === (n.filament_type ?? '').toUpperCase() &&
				(o.color_hex ?? '').toUpperCase() === (n.color_hex ?? '').toUpperCase()
		);
		if (same) same.grams += n.grams;
		else out.push({ ...n });
	}
	for (const n of out) n.grams = Math.round(n.grams * 100) / 100;
	return out.filter((n) => n.grams > 0);
}

function sameMaterial(type: string | null, s: Spool): boolean {
	if (!type) return true;
	const t = type.toUpperCase();
	const m = s.material_code.toUpperCase();
	// "PLA" matches "PLA", "PLA+" and "PLA-CF"; "PETG" doesn't match "PET".
	return m === t || m.startsWith(t + '+') || m.startsWith(t + '-') || m.startsWith(t + ' ');
}

function perGram(s: Spool): number | null {
	return s.purchase_price != null && s.initial_weight_g > 0
		? s.purchase_price / s.initial_weight_g
		: null;
}

/** Checks each need against the spools in stock. */
export function checkStock(needs: Need[], spools: Spool[]): NeedInStock[] {
	const stocked = spools.filter((s) => IN_STOCK.has(s.status) && s.remaining_weight_g > 0);
	return needs.map((n) => {
		const material = stocked.filter((s) => sameMaterial(n.filament_type, s));
		const matching = material
			.filter((s) => !n.color_hex || colorDistance(n.color_hex, s.color_hex) <= SAME_COLOR)
			.sort(
				(a, b) =>
					colorDistance(n.color_hex, a.color_hex) - colorDistance(n.color_hex, b.color_hex) ||
					(a.status === 'sealed' ? 1 : 0) - (b.status === 'sealed' ? 1 : 0) ||
					b.remaining_weight_g - a.remaining_weight_g
			);
		const have = Math.round(matching.reduce((g, s) => g + s.remaining_weight_g, 0) * 10) / 10;
		const priced = matching.find((s) => perGram(s) != null);
		let cost: NeedInStock['cost'] = null;
		if (priced) {
			cost = { amount: perGram(priced)! * n.grams, currency: priced.currency, estimate: false };
		} else {
			// No spool of this color has a price: the material's average.
			const withPrice = material.filter((s) => perGram(s) != null);
			const currency = withPrice[0]?.currency;
			const same = withPrice.filter((s) => s.currency === currency);
			if (same.length) {
				const avg = same.reduce((t, s) => t + perGram(s)!, 0) / same.length;
				cost = { amount: avg * n.grams, currency, estimate: true };
			}
		}
		if (cost) cost.amount = Math.round(cost.amount * 100) / 100;
		return {
			...n,
			spools: matching,
			have,
			stock: have >= n.grams ? 'yes' : have > 0 ? 'short' : 'no',
			cost
		};
	});
}

/** The filament cost of all the needs, per currency. */
export function totalCost(needs: NeedInStock[]): Record<string, number> {
	const out: Record<string, number> = {};
	for (const n of needs) {
		if (!n.cost) continue;
		out[n.cost.currency] = Math.round(((out[n.cost.currency] ?? 0) + n.cost.amount) * 100) / 100;
	}
	return out;
}
