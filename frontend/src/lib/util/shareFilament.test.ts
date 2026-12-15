import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import type { CatalogEntry, Filament } from '#lib/api/types.ts';
import {
	AI_NOTE,
	additionUrl,
	correctionChanges,
	correctionUrl,
	findMatch,
	keyMaterial,
	matchKey,
	ofdKeys,
	PICK_NOTE,
	spoolmandbKeys
} from './shareFilament.ts';

const REPO = 'https://github.com/tronyx/rollcalldb';

function filament(over: Partial<Filament> = {}): Filament {
	return {
		id: '0b9b7c1e-0000-4000-8000-000000000001',
		brand_id: '0b9b7c1e-0000-4000-8000-000000000002',
		brand_name: 'Sunlu',
		material_id: '0b9b7c1e-0000-4000-8000-000000000003',
		material_code: 'PLA',
		product_name: 'PLA Matte',
		color_name: 'Black',
		color_hex: '#1b1b1b',
		color_hex_secondary: null,
		color_hexes: ['#1b1b1b'],
		multi_color: null,
		finish: 'matte',
		diameter_mm: 1.75,
		nominal_weight_g: 1000,
		typical_tare_g: 150,
		density_g_cm3: 1.24,
		td_value: null,
		nozzle_temp_min_c: 200,
		nozzle_temp_max_c: 230,
		bed_temp_min_c: 50,
		bed_temp_max_c: 60,
		print_speed_min_mm_s: null,
		print_speed_max_mm_s: null,
		drying_temp_c: 55,
		drying_time_min: 360,
		is_abrasive: false,
		source_url: 'https://www.sunlu.com/products/pla-matte?variant=123&utm_source=x#reviews',
		image_url: 'https://cdn.example.com/spool.png',
		reorder_below: 2,
		spec_source: 'manual',
		scraped_at: null,
		created_at: '2026-01-01T00:00:00Z',
		updated_at: '2026-01-01T00:00:00Z',
		...over
	} as Filament;
}

function entry(over: Partial<CatalogEntry> = {}): CatalogEntry {
	return {
		id: '151a5ded-33ee-53f9-8bf7-87dbd26cb739',
		source: 'ofd',
		brand_name: 'Sunlu',
		material_code: 'PLA',
		product_name: 'PLA Matte',
		color_name: 'Black',
		color_hex: '#1B1B1B',
		color_hexes: ['#1B1B1B'],
		multi_color: null,
		finish: 'matte',
		nozzle_temp_min_c: 200,
		nozzle_temp_max_c: 230,
		bed_temp_min_c: 50,
		bed_temp_max_c: 60,
		print_speed_min_mm_s: null,
		print_speed_max_mm_s: null,
		drying_temp_c: 55,
		drying_time_min: 360,
		density_g_cm3: 1.24,
		td_value: null,
		discontinued: false,
		sizes: [{ weight_g: 1000, diameter_mm: 1.75, tare_g: 150, discontinued: false }],
		...over
	} as CatalogEntry;
}

/** The query of a link, as the form will read it. */
const query = (url: string) => new URL(url).searchParams;

describe('the Add a filament link', () => {
	it('opens the form, filled in from the filament', () => {
		const url = additionUrl(filament(), REPO);
		expect(url.startsWith(`${REPO}/issues/new?`)).toBe(true);
		const q = query(url);
		expect(q.get('template')).toBe('add-filament.yml');
		expect(q.get('title')).toBe('Add Sunlu PLA Matte Black');
		expect(q.get('brand')).toBe('Sunlu');
		expect(q.get('material')).toBe('PLA');
		expect(q.get('product')).toBe('PLA Matte');
		expect(q.get('color')).toBe('Black');
		expect(q.get('color_hex')).toBe('#1B1B1B');
		expect(q.get('color_hexes')).toBeNull();
		expect(q.get('finish')).toBe('matte');
		expect(q.get('density_g_cm3')).toBe('1.24');
		expect(q.get('nozzle_temp_min')).toBe('200');
		expect(q.get('nozzle_temp_max')).toBe('230');
		expect(q.get('bed_temp_min')).toBe('50');
		expect(q.get('bed_temp_max')).toBe('60');
		expect(q.get('speed_min')).toBeNull();
		expect(q.get('drying_temp')).toBe('55');
		expect(q.get('drying_time')).toBe('360');
		expect(q.get('abrasive')).toBe('No');
		expect(q.get('sizes')).toBe('1000, 1.75, 150');
		// The product page without its query or fragment.
		expect(q.get('source_url')).toBe('https://www.sunlu.com/products/pla-matte');
		expect(q.get('ai_note')).toBe(`${PICK_NOTE}\nFinish: matte\nAbrasive: No`);
	});

	it("names the drop-down values GitHub can't fill in from a link", () => {
		const q = query(
			additionUrl(
				filament({
					color_hexes: ['#ff0000', '#0000ff'],
					multi_color: 'coextruded',
					is_abrasive: true
				}),
				REPO
			)
		);
		expect(q.get('ai_note')).toBe(
			`${PICK_NOTE}\nMulti-color type: coextruded\nFinish: matte\nAbrasive: Yes`
		);
	});

	it('never sends the price, notes, vendor or anything else of yours', () => {
		const f = {
			...filament(),
			price: 21.99,
			currency: 'USD',
			notes: 'Bought for the bed project',
			vendor: 'Amazon',
			lot_number: 'L2026-11'
		} as unknown as Filament;
		const url = additionUrl(f, REPO);
		for (const secret of [
			'21.99',
			'USD',
			'bed project',
			'Amazon',
			'L2026',
			f.id,
			f.brand_id,
			f.material_id,
			'cdn.example.com',
			'variant',
			'utm_source',
			'reviews'
		]) {
			expect(decodeURIComponent(url)).not.toContain(secret);
		}
		const keys = [...query(url).keys()];
		for (const k of ['price', 'currency', 'notes', 'vendor', 'lot_number', 'reorder_below']) {
			expect(keys).not.toContain(k);
		}
	});

	it('keeps the order of a filament of two colors', () => {
		const q = query(
			additionUrl(
				filament({
					color_name: 'Red-Blue',
					color_hex: '#ff0000',
					color_hexes: ['#ff0000', '#0000ff'],
					multi_color: 'coextruded'
				}),
				REPO
			)
		);
		expect(q.get('color_hexes')).toBe('#FF0000 #0000FF');
		expect(q.get('color_hex')).toBeNull();
		expect(q.get('multi_color')).toBe('coextruded');
	});

	it('says so when the AI read the values', () => {
		const q = query(additionUrl(filament({ spec_source: 'llm' }), REPO));
		expect(q.get('ai_note')).toBe(`${AI_NOTE}\n\n${PICK_NOTE}\nFinish: matte\nAbrasive: No`);
		expect(
			query(additionUrl(filament({ spec_source: 'scraped' }), REPO)).get('ai_note')
		).not.toMatch(/AI/);
	});

	it('leaves out what it does not know', () => {
		const q = query(
			additionUrl(
				filament({
					product_name: null,
					color_hexes: [],
					color_hex: null,
					finish: null,
					is_abrasive: null,
					nominal_weight_g: null,
					typical_tare_g: null,
					density_g_cm3: null,
					source_url: 'http://www.example.com/pla'
				}),
				REPO
			)
		);
		expect(q.get('title')).toBe('Add Sunlu Black');
		expect(q.get('product')).toBeNull();
		expect(q.get('color_hex')).toBeNull();
		expect(q.get('finish')).toBeNull();
		expect(q.get('abrasive')).toBeNull();
		expect(q.get('sizes')).toBeNull();
		expect(q.get('density_g_cm3')).toBeNull();
		expect(q.get('ai_note')).toBeNull();
		// Only an https:// page.
		expect(q.get('source_url')).toBeNull();
	});

	it('sends a range only with both ends', () => {
		const q = query(
			additionUrl(
				filament({
					nozzle_temp_max_c: null,
					bed_temp_min_c: null,
					print_speed_min_mm_s: 30,
					print_speed_max_mm_s: null
				}),
				REPO
			)
		);
		for (const k of [
			'nozzle_temp_min',
			'nozzle_temp_max',
			'bed_temp_min',
			'bed_temp_max',
			'speed_min',
			'speed_max'
		]) {
			expect(q.get(k)).toBeNull();
		}
	});

	it('never sends a login that is part of the product page', () => {
		const f = filament({ source_url: 'https://bob:secret@www.sunlu.com/p?x=1#y' });
		expect(query(additionUrl(f, REPO)).get('source_url')).toBe('https://www.sunlu.com/p');
		const c = correctionUrl(filament({ ...f, nozzle_temp_min_c: 205 }), entry(), REPO);
		expect(query(c).get('evidence_url')).toBe('https://www.sunlu.com/p');
		for (const url of [additionUrl(f, REPO), c]) {
			expect(decodeURIComponent(url)).not.toMatch(/bob|secret/);
		}
	});

	it('gives a size without a known spool weight as weight and diameter', () => {
		const q = query(additionUrl(filament({ typical_tare_g: null, nominal_weight_g: 250 }), REPO));
		expect(q.get('sizes')).toBe('250, 1.75');
	});
});

describe('finding the filament in the catalog', () => {
	it('makes the same keys as the server', () => {
		const cases = JSON.parse(
			readFileSync(
				new URL('../../../../backend/tests/fixtures/match-keys.json', import.meta.url),
				'utf8'
			)
		) as { brand: string; material: string; product: string; color: string; keys: string[] }[];
		expect(cases.length).toBeGreaterThan(10);
		for (const c of cases) {
			expect(ofdKeys(c.brand, c.material, c.product, c.color)).toEqual(c.keys);
			expect(matchKey(c.brand, keyMaterial(c.material, c.product), c.color)).toBe(c.keys[0]);
		}
	});

	it("makes SpoolmanDB's keys as the server does", () => {
		const cases = JSON.parse(
			readFileSync(
				new URL('../../../../backend/tests/fixtures/spoolmandb-keys.json', import.meta.url),
				'utf8'
			)
		) as { brand: string; material: string; written: string; name: string; keys: string[] }[];
		expect(cases.length).toBeGreaterThan(5);
		for (const c of cases) {
			expect(spoolmandbKeys(c.brand, c.material, c.written, c.name)).toEqual(c.keys);
		}
	});

	it('takes a Plus in front of a SpoolmanDB color as the material', () => {
		const black = entry({
			id: 'spoolmandb:azurefilm_abs_plusblack',
			source: 'spoolmandb',
			brand_name: 'AzureFilm',
			material_code: 'ABS',
			product_name: 'ABS',
			color_name: 'Plus BLACK'
		});
		const mine = filament({
			brand_name: 'AzureFilm',
			material_code: 'ABS',
			product_name: 'ABS Plus',
			color_name: 'Black'
		});
		expect(findMatch(mine, [black])).toBe(black);
	});

	it('tells a PLA from a PLA+ in the same color', () => {
		const plus = entry({
			id: 'spoolmandb:esun_pla+_blue',
			source: 'spoolmandb',
			brand_name: 'eSUN',
			material_code: 'PLA+',
			product_name: 'PLA+',
			color_name: 'Blue'
		});
		const silk = filament({ brand_name: 'eSUN', product_name: 'PLA-Silk', color_name: 'Blue' });
		expect(findMatch(silk, [plus])).toBeNull();
		const named = filament({ brand_name: 'eSUN', product_name: 'PLA Plus', color_name: 'Blue' });
		expect(findMatch(named, [plus])).toBe(plus);
	});

	it("reads a + from SpoolmanDB's material as written", () => {
		const abs = entry({
			id: 'spoolmandb:geeetech_abs+_red',
			source: 'spoolmandb',
			brand_name: 'GEEETECH',
			material_code: 'ABS',
			product_name: 'ABS+',
			color_name: 'Red'
		});
		const mine = filament({
			brand_name: 'Geeetech',
			material_code: 'ABS',
			product_name: 'ABS+',
			color_name: 'Red'
		});
		expect(findMatch(mine, [abs])).toBe(abs);
		expect(findMatch(filament({ ...mine, product_name: 'ABS' }), [abs])).toBeNull();
	});

	it('matches by brand, material and color, whatever the spelling', () => {
		const hit = entry({ brand_name: 'SUNLU', color_name: 'black' });
		expect(findMatch(filament(), [entry({ color_name: 'White' }), hit])).toBe(hit);
	});

	it('matches a SpoolmanDB color named with its product line', () => {
		const hit = entry({
			id: 'spoolmandb:sunlu_pla_matte_black',
			source: 'spoolmandb',
			product_name: 'PLA',
			color_name: 'Matte Black'
		});
		expect(findMatch(filament(), [hit])).toBe(hit);
	});

	it('picks the same product line when two share the color name', () => {
		const silk = entry({ id: 'silk', product_name: 'PLA Silk' });
		const matte = entry({ id: 'matte', product_name: 'PLA Matte' });
		expect(findMatch(filament(), [silk, matte])).toBe(matte);
		expect(findMatch(filament(), [matte, silk])).toBe(matte);
		// By the product line in the key, as SpoolmanDB names colors.
		const spoolman = entry({
			id: 'spoolmandb:sunlu_pla_matte_black',
			source: 'spoolmandb',
			product_name: 'PLA',
			color_name: 'Matte Black'
		});
		expect(findMatch(filament(), [silk, spoolman])).toBe(spoolman);
		expect(findMatch(filament(), [spoolman, silk])).toBe(spoolman);
	});

	it("doesn't guess between other product lines", () => {
		const silk = entry({ id: 'silk', product_name: 'PLA Silk' });
		const glow = entry({ id: 'glow', product_name: 'PLA Glow' });
		expect(findMatch(filament(), [silk, glow])).toBeNull();
		// Without a product line of its own, the first is as good as any.
		expect(findMatch(filament({ product_name: null }), [silk, glow])).toBe(silk);
	});

	it('never aims at another product line', () => {
		const silk = entry({ id: 'silk', product_name: 'PLA Silk' });
		const plain = entry({
			id: 'spoolmandb:sunlu_pla_black',
			source: 'spoolmandb',
			product_name: 'PLA'
		});
		expect(findMatch(filament(), [silk])).toBeNull();
		expect(findMatch(filament(), [silk, plain])).toBe(plain);
		expect(findMatch(filament(), [plain, silk])).toBe(plain);
	});

	it('takes a SpoolmanDB entry as having no product line, whatever its material is called', () => {
		const tpu = entry({
			id: 'spoolmandb:sunlu_tpu_black',
			source: 'spoolmandb',
			material_code: 'TPU',
			product_name: 'Flexible (TPU)'
		});
		const f = filament({ material_code: 'TPU', product_name: 'TPU Matte' });
		expect(findMatch(f, [tpu])).toBe(tpu);
	});

	it('reads a product line without the brand or material', () => {
		const silk = entry({ id: 'silk', product_name: 'PLA Silk' });
		const matte = entry({ id: 'matte', product_name: 'PLA Matte' });
		const f = filament({ product_name: 'Sunlu PLA Matte' });
		expect(findMatch(f, [silk, matte])).toBe(matte);
		expect(findMatch(f, [matte, silk])).toBe(matte);
		// Only the material: no line of its own, so the first will do.
		const basic = entry({ id: 'basic', product_name: 'PLA Basic' });
		expect(findMatch(filament({ product_name: 'PLA' }), [basic, matte])).toBe(basic);
		expect(findMatch(filament({ product_name: null }), [matte])).toBe(matte);
	});

	it('finds nothing when no color is the same', () => {
		expect(findMatch(filament(), [entry({ color_name: 'Grey' })])).toBeNull();
		expect(findMatch(filament(), [])).toBeNull();
	});
});

describe('the Correct a filament link', () => {
	it('lists only the values that differ', () => {
		const f = filament({
			nozzle_temp_min_c: 205,
			drying_time_min: 480,
			typical_tare_g: 130,
			td_value: 0.5,
			// Not in the catalog entry's terms: left out.
			is_abrasive: true
		});
		expect(correctionChanges(f, entry())).toEqual([
			'nozzle_temp_c = [205, 230]',
			'drying.time_min = 480',
			'td_value = 0.5',
			'sizes[1000,1.75].empty_spool_g = 130'
		]);
		const q = query(correctionUrl(f, entry(), REPO));
		expect(q.get('template')).toBe('correct-filament.yml');
		expect(q.get('title')).toBe('Correct Sunlu PLA Matte Black');
		expect(q.get('upstream_id')).toBe('151a5ded-33ee-53f9-8bf7-87dbd26cb739');
		expect(q.get('field_changes')).toBe(
			'nozzle_temp_c = [205, 230]\ndrying.time_min = 480\ntd_value = 0.5\nsizes[1000,1.75].empty_spool_g = 130'
		);
		expect(q.get('evidence_url')).toBe('https://www.sunlu.com/products/pla-matte');
		for (const k of ['new_brand', 'new_material', 'new_product', 'new_color', 'reason']) {
			expect(q.get(k)).toBeNull();
		}
	});

	it('has nothing to change when every value is the same', () => {
		expect(correctionChanges(filament(), entry())).toEqual([]);
		// A value the filament doesn't have is not a difference.
		expect(
			correctionChanges(
				filament({ density_g_cm3: null, finish: null, drying_temp_c: null }),
				entry()
			)
		).toEqual([]);
	});

	it("changes only the record's own sizes, not one another source filled in", () => {
		const f = filament({ nominal_weight_g: 250, typical_tare_g: 60 });
		const own = {
			weight_g: 250,
			diameter_mm: 1.75,
			tare_g: 80,
			discontinued: false,
			from_id: null,
			barcodes: [] as string[]
		};
		// The same size from SpoolmanDB: the record named by upstream_id doesn't have it.
		const twin = { ...own, from_id: 'spoolmandb:sunlu_pla_matte_black' };
		expect(correctionChanges(f, entry({ sizes: [twin] }))).toEqual([]);
		expect(correctionChanges(f, entry({ sizes: [own] }))).toEqual([
			'sizes[250,1.75].empty_spool_g = 60'
		]);
		// Marked with the entry's own id is its own, too.
		expect(correctionChanges(f, entry({ sizes: [{ ...own, from_id: entry().id }] }))).toEqual([
			'sizes[250,1.75].empty_spool_g = 60'
		]);
	});

	it('corrects colors, finish and multi-color type', () => {
		const f = filament({
			color_hex: '#ff0000',
			color_hexes: ['#ff0000', '#0000ff'],
			multi_color: 'gradient',
			finish: 'silk'
		});
		expect(correctionChanges(f, entry())).toEqual([
			'finish = silk',
			'color_hexes = #FF0000 #0000FF',
			'multi_color = gradient'
		]);
		expect(correctionChanges(filament({ color_hexes: ['#222222'] }), entry())).toEqual([
			'color_hex = #222222'
		]);
	});
});
