import { describe, expect, it } from 'vitest';
import { known } from '#lib/drawings/catalog.ts';
import { makerPhoto } from './photos';

const files = Object.keys(import.meta.glob('./printers/*.webp'));

describe('maker photos', () => {
	it('finds a model however it is typed', () => {
		for (const typed of ['Bambu Lab X1 Carbon', 'X1C', 'bambu lab x1c']) {
			expect(makerPhoto('printer', typed)).toMatch(/bambu-lab-x1-carbon.*\.webp/);
		}
		expect(makerPhoto('printer', 'Snapmaker U1')).toMatch(/snapmaker-u1.*\.webp/);
	});

	it('has none for a model without a photo, an unknown one or a dryer', () => {
		expect(makerPhoto('printer', 'Bambu Lab P1P')).toBeNull();
		expect(makerPhoto('printer', 'Nothing Like It')).toBeNull();
		expect(makerPhoto('printer', null)).toBeNull();
		expect(makerPhoto('dryer', 'Bambu Lab X1C')).toBeNull();
	});

	it('names every photo after a printer in the catalog', () => {
		const stems = new Set(known('printer').map((k) => k.drawing));
		expect(files.length).toBeGreaterThan(0);
		for (const f of files) {
			expect(stems.has(f.replace('./printers/', '').replace('.webp', ''))).toBe(true);
		}
	});
});
