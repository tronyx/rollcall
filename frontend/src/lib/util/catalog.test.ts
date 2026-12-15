import { describe, expect, it } from 'vitest';
import type { CatalogSource } from '#lib/api/types.ts';
import { catalogName, sourceJoiner } from './catalog.ts';

describe('catalog sources', () => {
	it('names a source in a sentence', () => {
		expect(catalogName('ofd')).toBe('the Open Filament Database');
		expect(catalogName('spoolmandb')).toBe('SpoolmanDB');
		expect(catalogName('rollcall')).toBe('the Rollcall Filament Database');
	});

	it('joins the credits', () => {
		const line = (s: CatalogSource[]) => s.map((x, i) => sourceJoiner(i, s.length, x) + x).join('');
		expect(line(['ofd', 'spoolmandb'])).toBe('the ofd and spoolmandb');
		expect(line(['spoolmandb'])).toBe('spoolmandb');
		expect(line(['ofd', 'spoolmandb', 'rollcall'])).toBe('the ofd, spoolmandb and the rollcall');
	});
});
