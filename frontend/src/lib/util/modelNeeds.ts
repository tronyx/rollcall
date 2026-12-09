// What a model takes to print, from a sliced 3MF or its last print, and
// whether the spools in stock cover it. Doesn't need a browser.

import type { ModelFile, Print, Printer, Spool } from '#lib/api/types.ts';
import { colorDistance } from '#lib/util/prints.ts';

/** One filament a model needs. */
export interface Need {
	filament_type: string | null;
	color_hex: string | null;
	/** Null for a 3MF that wasn't sliced: it says which filaments, not how much. */
	grams: number | null;
}

/** A need, with the spools that can print it. */
export interface NeedInStock extends Need {
	/** Spools of this material and color still in stock, likeliest first. */
	spools: Spool[];
	/** Grams left across them. */
	have: number;
	/** 'yes' when there's enough (or any, when the grams aren't known),
	 *  'short' when some but not enough, 'no' when none. */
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

/** Whether a 3MF's plates came from slicing it, with grams. */
export function isSliced(f: ModelFile): boolean {
	return f.plates.some((p) => p.sliced);
}

/**
 * The sliced 3MF files of a model and the plates in each, then the model's
 * last print with grams, then 3MF projects saved without slicing (which say
 * only which filaments), as places its needs can come from.
 */
export function needsSources(files: ModelFile[], prints: Print[]): NeedsSource[] {
	const out: NeedsSource[] = [];
	for (const f of files) {
		if (isSliced(f)) out.push({ kind: 'plates', file: f, plate: null });
	}
	const last = prints.find((p) => p.slots.some((s) => s.grams != null && s.status !== 'skipped'));
	if (last) out.push({ kind: 'print', print: last });
	for (const f of files) {
		if (f.plates.length && !isSliced(f)) out.push({ kind: 'plates', file: f, plate: null });
	}
	return out;
}

/** The filaments a source says the model takes, the same color added up. */
export function needsOf(source: NeedsSource): Need[] {
	const raw: Need[] =
		source.kind === 'plates'
			? source.file.plates
					.filter((p) => source.plate == null || p.plate === source.plate)
					.flatMap((p) => p.filaments.map((f) => ({ ...f, grams: p.sliced ? f.grams : null })))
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
		if (!same) out.push({ ...n });
		else if (same.grams != null && n.grams != null) same.grams += n.grams;
	}
	for (const n of out) if (n.grams != null) n.grams = Math.round(n.grams * 100) / 100;
	return out.filter((n) => n.grams == null || n.grams > 0);
}

function sameMaterial(type: string | null, s: Spool): boolean {
	if (!type) return true;
	const t = type.toUpperCase();
	const m = s.material_code.toUpperCase();
	// "PLA" matches "PLA", "PLA+" and "PLA-CF"; "PETG" doesn't match "PET".
	return m === t || m.startsWith(t + '+') || m.startsWith(t + '-') || m.startsWith(t + ' ');
}

export function perGram(s: Spool): number | null {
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
		const grams = n.grams;
		if (grams == null) {
			// No grams, no cost.
		} else if (priced) {
			cost = { amount: perGram(priced)! * grams, currency: priced.currency, estimate: false };
		} else {
			// No spool of this color has a price: the material's average.
			const withPrice = material.filter((s) => perGram(s) != null);
			const currency = withPrice[0]?.currency;
			const same = withPrice.filter((s) => s.currency === currency);
			if (same.length) {
				const avg = same.reduce((t, s) => t + perGram(s)!, 0) / same.length;
				cost = { amount: avg * grams, currency, estimate: true };
			}
		}
		if (cost) cost.amount = Math.round(cost.amount * 100) / 100;
		return {
			...n,
			spools: matching,
			have,
			stock: have > 0 && (n.grams == null || have >= n.grams) ? 'yes' : have > 0 ? 'short' : 'no',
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

/** What printing a source takes in electricity. */
export interface PowerNeed {
	seconds: number;
	/** Null without the printer's watts. */
	kwh: number | null;
	/** Null without the watts or a rate per kWh. */
	cost: number | null;
}

/**
 * The electricity a source takes: the slicer's time for the plates (or the
 * print's own time), at its printer's watts (or the default printer's) and
 * your rate per kWh. Null when the time isn't known.
 */
export function powerOf(
	source: NeedsSource,
	printers: Printer[],
	ratePerKwh: number | null,
	/** A printer to use instead of the print's own or the default. */
	printerId: string | null = null
): PowerNeed | null {
	let seconds: number | null;
	if (source.kind === 'plates') {
		const plates = source.file.plates.filter(
			(p) => p.sliced && (source.plate == null || p.plate === source.plate)
		);
		seconds = plates.some((p) => p.seconds)
			? plates.reduce((t, p) => t + (p.seconds ?? 0), 0)
			: null;
	} else {
		seconds = source.print.duration_s;
		printerId ??= source.print.printer_id;
	}
	if (!seconds) return null;
	const watts =
		printers.find((p) => p.id === printerId)?.power_w ??
		printers.find((p) => p.is_default)?.power_w ??
		null;
	const kwh = watts ? Math.round(((seconds / 3600) * watts) / 10) / 100 : null;
	const cost =
		watts && ratePerKwh != null
			? Math.round((seconds / 3600) * (watts / 1000) * ratePerKwh * 100) / 100
			: null;
	return { seconds, kwh, cost };
}
