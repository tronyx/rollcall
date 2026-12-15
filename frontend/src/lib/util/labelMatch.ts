// Read a label: the catalog entries that are the filament on the label, so a
// read label fills in the catalog's record instead of a new filament when
// there is one.
import type { CatalogEntry, CatalogSize, ParseDraft } from '#lib/api/types.ts';

type Read = Pick<
	ParseDraft,
	| 'brand_name'
	| 'material_code'
	| 'product_name'
	| 'color_name'
	| 'diameter_mm'
	| 'nominal_weight_g'
>;

/** How many matches the page offers at most. */
export const MAX_LABEL_MATCHES = 5;

// A "+" between words joins the colors of a filament of several
// ("Red+Yellow+Blue"); one at a word's end is part of it ("PLA+").
const words = (s: string | null | undefined) =>
	(s ?? '')
		.toLowerCase()
		.normalize('NFKD')
		.replace(/[̀-ͯ]/g, '')
		.replace(/(?<=[\p{L}\p{N}])\+(?=[\p{L}\p{N}])/gu, ' ')
		.split(/[^\p{L}\p{N}+]+/u)
		.filter(Boolean);

const same = (a: string | null | undefined, b: string | null | undefined) =>
	words(a).join(' ') === words(b).join(' ');

// "Bambu" on a box is the catalog's "Bambu Lab": every word of the shorter
// name is in the longer one.
function sameBrand(a: string | null | undefined, b: string | null | undefined) {
	const [x, y] = [words(a), words(b)].sort((p, q) => p.length - q.length);
	return x.length > 0 && x.every((w) => y.includes(w));
}

/**
 * The searches to try, most exact first. The catalog finds entries with every
 * word, so a word the label adds that the catalog doesn't have ("Galaxy Blue
 * PETG 1.75") finds nothing; the later searches drop words.
 */
export function labelQueries(d: Read): string[] {
	const brand = words(d.brand_name).join(' ');
	if (!brand) return [];
	const color = words(d.color_name).filter((w) => !words(d.material_code).includes(w));
	const material = words(d.material_code).join(' ');
	const qs = [
		[brand, material, ...color],
		[brand, ...color],
		color.length > 1 ? [brand, material, color[color.length - 1]] : [],
		[brand, material]
	]
		.map((q) => q.filter(Boolean).join(' '))
		.filter((q) => q.split(' ').length > 1);
	return [...new Set(qs)];
}

/** How well a catalog entry fits what the label says; 0 is not at all. */
export function labelScore(e: CatalogEntry, d: Read): number {
	if (!sameBrand(e.brand_name, d.brand_name)) return 0;
	if (d.material_code && !same(e.material_code, d.material_code)) return 0;
	const read = words(d.color_name);
	const theirs = words(e.color_name);
	const shared = read.filter((w) => theirs.includes(w)).length;
	// A color was read and none of it is this entry's.
	if (read.length && !shared) return 0;
	let score = 1 + shared;
	if (read.length && same(e.color_name, d.color_name)) score += 5;
	if (d.product_name) {
		const product = words(d.product_name);
		score += words(e.product_name).filter((w) => product.includes(w)).length;
	}
	if (d.diameter_mm && e.sizes.some((s) => s.diameter_mm === d.diameter_mm)) score += 1;
	if (e.discontinued) score -= 1;
	return Math.max(score, 1);
}

/** The best-fitting entries, best first, at most `MAX_LABEL_MATCHES`. */
export function labelMatches(entries: CatalogEntry[], d: Read): CatalogEntry[] {
	return entries
		.map((e, i) => ({ e, i, s: labelScore(e, d) }))
		.filter((x) => x.s > 0)
		.sort((a, b) => b.s - a.s || a.i - b.i)
		.slice(0, MAX_LABEL_MATCHES)
		.map((x) => x.e);
}

/** The size the label is for, else the entry's first. */
export function labelSize(e: CatalogEntry, d: Read): CatalogSize | null {
	const fits = (s: CatalogSize) =>
		(!d.nominal_weight_g || s.weight_g === d.nominal_weight_g) &&
		(!d.diameter_mm || s.diameter_mm === d.diameter_mm);
	return e.sizes.find(fits) ?? e.sizes[0] ?? null;
}
