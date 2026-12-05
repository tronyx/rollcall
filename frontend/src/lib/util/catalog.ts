import type { CatalogSource } from '#lib/api/types.ts';

/** Where each catalog source lives. */
export const CATALOG_LINKS: Record<CatalogSource, string> = {
	ofd: 'https://openfilamentdatabase.org/',
	spoolmandb: 'https://github.com/Donkie/SpoolmanDB'
};

/** Each source's name. */
export const CATALOG_LABELS: Record<CatalogSource, string> = {
	ofd: 'Open Filament Database',
	spoolmandb: 'SpoolmanDB'
};

/** A source's name in a sentence: "the Open Filament Database", "SpoolmanDB". */
export function catalogName(source: CatalogSource): string {
	return source === 'ofd' ? `the ${CATALOG_LABELS.ofd}` : CATALOG_LABELS[source];
}

/** "From the Open Filament Database and SpoolmanDB": the parts before each link. */
export function sourceJoiner(i: number, count: number, source: CatalogSource): string {
	const article = source === 'ofd' ? 'the ' : '';
	if (i === 0) return article;
	return (i === count - 1 ? ' and ' : ', ') + article;
}
