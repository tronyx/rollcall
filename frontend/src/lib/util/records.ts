import type { PrintRecord, UsageRecords } from '#lib/api/types.ts';
import { duration, grams } from './format';

/** One line of the Stats page's Records card. */
export type RecordRow = { label: string; name: string; detail: string; href: string | null };

/**
 * The records that have something to show, as lines for the card, in a fixed
 * order. `modelHref` makes the address of a model's page, so this stays pure.
 */
export function recordRows(r: UsageRecords, modelHref: (id: string) => string): RecordRow[] {
	const rows: RecordRow[] = [];
	const link = (id: string | null | undefined) => (id ? modelHref(id) : null);

	// A print's time and printer; prints from the slicer script have no printer.
	const timed = (p: PrintRecord) =>
		[p.duration_s != null ? duration(p.duration_s) : null, p.printer_name]
			.filter((x): x is string => !!x)
			.join(' · ');
	const printRow = (label: string, p: PrintRecord | null, detail: (p: PrintRecord) => string) => {
		if (p) rows.push({ label, name: p.name, detail: detail(p), href: link(p.model_id) });
	};

	const m = r.most_printed_model;
	if (m) {
		rows.push({
			label: 'Most printed model',
			name: m.name,
			detail: `${m.prints} ${m.prints === 1 ? 'print' : 'prints'}`,
			href: modelHref(m.id)
		});
	}
	const f = r.favorite_filament;
	if (f) {
		rows.push({
			label: 'Favorite filament',
			name: f.name,
			detail: `${grams(f.grams)} · ${f.prints} ${f.prints === 1 ? 'print' : 'prints'}`,
			href: null
		});
	}
	printRow('Longest print', r.longest_print, timed);
	printRow('Shortest print', r.shortest_print, timed);
	printRow('Most filament', r.most_filament, (p) => grams(p.grams));
	printRow('Least filament', r.least_filament, (p) => grams(p.grams));
	return rows;
}
