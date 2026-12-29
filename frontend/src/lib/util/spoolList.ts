import type { Spool, SpoolFilter } from '#lib/api/types.ts';
import { FINISHES } from './finish.ts';

/** How the dashboard orders spools. `default` is the server's order. */
export type SpoolSort = 'default' | 'remaining' | 'recent' | 'color';

export const SORTS: { value: SpoolSort; label: string }[] = [
	{ value: 'default', label: 'Brand and material' },
	{ value: 'remaining', label: 'Least left first' },
	{ value: 'recent', label: 'Recently changed' },
	{ value: 'color', label: 'Color' }
];

const TEXT = [
	'q',
	'material',
	'material_family',
	'brand_id',
	'location_id',
	'printer_id',
	'color'
] as const;
const FLAGS = [
	'low_stock',
	'include_empty',
	'favorite',
	'no_location',
	'no_price',
	'not_checked'
] as const;

/** The spool statuses, as the Status filter lists them. */
export const STATUSES = [
	{ value: 'sealed', label: 'Sealed' },
	{ value: 'active', label: 'Open' },
	{ value: 'drying', label: 'Drying' },
	{ value: 'empty', label: 'Empty' },
	{ value: 'archived', label: 'Archived' }
] as const;

/** The statuses a spool can be set to from `current`: a used-up or archived one has nothing to dry. */
export function statusChoices(current: string) {
	return current === 'empty' || current === 'archived'
		? STATUSES.filter((s) => s.value !== 'drying')
		: STATUSES;
}

/** The known values of a comma-separated list, in the list's own order; undefined for none. */
function known(raw: string | null, allowed: readonly { value: string }[]): string | undefined {
	const got = new Set((raw ?? '').split(',').map((v) => v.trim()));
	const kept = allowed.map((a) => a.value).filter((v) => got.has(v));
	return kept.length ? kept.join(',') : undefined;
}

/** How a printer is told from a location among the Location filter's values. */
export const PRINTER_PLACE = 'printer:';
/** The Location filter's value for spools in no location and no printer. */
export const NO_PLACE = 'none';

type Places = Pick<SpoolFilter, 'location_id' | 'printer_id' | 'no_location'>;

/** The Location filter's values: None, the locations, then the printers marked as such. */
export function joinPlaces(f: Places): string | undefined {
	const printers = (f.printer_id ?? '').split(',').filter(Boolean);
	const all = [
		...(f.no_location ? [NO_PLACE] : []),
		...(f.location_id ?? '').split(',').filter(Boolean),
		...printers.map((id) => PRINTER_PLACE + id)
	];
	return all.length ? all.join(',') : undefined;
}

/** The Location filter's values back as the places the server takes. */
export function splitPlaces(value: string | undefined): Places {
	const values = (value ?? '').split(',').filter(Boolean);
	const printers = values.filter((v) => v.startsWith(PRINTER_PLACE));
	const locations = values.filter((v) => !v.startsWith(PRINTER_PLACE) && v !== NO_PLACE);
	return {
		location_id: locations.length ? locations.join(',') : undefined,
		printer_id: printers.length
			? printers.map((v) => v.slice(PRINTER_PLACE.length)).join(',')
			: undefined,
		no_location: values.includes(NO_PLACE) || undefined
	};
}

/** The color chips on the dashboard, each a family of hues. */
export const COLOR_FAMILIES = [
	{ id: 'red', label: 'Red', swatch: '#dc2626' },
	{ id: 'orange', label: 'Orange', swatch: '#f97316' },
	{ id: 'yellow', label: 'Yellow', swatch: '#facc15' },
	{ id: 'green', label: 'Green', swatch: '#16a34a' },
	{ id: 'blue', label: 'Blue', swatch: '#2563eb' },
	{ id: 'purple', label: 'Purple', swatch: '#9333ea' },
	{ id: 'pink', label: 'Pink', swatch: '#ec4899' },
	{ id: 'brown', label: 'Brown', swatch: '#92400e' },
	{ id: 'black', label: 'Black', swatch: '#111827' },
	{ id: 'grey', label: 'Grey', swatch: '#9ca3af' },
	{ id: 'white', label: 'White', swatch: '#ffffff' }
] as const;
export type ColorFamily = (typeof COLOR_FAMILIES)[number]['id'];

function hsl(hex: string | null): [number, number, number] | null {
	const h = hex?.replace('#', '');
	if (!h || h.length < 6 || !/^[0-9a-f]{6}/i.test(h)) return null;
	const [r, g, b] = [0, 2, 4].map((i) => parseInt(h.slice(i, i + 2), 16) / 255);
	const max = Math.max(r, g, b);
	const min = Math.min(r, g, b);
	const l = (max + min) / 2;
	const d = max - min;
	if (d === 0) return [0, 0, l];
	const sat = d / (1 - Math.abs(2 * l - 1));
	let hue: number;
	if (max === r) hue = ((g - b) / d + 6) % 6;
	else if (max === g) hue = (b - r) / d + 2;
	else hue = (r - g) / d + 4;
	return [hue * 60, sat, l];
}

/** Which color chip a swatch belongs to; null without a color. */
export function colorFamily(hex: string | null): ColorFamily | null {
	const c = hsl(hex);
	if (!c) return null;
	const [h, s, l] = c;
	if (l < 0.13) return 'black';
	if (l > 0.9) return 'white';
	if (s < 0.15) return l < 0.3 ? 'black' : l > 0.8 ? 'white' : 'grey';
	if (h < 15 || h >= 345) return l < 0.3 ? 'brown' : 'red';
	if (h < 45) return l < 0.4 || s < 0.45 ? 'brown' : 'orange';
	if (h < 70) return l < 0.3 ? 'brown' : 'yellow';
	if (h < 170) return 'green';
	if (h < 255) return 'blue';
	if (h < 290) return 'purple';
	return 'pink';
}

/** The dashboard's filters and sort from its address, so Back and bookmarks keep them. */
export function fromParams(p: { get(name: string): string | null }): {
	filter: SpoolFilter;
	sort: SpoolSort;
	hue: ColorFamily | '';
} {
	const filter: SpoolFilter = {};
	for (const k of TEXT) {
		const v = p.get(k);
		if (v) filter[k] = v;
	}
	for (const k of FLAGS) if (p.get(k) === '1') filter[k] = true;
	const finish = known(p.get('finish'), FINISHES);
	if (finish) filter.finish = finish;
	const status = known(p.get('status'), STATUSES);
	if (status) filter.status = status;
	const s = p.get('sort');
	const sort = SORTS.some((x) => x.value === s) ? (s as SpoolSort) : 'default';
	const h = p.get('hue');
	const hue = COLOR_FAMILIES.some((f) => f.id === h) ? (h as ColorFamily) : '';
	return { filter, sort, hue };
}

/** The address query for the dashboard's filters and sort; empty when nothing is set. */
export function toParams(filter: SpoolFilter, sort: SpoolSort, hue: ColorFamily | '' = ''): string {
	const p = new URLSearchParams();
	for (const k of TEXT) {
		const v = filter[k]?.trim();
		if (v) p.set(k, v);
	}
	if (filter.finish) p.set('finish', filter.finish);
	if (filter.status) p.set('status', filter.status);
	for (const k of FLAGS) if (filter[k]) p.set(k, '1');
	if (hue) p.set('hue', hue);
	if (sort !== 'default') p.set('sort', sort);
	const q = p.toString();
	return q ? `?${q}` : '';
}

/** Hue then lightness, with greys and unknown colors last. */
function colorKey(hex: string | null): number {
	const h = hex?.replace('#', '');
	if (!h || h.length < 6) return 1e6;
	const [r, g, b] = [0, 2, 4].map((i) => parseInt(h.slice(i, i + 2), 16) / 255);
	const max = Math.max(r, g, b);
	const min = Math.min(r, g, b);
	const l = (max + min) / 2;
	if (max - min < 0.08) return 1e5 + (1 - l) * 100;
	let hue: number;
	if (max === r) hue = ((g - b) / (max - min) + 6) % 6;
	else if (max === g) hue = (b - r) / (max - min) + 2;
	else hue = (r - g) / (max - min) + 4;
	return hue * 1000 + (1 - l) * 100;
}

export function sortSpools(spools: Spool[], sort: SpoolSort): Spool[] {
	if (sort === 'default') return spools;
	const out = [...spools];
	if (sort === 'remaining') out.sort((a, b) => a.remaining_weight_g - b.remaining_weight_g);
	else if (sort === 'recent') out.sort((a, b) => b.updated_at.localeCompare(a.updated_at));
	else out.sort((a, b) => colorKey(a.color_hex) - colorKey(b.color_hex));
	return out;
}

/** Whether any filter narrows the list (showing empty spools only widens it). */
export function filtering(f: SpoolFilter): boolean {
	return !!(
		f.q?.trim() ||
		f.material ||
		f.material_family ||
		f.brand_id ||
		f.location_id ||
		f.printer_id ||
		f.no_location ||
		f.color?.trim() ||
		f.finish ||
		f.status ||
		f.low_stock ||
		f.favorite ||
		f.no_price ||
		f.not_checked ||
		f.fields
	);
}

/** What was typed for a new spool's filament. */
export type TypedFilament = {
	brand_name: string;
	material_code: string;
	product_name?: string | null;
	color_name: string;
};

/**
 * Your spools of the filament being typed in "Add spool": the same brand,
 * material and color (and product line, when one is typed), whatever the
 * letter case. The newest comes first, so it is the one bought again.
 */
export function sameFilament(spools: Spool[], typed: TypedFilament): Spool[] {
	const norm = (v: string | null | undefined) => (v ?? '').trim().toLowerCase();
	const brand = norm(typed.brand_name);
	const color = norm(typed.color_name);
	const product = norm(typed.product_name);
	if (!brand || !color || !typed.material_code) return [];
	return spools
		.filter(
			(s) =>
				s.access === 'owner' &&
				norm(s.brand_name) === brand &&
				s.material_code === typed.material_code &&
				norm(s.color_name) === color &&
				(!product || norm(s.product_name) === product)
		)
		.sort((a, b) => b.created_at.localeCompare(a.created_at));
}

const VIEW_KEY = 'rollcall.compact';

/** Whether this browser last showed the dashboard as rows, not cards. */
export function savedCompact(): boolean {
	try {
		return localStorage.getItem(VIEW_KEY) === '1';
	} catch {
		return false;
	}
}

export function saveCompact(compact: boolean) {
	try {
		localStorage.setItem(VIEW_KEY, compact ? '1' : '0');
	} catch {
		// Private windows may refuse; the view still works for this visit.
	}
}

const MATERIALS_KEY = 'rollcall.materials';

/** Whether this browser last had the dashboard's materials open; null when never chosen. */
export function savedMaterialsOpen(): boolean | null {
	try {
		const saved = localStorage.getItem(MATERIALS_KEY);
		return saved === null ? null : saved === '1';
	} catch {
		return null;
	}
}

export function saveMaterialsOpen(open: boolean) {
	try {
		localStorage.setItem(MATERIALS_KEY, open ? '1' : '0');
	} catch {
		// As above.
	}
}
