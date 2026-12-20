import type { Spool } from '#lib/api/types.ts';
import type { InPrinter } from '#lib/util/shelf.ts';

type Searchable = Pick<
	Spool,
	'brand_name' | 'product_name' | 'material_code' | 'color_name' | 'label_code' | 'location_name'
> & { in_printers?: readonly InPrinter[] };

function words(s: string): string[] {
	return s
		.toLowerCase()
		.replace(/^#/, '')
		.split(/[\s·,]+/)
		.filter(Boolean);
}

/**
 * Spools whose brand, product, material, color, label, location or the
 * printer they're loaded in contain every word typed. "pla black" finds
 * Bambu Lab PLA Basic in Black; "a12" finds the spool labelled A12; "x1c"
 * finds the spools loaded in the X1C.
 */
export function searchSpools<T extends Searchable>(spools: T[], query: string): T[] {
	const want = words(query);
	if (!want.length) return spools;
	return spools.filter((s) => {
		const hay = [
			s.brand_name,
			s.product_name,
			s.material_code,
			s.color_name,
			s.label_code,
			s.label_code ? `#${s.label_code}` : null,
			s.location_name,
			...(s.in_printers ?? []).map((p) => p.printer_name)
		]
			.filter(Boolean)
			.join(' ')
			.toLowerCase();
		return want.every((w) => hay.includes(w));
	});
}
