import { describe, expect, it } from 'vitest';
import type { Filament } from '../api/types';
import brandsJson from '../slicer-data/brands.json';
import { loadBrands, matchBrand, type BrandData } from './brand-profiles';
import { slicerFilamentType } from './slicer';

const data = brandsJson as unknown as BrandData;
const P3C = 'Bambu Lab P3C';

const filament = (brand_name: string, product_name: string | null, material_code: string) =>
	({ brand_name, product_name, material_code }) as unknown as Filament;
const match = (
	brand: string,
	product: string | null,
	material: string,
	machine: string | null = P3C,
	nozzle = 0.4,
	variants?: string[]
) => matchBrand(data, filament(brand, product, material), machine, nozzle, variants);
const preset = (...of: Parameters<typeof match>) => match(...of)?.preset ?? null;

/** A small set of data of its own, to try one rule at a time. */
const small = (over: Partial<BrandData>): BrandData => ({
	versions: { bambu: '1', orca: '1' },
	database: '1',
	printers: ['Bambu Lab P3C 0.2 nozzle', 'Bambu Lab P3C 0.4 nozzle', 'Bambu Lab A1 0.4 nozzle'],
	fastest: [['PLA', 1, { 'Direct Drive Standard': '15', 'Direct Drive High Flow': '30' }]],
	products: [],
	links: [],
	...over
});

describe("finding the brand's preset", () => {
	it('compares the words, in any order', () => {
		expect(preset('Overture', 'PLA Professional', 'PLA')).toBe('Overture PLA Pro @System');
		expect(preset('ELEGOO', 'RAPID PLA Plus', 'PLA+')).toBe('Elegoo Rapid PLA+ @System');
		expect(preset('Eolas Prints', 'High Speed PLA', 'PLA')).toBe(
			'Eolas Prints PLA High Speed @System'
		);
		expect(preset('eSUN 3D', 'PLA+', 'PLA+')).toBe('eSUN PLA+ @System');
		expect(preset('Bambu Lab', 'PLA Basic', 'PLA')).toBe('Bambu PLA Basic @BBL P3C');
	});

	it('takes the material into account', () => {
		expect(preset('SUNLU', 'Matte', 'PLA-MATTE')).toBe('SUNLU PLA Matte @System');
		expect(preset('eSUN', null, 'PLA+')).toBe('eSUN PLA+ @System');
		// Filed as a matte PLA, so not the plain one.
		expect(preset('Valment', 'PLA', 'PLA')).toBe('Valment PLA @System');
		expect(preset('Valment', 'PLA', 'PLA-MATTE')).toBeNull();
		expect(preset('eSUN', 'PLA+', 'PETG')).toBeNull();
	});

	it('takes only a sure match', () => {
		expect(preset('SUNLU', 'PLA+ 2.0', 'PLA+')).toBe('SUNLU PLA+ 2.0 @System');
		expect(preset('SUNLU', 'PLA+ 3.0', 'PLA+')).toBeNull();
		expect(preset('Nobody', 'PLA+', 'PLA+')).toBeNull();
		expect(preset('eSUN', 'PLA+', 'WOOD')).toBeNull();
	});

	it("keeps Polymaker's lines apart", () => {
		expect(preset('PolyLite', 'PLA', 'PLA')).toBe('PolyLite PLA @System');
		expect(preset('Polymaker', 'Polylite PLA', 'PLA')).toBe('PolyLite PLA @System');
		expect(preset('Polymaker', 'PolyTerra PLA', 'PLA')).toBe('PolyTerra PLA @System');
		expect(preset('PolySonic', 'PLA', 'PLA')).toBeNull();
		expect(preset('Polymaker', 'PLA', 'PLA')).toBeNull();
	});

	it('uses the links of the Open Filament Database', () => {
		const linked = match('Bambu Lab', 'PLA Silk Dual Color', 'PLA-SILK');
		expect(linked?.preset).toBe('Bambu PLA Silk @BBL P3C');
		// Each link agrees with what the words find, where they find something.
		const unlinked = { ...data, links: [] };
		for (const [brand, name, i] of data.links) {
			const [, , material] = data.products[i];
			const f = filament(brand, name, material);
			const byWords = matchBrand(unlinked, f, null, 0.4);
			if (byWords) expect(byWords).toEqual(matchBrand(data, f, null, 0.4));
		}
	});
});

describe('which of its presets', () => {
	it('takes the one for the printer and nozzle first', () => {
		expect(preset('eSUN', 'PLA+', 'PLA+', 'Bambu Lab P1P')).toBe('eSUN PLA+ @BBL P1P');
		expect(preset('eSUN', 'PLA+', 'PLA+', 'Bambu Lab P1P', 0.2)).toBe(
			'eSUN PLA+ @BBL P1P 0.2 nozzle'
		);
		expect(preset('eSUN', 'PLA+', 'PLA+', null)).toBe('eSUN PLA+ @System');
	});

	it('never takes one for another printer', () => {
		const one = small({
			products: [['X', 'X PLA', 'PLA', [['bambu', 'X PLA @A1', [2], { a: ['1'] }, []]]]]
		});
		const f = filament('X', 'PLA', 'PLA');
		expect(matchBrand(one, f, 'Bambu Lab A1', 0.4)?.preset).toBe('X PLA @A1');
		expect(matchBrand(one, f, P3C, 0.4)).toBeNull();
		expect(matchBrand(one, f, null, 0.4)).toBeNull();
	});
});

describe('its values', () => {
	const SPEED = 'filament_max_volumetric_speed';
	const BOTH = ['Direct Drive Standard', 'Direct Drive High Flow'];
	const any = (settings: Record<string, string[]>, printers: number[] = [], variants = BOTH) =>
		small({ products: [['X', 'X PLA', 'PLA', [['orca', 'X PLA', printers, settings, variants]]]] });
	const of = (d: BrandData, machine: string | null = P3C, nozzle = 0.4, variants = BOTH) =>
		matchBrand(d, filament('X', 'PLA', 'PLA'), machine, nozzle, variants)?.settings;

	it('never goes faster than the slicers do with the material on that printer', () => {
		expect(of(any({ [SPEED]: ['22'] }))).toEqual({ [SPEED]: ['15', '22'] });
		expect(of(any({ [SPEED]: ['12'] }))).toEqual({ [SPEED]: ['12', '12'] });
		// Any printer can use the preset as it is.
		expect(of(any({ [SPEED]: ['22'] }), null)).toEqual({ [SPEED]: ['22'] });
	});

	it("leaves out a speed that isn't for a 0.2 mm nozzle", () => {
		const values = { [SPEED]: ['12'], filament_flow_ratio: ['0.98'] };
		expect(of(any(values), P3C, 0.2)).toEqual({ filament_flow_ratio: ['0.98'] });
		expect(of(any(values, [0]), P3C, 0.2)).toEqual(values);
	});

	it('gives each type of extruder its own', () => {
		const d = any({ [SPEED]: ['10', '20'] });
		expect(of(d, null, 0.4, [...BOTH].reverse())).toEqual({ [SPEED]: ['20', '10'] });
		expect(of(d, null, 0.4, ['Bowden Standard'])).toEqual({ [SPEED]: ['10'] });
	});

	it('fills in what the data leaves out as the same', () => {
		expect(of(any({ nozzle_temperature: ['220'], textured_plate_temp: ['65'] }))).toEqual({
			nozzle_temperature: ['220'],
			nozzle_temperature_initial_layer: ['220'],
			textured_plate_temp: ['65'],
			textured_plate_temp_initial_layer: ['65'],
			hot_plate_temp: ['65'],
			hot_plate_temp_initial_layer: ['65']
		});
		const first = { textured_plate_temp: ['65'], textured_plate_temp_initial_layer: ['70'] };
		expect(of(any(first))).toMatchObject({ hot_plate_temp_initial_layer: ['70'] });
		expect(of(any({ textured_plate_temp: ['65'], hot_plate_temp: ['60'] }))).toMatchObject({
			hot_plate_temp_initial_layer: ['60']
		});
	});
});

describe('the data', () => {
	it('loads', async () => {
		expect((await loadBrands()).products.length).toBe(data.products.length);
	});

	it('holds only numbers, for materials and printers there are', () => {
		for (const [brand, name, material, presets] of data.products) {
			expect(slicerFilamentType(material), name).toBe(material);
			expect(brand).toBeTruthy();
			for (const [, preset, printers, settings, variants] of presets) {
				expect(printers.every((p) => data.printers[p])).toBe(true);
				for (const [key, value] of Object.entries(settings)) {
					expect(
						value.every((v) => /^\d+(\.\d+)?$/.test(v)),
						`${preset} ${key}`
					).toBe(true);
					expect([1, variants.length], `${preset} ${key}`).toContain(value.length);
				}
			}
		}
	});

	it('links to products by one name each', () => {
		const names = data.products.map(([, name]) => name);
		expect(new Set(names).size).toBe(names.length);
		for (const [, , i] of data.links) expect(data.products[i]).toBeTruthy();
	});
});
