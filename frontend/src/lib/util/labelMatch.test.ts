import { describe, expect, it } from 'vitest';
import type { CatalogEntry } from '#lib/api/types.ts';
import { labelMatches, labelQueries, labelSize } from './labelMatch.ts';

const read = {
	brand_name: 'Polymaker',
	material_code: 'PETG',
	product_name: 'PolyLite PETG',
	color_name: 'Galaxy Blue',
	diameter_mm: 1.75,
	nominal_weight_g: 1000
};

const entry = (over: Partial<CatalogEntry>): CatalogEntry =>
	({
		brand_name: 'Polymaker',
		material_code: 'PETG',
		product_name: 'PolyLite',
		color_name: 'Blue',
		discontinued: false,
		sizes: [{ weight_g: 1000, diameter_mm: 1.75, tare_g: null, discontinued: false }],
		...over
	}) as CatalogEntry;

describe('labelQueries', () => {
	it('tries brand, material and color first, then fewer words', () => {
		expect(labelQueries(read)).toEqual([
			'polymaker petg galaxy blue',
			'polymaker galaxy blue',
			'polymaker petg blue',
			'polymaker petg'
		]);
	});

	it('leaves the material out of the color, and needs a brand', () => {
		expect(labelQueries({ ...read, color_name: 'PETG Red' })[0]).toBe('polymaker petg red');
		expect(labelQueries({ ...read, brand_name: null })).toEqual([]);
	});
});

describe('labelMatches', () => {
	it('reads the colors of a filament of several apart', () => {
		const silk = {
			brand_name: 'GIANTARM',
			material_code: 'PLA-SILK',
			product_name: null,
			color_name: 'Red+Yellow+Blue',
			diameter_mm: 1.75,
			nominal_weight_g: 1000
		};
		expect(labelQueries(silk)[0]).toBe('giantarm pla silk red yellow blue');
		const found = labelMatches(
			[
				entry({ brand_name: 'GIANTARM', material_code: 'PLA-SILK', color_name: 'Red Yellow Blue' }),
				entry({ brand_name: 'GIANTARM', material_code: 'PLA-SILK', color_name: 'Green' })
			],
			silk
		);
		expect(found.map((e) => e.color_name)).toEqual(['Red Yellow Blue']);
		// A "+" after a material is part of it.
		expect(labelQueries({ ...read, material_code: 'PLA+' })[0]).toBe('polymaker pla+ galaxy blue');
	});

	it('keeps the brand and material read, best color first', () => {
		const found = labelMatches(
			[
				entry({ color_name: 'Blue' }),
				entry({ color_name: 'Galaxy Blue' }),
				entry({ color_name: 'Red' }),
				entry({ brand_name: 'Elegoo', color_name: 'Galaxy Blue' }),
				entry({ material_code: 'PLA', color_name: 'Galaxy Blue' })
			],
			read
		);
		expect(found.map((e) => e.color_name)).toEqual(['Galaxy Blue', 'Blue']);
	});

	it('ignores case and accents', () => {
		const found = labelMatches([entry({ brand_name: 'POLYMAKER', color_name: 'galaxy blué' })], {
			...read,
			color_name: 'Galaxy Blue'
		});
		expect(found).toHaveLength(1);
	});

	it("takes a short brand name for the catalog's longer one", () => {
		const found = labelMatches([entry({ brand_name: 'Bambu Lab', color_name: 'Galaxy Blue' })], {
			...read,
			brand_name: 'Bambu'
		});
		expect(found).toHaveLength(1);
	});
});

describe('labelSize', () => {
	it('picks the size on the label, else the first', () => {
		const e = entry({
			sizes: [
				{
					weight_g: 250,
					diameter_mm: 1.75,
					tare_g: null,
					discontinued: false,
					from_id: null,
					barcodes: []
				},
				{
					weight_g: 1000,
					diameter_mm: 1.75,
					tare_g: 220,
					discontinued: false,
					from_id: null,
					barcodes: []
				}
			]
		});
		expect(labelSize(e, read)?.weight_g).toBe(1000);
		expect(labelSize(e, { ...read, nominal_weight_g: 3000 })?.weight_g).toBe(250);
	});
});
