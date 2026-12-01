// Empty spool weights from spoolz (github.com/jtrmal/spoolz, public domain),
// matched to a spool's brand so the form can suggest a weight.

import type { KnownSpool } from '#lib/api/types.ts';

function words(s: string): string[] {
	return s
		.toLowerCase()
		.split(/[^a-z0-9+]+/)
		.filter(Boolean);
}

/** Whether `needle`'s words appear in a row in `hay`. */
function contains(hay: string[], needle: string[]): boolean {
	if (!needle.length) return false;
	for (let i = 0; i + needle.length <= hay.length; i++) {
		if (needle.every((w, j) => hay[i + j] === w)) return true;
	}
	return false;
}

/**
 * The known spools of a brand, the ones that name the material first, then
 * by name. "Devil Design" finds "Devil Design PLA"; case and punctuation
 * don't matter.
 */
export function weightsForBrand(
	known: KnownSpool[],
	brand: string,
	material = '',
	limit = 6
): KnownSpool[] {
	const b = words(brand);
	const m = words(material);
	const named = (k: KnownSpool) => (m.length && contains(words(k.name), m) ? 0 : 1);
	return known
		.filter((k) => contains(words(k.name), b))
		.sort((x, y) => named(x) - named(y) || x.name.localeCompare(y.name))
		.slice(0, limit);
}
