import type { CatalogSource } from '#lib/api/types.ts';

/** Where each catalog source lives. */
export const CATALOG_LINKS: Record<CatalogSource, string> = {
	ofd: 'https://openfilamentdatabase.org/',
	spoolmandb: 'https://github.com/Donkie/SpoolmanDB',
	rollcall: 'https://github.com/tronyx/rollcalldb'
};

/** Each source's name. */
export const CATALOG_LABELS: Record<CatalogSource, string> = {
	ofd: 'Open Filament Database',
	spoolmandb: 'SpoolmanDB',
	rollcall: 'Rollcall filament database'
};

/** Whether a source's name takes "the": SpoolmanDB doesn't. */
const article = (source: CatalogSource) => (source === 'spoolmandb' ? '' : 'the ');

/** A source's name in a sentence: "the Open Filament Database", "SpoolmanDB". */
export function catalogName(source: CatalogSource): string {
	return article(source) + CATALOG_LABELS[source];
}

/**
 * "From the Open Filament Database, SpoolmanDB and the Rollcall filament
 * database": the parts before each link.
 */
export function sourceJoiner(i: number, count: number, source: CatalogSource): string {
	const the = article(source);
	if (i === 0) return the;
	return (i === count - 1 ? ' and ' : ', ') + the;
}
