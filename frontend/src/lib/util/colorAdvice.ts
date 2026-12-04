import type { Spool } from '#lib/api/types.ts';

/** Hue in degrees, saturation and lightness from 0 to 1. */
export type Hsl = [number, number, number];

export function toHsl(hex: string | null | undefined): Hsl | null {
	const h = hex?.trim().replace('#', '');
	if (!h || !/^[0-9a-f]{6}$/i.test(h.slice(0, 6))) return null;
	const [r, g, b] = [0, 2, 4].map((i) => parseInt(h.slice(i, i + 2), 16) / 255);
	const max = Math.max(r, g, b);
	const min = Math.min(r, g, b);
	const l = (max + min) / 2;
	const d = max - min;
	if (d === 0) return [0, 0, l];
	const s = d / (1 - Math.abs(2 * l - 1));
	let hue: number;
	if (max === r) hue = ((g - b) / d + 6) % 6;
	else if (max === g) hue = (b - r) / d + 2;
	else hue = (r - g) / d + 4;
	return [hue * 60, s, l];
}

/** Black, white and greys, which go with anything and have no hue to pair. */
export function isNeutral(c: Hsl): boolean {
	return c[1] < 0.15 || c[2] < 0.1 || c[2] > 0.93;
}

/** How far apart two hues are around the wheel, 0 to 180. */
export function hueGap(a: number, b: number): number {
	const d = Math.abs(a - b) % 360;
	return d > 180 ? 360 - d : d;
}

/** The same color to the eye: close in hue and lightness, or two close neutrals. */
export function sameColor(a: Hsl, b: Hsl): boolean {
	const na = isNeutral(a);
	const nb = isNeutral(b);
	if (na || nb) return na && nb && Math.abs(a[2] - b[2]) < 0.2;
	return hueGap(a[0], b[0]) <= 25 && Math.abs(a[2] - b[2]) < 0.35;
}

/** Support materials, which don't go in a color scheme. */
const SUPPORT = new Set(['PVA', 'BVOH', 'HIPS', 'SUPPORT']);

/** The material's family, such as PLA for PLA-SILK or PLA+. */
export function family(code: string): string {
	const f = code.toUpperCase().split(/[-_ ]/)[0].replace(/\+$/, '');
	return f === 'ASA' ? 'ABS' : f;
}

/** Whether two spools can share a print: the same family, ABS with ASA, and no supports. */
export function printsWith(a: string, b: string): boolean {
	const fa = family(a);
	return !SUPPORT.has(fa) && fa === family(b);
}

/** Classic schemes, as turns of the color wheel from the spool's hue. */
export const SCHEMES = [
	{ id: 'complementary', label: 'Opposite', turns: [180] },
	{ id: 'analogous', label: 'Next to it', turns: [-30, 30] },
	{ id: 'triadic', label: 'Three-way', turns: [120, 240] },
	{ id: 'split', label: 'Split opposite', turns: [150, 210] }
] as const;

export interface Suggestion {
	id: (typeof SCHEMES)[number]['id'];
	label: string;
	spools: Spool[];
}

const inStock = (s: Spool) => s.status !== 'empty' && s.status !== 'archived';

/** One spool for each look: the first of spools that are the same color to the eye. */
function distinct(spools: Spool[]): Spool[] {
	const out: Spool[] = [];
	for (const s of spools) {
		const c = toHsl(s.color_hex);
		if (!c) continue;
		if (out.some((o) => sameColor(toHsl(o.color_hex)!, c))) continue;
		out.push(s);
	}
	return out;
}

/**
 * Your in-stock spools of a material that prints with `base` whose colors fit
 * each scheme, closest first. Empty for a neutral or unknown color.
 */
export function suggestions(base: Spool, all: Spool[], max = 4): Suggestion[] {
	const c = toHsl(base.color_hex);
	if (!c || isNeutral(c)) return [];
	const pool = all.filter(
		(s) =>
			s.id !== base.id &&
			inStock(s) &&
			printsWith(base.material_code, s.material_code) &&
			toHsl(s.color_hex) &&
			!isNeutral(toHsl(s.color_hex)!)
	);
	const out: Suggestion[] = [];
	// A spool shows under the first scheme it fits.
	const used = new Set<string>();
	for (const scheme of SCHEMES) {
		const scored = pool
			.map((s) => {
				const h = toHsl(s.color_hex)![0];
				const gap = Math.min(...scheme.turns.map((t) => hueGap(h, (c[0] + t + 360) % 360)));
				return { s, gap };
			})
			.filter((x) => x.gap <= 20 && !used.has(x.s.id))
			.sort((a, b) => a.gap - b.gap)
			.map((x) => x.s);
		const spools = distinct(scored).slice(0, max);
		for (const x of spools) used.add(x.id);
		if (spools.length) out.push({ id: scheme.id, label: scheme.label, spools });
	}
	return out;
}

/** A holiday or season and its colors. */
export interface Holiday {
	id: string;
	name: string;
	colors: string[];
	/** Its day, or first day, in a year. */
	start: (year: number) => Date;
	/** Its last day, when it lasts longer than one. */
	end?: (year: number) => Date;
}

/** Western Easter Sunday (the anonymous Gregorian computus). */
export function easter(year: number): Date {
	const a = year % 19;
	const b = Math.floor(year / 100);
	const c = year % 100;
	const d = Math.floor(b / 4);
	const e = b % 4;
	const f = Math.floor((b + 8) / 25);
	const g = Math.floor((b - f + 1) / 3);
	const h = (19 * a + b - d - g + 15) % 30;
	const i = Math.floor(c / 4);
	const k = c % 4;
	const l = (32 + 2 * e + 2 * i - h - k) % 7;
	const m = Math.floor((a + 11 * h + 22 * l) / 451);
	const month = Math.floor((h + l - 7 * m + 114) / 31);
	const day = ((h + l - 7 * m + 114) % 31) + 1;
	return new Date(year, month - 1, day);
}

/** The `n`th `weekday` (0 = Sunday) of a month, from 0. */
function nth(year: number, month: number, weekday: number, n: number): Date {
	const first = new Date(year, month, 1).getDay();
	return new Date(year, month, 1 + ((weekday - first + 7) % 7) + 7 * n);
}

export const HOLIDAYS: Holiday[] = [
	{
		id: 'new-year',
		name: "New Year's",
		colors: ['#D4AF37', '#C0C0C0', '#111111', '#FFFFFF'],
		start: (y) => new Date(y, 0, 1)
	},
	{
		id: 'valentines',
		name: "Valentine's Day",
		colors: ['#C8102E', '#F4A6C1', '#E0457B', '#FFFFFF'],
		start: (y) => new Date(y, 1, 14)
	},
	{
		id: 'st-patricks',
		name: "St. Patrick's Day",
		colors: ['#169B62', '#7CC242', '#FFFFFF', '#D4AF37'],
		start: (y) => new Date(y, 2, 17)
	},
	{
		id: 'easter',
		name: 'Easter',
		colors: ['#F7C6D9', '#FFF3A3', '#C8B6E2', '#B8E6C9', '#A7D3F2'],
		start: easter
	},
	{
		id: 'pride',
		name: 'Pride Month',
		colors: ['#E40303', '#FF8C00', '#FFED00', '#008026', '#004DFF', '#750787'],
		start: (y) => new Date(y, 5, 1),
		end: (y) => new Date(y, 5, 30)
	},
	{
		id: 'independence-day',
		name: 'Independence Day',
		colors: ['#B22234', '#FFFFFF', '#3C3B6E'],
		start: (y) => new Date(y, 6, 4)
	},
	{
		id: 'halloween',
		name: 'Halloween',
		colors: ['#F57C00', '#111111', '#6A1B9A', '#76FF03'],
		start: (y) => new Date(y, 9, 31)
	},
	{
		id: 'thanksgiving',
		name: 'Thanksgiving',
		colors: ['#D2691E', '#6B3E26', '#DAA520', '#8B1E1E'],
		start: (y) => nth(y, 10, 4, 3)
	},
	{
		id: 'christmas',
		name: 'Christmas',
		colors: ['#C8102E', '#1E7B34', '#FFFFFF', '#D4AF37'],
		start: (y) => new Date(y, 11, 25)
	}
];

/** Days a one-day holiday shows before its day. */
export const LEAD_DAYS = 14;

/** The holidays in season on `today`: from two weeks before a day, or through a month-long one. */
export function inSeason(today: Date, list: Holiday[] = HOLIDAYS): Holiday[] {
	const day = new Date(today.getFullYear(), today.getMonth(), today.getDate()).getTime();
	return list.filter((h) =>
		[today.getFullYear(), today.getFullYear() + 1].some((y) => {
			const start = h.start(y).getTime();
			if (h.end) return day >= start && day <= h.end(y).getTime();
			return day <= start && day >= start - LEAD_DAYS * 86_400_000;
		})
	);
}

export interface SeasonalSuggestion {
	holiday: Holiday;
	/** For each of the holiday's other colors, your spool of it, if any. */
	colors: { hex: string; spool: Spool | null }[];
}

/**
 * Holidays in season whose colors include the spool's own, with your in-stock
 * spools of the holiday's other colors.
 */
export function seasonal(base: Spool, all: Spool[], today = new Date()): SeasonalSuggestion[] {
	const c = toHsl(base.color_hex);
	if (!c) return [];
	const pool = all.filter(
		(s) => s.id !== base.id && inStock(s) && printsWith(base.material_code, s.material_code)
	);
	return inSeason(today)
		.filter((h) => h.colors.some((hex) => sameColor(toHsl(hex)!, c)))
		.map((h) => ({
			holiday: h,
			colors: h.colors
				.filter((hex) => !sameColor(toHsl(hex)!, c))
				.map((hex) => {
					const want = toHsl(hex)!;
					const spool =
						pool.find((s) => {
							const sc = toHsl(s.color_hex);
							return sc !== null && sameColor(sc, want);
						}) ?? null;
					return { hex, spool };
				})
		}));
}
