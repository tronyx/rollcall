import { describe, expect, it } from 'vitest';
import { catalogName, sourceJoiner } from './catalog.ts';

describe('catalog sources', () => {
	it('names a source in a sentence', () => {
		expect(catalogName('ofd')).toBe('the Open Filament Database');
		expect(catalogName('spoolmandb')).toBe('SpoolmanDB');
	});

	it('joins the credits', () => {
		const line = (s: ('ofd' | 'spoolmandb')[]) =>
			s.map((x, i) => sourceJoiner(i, s.length, x) + x).join('');
		expect(line(['ofd', 'spoolmandb'])).toBe('the ofd and spoolmandb');
		expect(line(['spoolmandb'])).toBe('spoolmandb');
	});
});
