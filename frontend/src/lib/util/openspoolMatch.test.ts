import { describe, expect, it } from 'vitest';
import type { Spool } from '#lib/api/types.ts';
import {
	MAX_OPENSPOOL_MATCHES,
	openSpoolDraft,
	openSpoolMatches,
	readOpenSpool
} from './openspoolMatch.ts';

let n = 0;
function spool(over: Partial<Spool> = {}): Spool {
	return {
		id: `s${n++}`,
		filament_id: `f${n}`,
		brand_name: 'Overture',
		material_code: 'PLA',
		color_hex: '#FF0000',
		color_name: 'Red',
		finish: null,
		...over
	} as Spool;
}

const temps = (s: Spool, min: number, max: number) => ({
	id: s.filament_id,
	nozzle_temp_min_c: min,
	nozzle_temp_max_c: max
});

const tag = readOpenSpool({
	protocol: 'openspool',
	version: '1.0',
	type: 'PLA',
	color_hex: 'FF0000',
	brand: 'Overture',
	min_temp: '200',
	max_temp: '220'
});

describe('reading a tag Rollcall did not write', () => {
	it('takes strings or numbers, and hex with or without # or alpha', () => {
		expect(
			readOpenSpool({
				protocol: 'openspool',
				type: ' petg ',
				color_hex: '#00ff00FF',
				brand: 'Generic',
				min_temp: 230,
				max_temp: '250',
				bed_min_temp: '70',
				bed_max_temp: 80,
				subtype: 'Silk'
			})
		).toEqual({
			brand: null,
			type: 'PETG',
			color_hex: '#00FF00',
			min_temp: 230,
			max_temp: 250,
			bed_min_temp: 70,
			bed_max_temp: 80,
			subtype: 'Silk'
		});
		const odd = readOpenSpool({ protocol: 'openspool', color_hex: 'red', min_temp: 'hot' });
		expect([odd.color_hex, odd.min_temp, odd.type, odd.brand]).toEqual([null, null, null, null]);
	});
});

describe('spools that fit an OpenSpool tag', () => {
	it('puts the closest color first, and leaves out other brands, materials and colors', () => {
		const exact = spool();
		const near = spool({ color_hex: '#E01010' });
		const silk = spool({ material_code: 'PLA-SILK', color_hex: '#F00000' });
		const blue = spool({ color_hex: '#0000FF' });
		const petg = spool({ material_code: 'PETG' });
		const other = spool({ brand_name: 'eSun' });
		const none = spool({ color_hex: null });
		const found = openSpoolMatches([blue, near, petg, other, silk, none, exact], [], tag);
		expect(found.map((s) => s.id)).toEqual([exact.id, silk.id, near.id]);
	});

	it('matches a brand by its words, and any brand when the tag says Generic', () => {
		const lab = spool({ brand_name: 'Bambu Lab' });
		const bambu = readOpenSpool({
			protocol: 'openspool',
			type: 'PLA',
			brand: 'Bambu',
			color_hex: 'FF0000'
		});
		expect(openSpoolMatches([lab], [], bambu)).toEqual([lab]);
		const generic = { ...tag, brand: null };
		expect(openSpoolMatches([lab, spool({ brand_name: 'eSun' })], [], generic)).toHaveLength(2);
	});

	it('prefers the finish the subtype names', () => {
		const plain = spool();
		const matte = spool({ finish: 'matte' });
		const found = openSpoolMatches([plain, matte], [], { ...tag, subtype: 'Matte' });
		expect(found.map((s) => s.id)).toEqual([matte.id, plain.id]);
		const basic = openSpoolMatches([matte, plain], [], { ...tag, subtype: 'Basic' });
		expect(basic.map((s) => s.id)).toEqual([plain.id, matte.id]);
	});

	it('breaks ties with the nozzle temperatures', () => {
		const far = spool();
		const close = spool();
		const found = openSpoolMatches(
			[far, close],
			[temps(far, 230, 260), temps(close, 200, 220)],
			tag
		);
		expect(found.map((s) => s.id)).toEqual([close.id, far.id]);
	});

	it(`offers ${MAX_OPENSPOOL_MATCHES} at most, and none when nothing fits`, () => {
		const many = Array.from({ length: 8 }, () => spool());
		expect(openSpoolMatches(many, [], tag)).toHaveLength(MAX_OPENSPOOL_MATCHES);
		expect(openSpoolMatches([spool({ material_code: 'ABS' })], [], tag)).toEqual([]);
	});
});

describe('a new spool from the tag', () => {
	it('fills in brand, material, finish, color and temperatures', () => {
		const d = openSpoolDraft({
			...tag,
			subtype: 'Silk',
			bed_min_temp: 55,
			bed_max_temp: 65
		});
		expect(d).toMatchObject({
			brand_name: 'Overture',
			material_code: 'PLA',
			finish: 'silk',
			color_hex: '#FF0000',
			color_hexes: ['#FF0000'],
			color_name: null,
			nozzle_temp_min_c: 200,
			nozzle_temp_max_c: 220,
			bed_temp_min_c: 55,
			bed_temp_max_c: 65
		});
		expect(openSpoolDraft({ ...tag, subtype: 'Basic', color_hex: null })).toMatchObject({
			finish: null,
			color_hexes: []
		});
	});

	it('tidies temperatures other apps wrote: rounded, low end first, none for zero', () => {
		const d = openSpoolDraft({
			...tag,
			min_temp: 230.4,
			max_temp: 199.6,
			bed_min_temp: 0,
			bed_max_temp: 60
		});
		expect([d.nozzle_temp_min_c, d.nozzle_temp_max_c]).toEqual([200, 230]);
		expect([d.bed_temp_min_c, d.bed_temp_max_c]).toEqual([60, 60]);
		const none = openSpoolDraft({ ...tag, min_temp: -5, max_temp: 0, bed_min_temp: null });
		expect([none.nozzle_temp_min_c, none.nozzle_temp_max_c]).toEqual([null, null]);
		expect([none.bed_temp_min_c, none.bed_temp_max_c]).toEqual([null, null]);
	});
});
