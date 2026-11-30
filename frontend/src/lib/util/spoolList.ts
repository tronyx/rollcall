import type { Spool, SpoolFilter } from '#lib/api/types.ts';

/** How the dashboard orders spools. `default` is the server's order. */
export type SpoolSort = 'default' | 'remaining' | 'recent' | 'color';

export const SORTS: { value: SpoolSort; label: string }[] = [
	{ value: 'default', label: 'Brand and material' },
	{ value: 'remaining', label: 'Least left first' },
	{ value: 'recent', label: 'Recently changed' },
	{ value: 'color', label: 'Color' }
];

const TEXT = ['q', 'material_family', 'brand_id', 'location_id', 'color'] as const;
const FLAGS = ['low_stock', 'include_empty'] as const;

/** The dashboard's filters and sort from its address, so Back and bookmarks keep them. */
export function fromParams(p: { get(name: string): string | null }): {
	filter: SpoolFilter;
	sort: SpoolSort;
} {
	const filter: SpoolFilter = {};
	for (const k of TEXT) {
		const v = p.get(k);
		if (v) filter[k] = v;
	}
	for (const k of FLAGS) if (p.get(k) === '1') filter[k] = true;
	const s = p.get('sort');
	const sort = SORTS.some((x) => x.value === s) ? (s as SpoolSort) : 'default';
	return { filter, sort };
}

/** The address query for the dashboard's filters and sort; empty when nothing is set. */
export function toParams(filter: SpoolFilter, sort: SpoolSort): string {
	const p = new URLSearchParams();
	for (const k of TEXT) {
		const v = filter[k]?.trim();
		if (v) p.set(k, v);
	}
	for (const k of FLAGS) if (filter[k]) p.set(k, '1');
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
		f.material_family ||
		f.brand_id ||
		f.location_id ||
		f.color?.trim() ||
		f.status ||
		f.low_stock ||
		f.fields
	);
}
