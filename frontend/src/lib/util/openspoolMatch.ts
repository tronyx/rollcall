// An OpenSpool tag Rollcall didn't write has no spool id, only the filament:
// the spools of yours it could be, best first, or a new spool filled in from it.

import type { Filament, FilamentLook, Finish, ParseDraft, Spool } from '#lib/api/types.ts';
import { family } from './colorAdvice.ts';
import { sameBrand } from './labelMatch.ts';
import { colorDistance } from './prints.ts';
import { slicerFilamentType } from './slicer.ts';

/** How many spools the scan offers at most. */
export const MAX_OPENSPOOL_MATCHES = 5;

/** What a tag says, tidied: numbers as numbers, the color as `#RRGGBB`. */
export interface OpenSpoolRead {
	/** Null for none or `Generic`, which says nothing of the maker. */
	brand: string | null;
	type: string | null;
	color_hex: string | null;
	min_temp: number | null;
	max_temp: number | null;
	bed_min_temp: number | null;
	bed_max_temp: number | null;
	subtype: string | null;
}

type Temps = Pick<Filament, 'id' | 'nozzle_temp_min_c' | 'nozzle_temp_max_c'>;

function text(v: unknown): string | null {
	if (typeof v === 'number' && Number.isFinite(v)) return String(v);
	if (typeof v !== 'string') return null;
	return v.trim() || null;
}

function num(v: unknown): number | null {
	const t = text(v);
	if (t == null) return null;
	const n = Number(t);
	return Number.isFinite(n) ? n : null;
}

/** The tag's fields. Writers differ: numbers or strings, `#` or not, alpha or not. */
export function readOpenSpool(tag: Record<string, unknown>): OpenSpoolRead {
	const brand = text(tag.brand);
	const hex = text(tag.color_hex)?.replace(/^#/, '') ?? '';
	return {
		brand: brand && brand.toLowerCase() !== 'generic' ? brand : null,
		type: text(tag.type)?.toUpperCase() ?? null,
		color_hex: /^[0-9a-f]{6}(?:[0-9a-f]{2})?$/i.test(hex)
			? `#${hex.slice(0, 6).toUpperCase()}`
			: null,
		min_temp: num(tag.min_temp),
		max_temp: num(tag.max_temp),
		bed_min_temp: num(tag.bed_min_temp),
		bed_max_temp: num(tag.bed_max_temp),
		subtype: text(tag.subtype)
	};
}

// Subtypes as other apps write them, as Rollcall's finishes. Basic is plain.
const FINISHES: Record<string, Finish | null> = {
	basic: null,
	glossy: 'glossy',
	matte: 'matte',
	silk: 'silk',
	'silk+': 'silk',
	translucent: 'translucent',
	transparent: 'translucent',
	sparkle: 'sparkle',
	galaxy: 'sparkle',
	glow: 'glow',
	marble: 'marble',
	wood: 'wood',
	cf: 'carbon',
	carbon: 'carbon'
};

/** The finish a subtype names: undefined when it names none Rollcall knows (HF, Rapid). */
function subtypeFinish(subtype: string | null): Finish | null | undefined {
	return subtype == null ? null : FINISHES[subtype.toLowerCase()];
}

// How far a spool's color can be from the tag's and still be offered: about
// a shade lighter or darker of the same color.
const CLOSE = 100;

/**
 * How far a spool is from the tag, lower is closer; null when it can't be the
 * tag's spool: another material family, another named brand, a color far off.
 * The color counts most, then the exact material and the finish, and the
 * nozzle temperatures break ties.
 */
function distance(s: Spool, temps: Temps | undefined, t: OpenSpoolRead): number | null {
	if (t.type && family(s.material_code) !== family(t.type)) return null;
	if (t.brand && !sameBrand(s.brand_name, t.brand)) return null;
	let d = 0;
	if (t.color_hex) {
		const gap = colorDistance(t.color_hex, s.color_hex);
		if (gap > CLOSE) return null;
		d += gap;
	}
	const type = slicerFilamentType(s.material_code) ?? s.material_code.toUpperCase();
	if (t.type && type !== t.type) d += 15;
	const finish = subtypeFinish(t.subtype);
	if (finish === null ? s.finish != null && s.finish !== 'glossy' : finish && s.finish !== finish)
		d += 10;
	const lo = temps?.nozzle_temp_min_c;
	const hi = temps?.nozzle_temp_max_c;
	if (t.min_temp != null && t.max_temp != null && lo != null && hi != null)
		d += (Math.abs(lo - t.min_temp) + Math.abs(hi - t.max_temp)) / 10;
	else d += 2;
	return d;
}

/** Your spools that could be the tag's, best first, at most `MAX_OPENSPOOL_MATCHES`. */
export function openSpoolMatches(spools: Spool[], filaments: Temps[], t: OpenSpoolRead): Spool[] {
	const temps = new Map(filaments.map((f) => [f.id, f]));
	return spools
		.map((s, i) => ({ s, i, d: distance(s, temps.get(s.filament_id), t) }))
		.filter((x): x is { s: Spool; i: number; d: number } => x.d != null)
		.sort((a, b) => a.d - b.d || a.i - b.i)
		.slice(0, MAX_OPENSPOOL_MATCHES)
		.map((x) => x.s);
}

/**
 * A temperature range from another app's tag, as the form takes it: whole
 * degrees, low end first, one end standing for both when the other is
 * missing, and nothing at or below zero.
 */
function range(lo: number | null, hi: number | null): [number | null, number | null] {
	const ok = (v: number | null) => (v != null && v > 0 ? Math.round(v) : null);
	const a = ok(lo) ?? ok(hi);
	const b = ok(hi) ?? ok(lo);
	if (a == null || b == null) return [null, null];
	return a > b ? [b, a] : [a, b];
}

/** "Add spool" filled in from the tag. The color's name is yours to give. */
export function openSpoolDraft(t: OpenSpoolRead): ParseDraft & FilamentLook {
	const [nozzleMin, nozzleMax] = range(t.min_temp, t.max_temp);
	const [bedMin, bedMax] = range(t.bed_min_temp, t.bed_max_temp);
	return {
		brand_name: t.brand,
		material_code: t.type,
		product_name: null,
		color_name: null,
		color_hex: t.color_hex,
		color_hexes: t.color_hex ? [t.color_hex] : [],
		multi_color: null,
		finish: subtypeFinish(t.subtype) ?? null,
		title: null,
		image_url: null,
		diameter_mm: null,
		nominal_weight_g: null,
		price: null,
		currency: null,
		lot_number: null,
		nozzle_temp_min_c: nozzleMin,
		nozzle_temp_max_c: nozzleMax,
		bed_temp_min_c: bedMin,
		bed_temp_max_c: bedMax,
		print_speed_min_mm_s: null,
		print_speed_max_mm_s: null,
		drying_temp_c: null,
		drying_time_min: null
	};
}
