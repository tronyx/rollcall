import { describe, expect, it } from 'vitest';
import type { CatalogEntry } from '#lib/api/types.ts';
import { labelMatches, labelQueries, labelScore, labelSize } from './labelMatch.ts';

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

// Entries as the catalog search gives them for the labels' own searches
// ("giantarm pla silk", "mika3d pla silk lime green"): the Rollcall
// Filament Database keeps the finish apart from the material.
const catalogEntry = (over: Partial<CatalogEntry>): CatalogEntry => ({
	id: 'rollcall:data/additions/giantarm/tri-silk-pla-red-yellow-blue.json',
	source: 'rollcall',
	brand_name: 'GIANTARM',
	material_code: 'PLA',
	product_name: 'Tri Silk PLA',
	color_name: 'Red Yellow Blue',
	color_hex: '#FFD700',
	color_hexes: ['#FFD700', '#E22400', '#0056D6'],
	finish: 'silk',
	multi_color: 'coextruded',
	density_g_cm3: 1.24,
	nozzle_temp_min_c: 195,
	nozzle_temp_max_c: 230,
	bed_temp_min_c: 30,
	bed_temp_max_c: 60,
	print_speed_min_mm_s: null,
	print_speed_max_mm_s: null,
	drying_temp_c: 50,
	drying_time_min: 480,
	td_value: null,
	discontinued: false,
	sizes: [
		{
			weight_g: 1000,
			diameter_mm: 1.75,
			tare_g: null,
			discontinued: false,
			from_id: null,
			barcodes: []
		}
	],
	...over
});

const giantarmSilk = [
	catalogEntry({
		id: '837267b5-2608-5ed3-9ba2-8973bd2bc0d3',
		source: 'ofd',
		product_name: 'PLA Silk',
		color_name: 'Blue + Purale + Black',
		multi_color: null
	}),
	catalogEntry({
		id: 'rollcall:data/additions/giantarm/tri-silk-pla-red-blue-green.json',
		color_name: 'Red Blue Green'
	}),
	catalogEntry({
		id: 'rollcall:data/additions/giantarm/tri-silk-pla-red-gold-black.json',
		color_name: 'Red Gold Black'
	}),
	catalogEntry({})
];

const mika3dLime = catalogEntry({
	id: 'rollcall:data/additions/mika3d/silk-pla-lime-green.json',
	brand_name: 'MIKA3D',
	product_name: 'Silk PLA',
	color_name: 'Lime Green',
	color_hex: '#89F336',
	color_hexes: ['#89F336'],
	multi_color: null,
	nozzle_temp_min_c: 200,
	nozzle_temp_max_c: 235,
	bed_temp_min_c: 55,
	bed_temp_max_c: 55
});

// What the built-in reader makes of the two labels.
const giantarmLabel = {
	brand_name: 'GIANTARM',
	material_code: 'PLA-SILK',
	product_name: null,
	color_name: 'Red+Yellow+Blue',
	diameter_mm: 1.75,
	nominal_weight_g: 1000
};
const mika3dLabel = {
	brand_name: 'MIKA3D',
	material_code: 'PLA-SILK',
	product_name: null,
	color_name: 'Lime Green',
	diameter_mm: 1.75,
	nominal_weight_g: 1000
};

describe('a material code with a finish', () => {
	it("finds the catalog's entry that keeps the finish apart", () => {
		expect(labelQueries(giantarmLabel)[0]).toBe('giantarm pla silk red yellow blue');
		const found = labelMatches(giantarmSilk, giantarmLabel);
		expect(found[0].id).toBe('rollcall:data/additions/giantarm/tri-silk-pla-red-yellow-blue.json');
		expect(labelSize(found[0], giantarmLabel)).toMatchObject({ weight_g: 1000, diameter_mm: 1.75 });
		// "Red+Yellow+Blue" is all of "Red Yellow Blue".
		expect(labelScore(found[0], giantarmLabel)).toBe(
			labelScore(found[0], { ...giantarmLabel, color_name: 'Red Yellow Blue' })
		);
		expect(labelScore(found[0], giantarmLabel)).toBeGreaterThan(
			labelScore(giantarmSilk[1], giantarmLabel)
		);

		for (const brand of ['MIKA3D', 'Mika3D']) {
			const label = { ...mika3dLabel, brand_name: brand };
			expect(labelQueries(label)[0]).toBe('mika3d pla silk lime green');
			const [mika] = labelMatches([mika3dLime], label);
			expect(mika?.id).toBe('rollcall:data/additions/mika3d/silk-pla-lime-green.json');
			expect(labelSize(mika, label)).toMatchObject({ weight_g: 1000, diameter_mm: 1.75 });
		}
	});

	it('takes the finish from the names when the entry has none', () => {
		const plain = { finish: null, product_name: 'PLA', color_name: 'Lime Green' };
		const named = { finish: null, product_name: 'Silk PLA', color_name: 'Lime Green' };
		expect(labelMatches([mika3dLime], mika3dLabel)).toHaveLength(1);
		expect(labelMatches([{ ...mika3dLime, ...named }], mika3dLabel)).toHaveLength(1);
		expect(labelMatches([{ ...mika3dLime, ...plain }], mika3dLabel)).toHaveLength(0);
	});

	it('is not another finish or material', () => {
		const matte = { ...mika3dLime, finish: 'matte' as const, product_name: 'Matte PLA' };
		expect(labelMatches([matte], mika3dLabel)).toHaveLength(0);
		expect(labelMatches([{ ...mika3dLime, material_code: 'PLA-MATTE' }], mika3dLabel)).toHaveLength(
			0
		);
		expect(labelMatches([{ ...mika3dLime, material_code: 'PETG' }], mika3dLabel)).toHaveLength(0);
		expect(
			labelMatches([{ ...mika3dLime, material_code: 'PETG' }], {
				...mika3dLabel,
				material_code: 'PETG-SILK'
			})
		).toHaveLength(1);
		expect(labelMatches([mika3dLime], { ...mika3dLabel, material_code: 'PETG-SILK' })).toHaveLength(
			0
		);
	});

	it('the same full code still matches', () => {
		const coded = { ...mika3dLime, material_code: 'PLA-SILK', finish: null };
		expect(labelMatches([coded], mika3dLabel)).toHaveLength(1);
	});

	it('a label without the finish matches any finish', () => {
		const label = { ...mika3dLabel, material_code: 'PLA' };
		expect(labelMatches([mika3dLime], label)).toHaveLength(1);
		expect(labelMatches([{ ...mika3dLime, material_code: 'PLA-SILK' }], label)).toHaveLength(1);
		expect(labelMatches([{ ...mika3dLime, material_code: 'PLA+' }], label)).toHaveLength(0);
	});

	it('a label without the finish is not a filled material', () => {
		const label = { ...mika3dLabel, material_code: 'PLA' };
		const matte = { ...mika3dLime, finish: 'matte' as const, product_name: 'Matte PLA' };
		expect(labelMatches([matte], label)).toHaveLength(1);
		for (const filled of [
			{ ...mika3dLime, material_code: 'PLA-CF', finish: null },
			{ ...mika3dLime, material_code: 'PLA-WOOD', finish: null },
			{ ...mika3dLime, finish: 'carbon' as const },
			{ ...mika3dLime, finish: 'wood' as const },
			{ ...mika3dLime, finish: null, product_name: 'Carbon Fiber PLA' }
		]) {
			expect(labelMatches([filled], label)).toHaveLength(0);
		}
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
