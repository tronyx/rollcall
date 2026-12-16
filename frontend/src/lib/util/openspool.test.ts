import { describe, expect, it } from 'vitest';
import { OPENSPOOL_ROOM, openSpoolBytes, openSpoolTag, parseOpenSpool } from './openspool.ts';

const ID = '0192f0a4-7b1c-7d2e-9f00-123456789abc';
const base = {
	id: ID,
	brand_name: 'Polymaker',
	material_code: 'PLA-SILK',
	color_hex: '#aabbcc',
	nozzle_temp_min_c: 205,
	nozzle_temp_max_c: 225,
	bed_temp_min_c: 55,
	bed_temp_max_c: 65,
	finish: 'silk' as const
};

describe('OpenSpool tags', () => {
	it('follows the OpenSpool format', () => {
		expect(openSpoolTag(base)).toEqual({
			protocol: 'openspool',
			version: '1.0',
			type: 'PLA',
			color_hex: 'AABBCC',
			brand: 'Polymaker',
			min_temp: '205',
			max_temp: '225',
			bed_min_temp: '55',
			bed_max_temp: '65',
			subtype: 'Silk',
			rollcall_id: ID
		});
	});

	it('names the finish as a subtype, Basic when there is none', () => {
		const sub = (finish: Parameters<typeof openSpoolTag>[0]['finish']) =>
			openSpoolTag({ ...base, finish }).subtype;
		expect(sub('matte')).toBe('Matte');
		expect(sub('carbon')).toBe('CF');
		expect(sub('glow')).toBe('Glow');
		expect(sub('glossy')).toBe('Basic');
		expect(sub(null)).toBe('Basic');
	});

	it('leaves the bed out when the filament has no bed temperatures', () => {
		const t = openSpoolTag({ ...base, bed_temp_min_c: null, bed_temp_max_c: null });
		expect('bed_min_temp' in t).toBe(false);
		expect('bed_max_temp' in t).toBe(false);
		const one = openSpoolTag({ ...base, bed_temp_min_c: 70, bed_temp_max_c: null });
		expect([one.bed_min_temp, one.bed_max_temp]).toEqual(['70', '70']);
		const swapped = openSpoolTag({ ...base, bed_temp_min_c: 80, bed_temp_max_c: 60 });
		expect([swapped.bed_min_temp, swapped.bed_max_temp]).toEqual(['60', '80']);
	});

	it('fills in what the filament lacks', () => {
		const t = openSpoolTag({
			...base,
			material_code: 'petg',
			color_hex: null,
			nozzle_temp_min_c: null,
			nozzle_temp_max_c: null
		});
		expect([t.type, t.color_hex, t.min_temp, t.max_temp]).toEqual(['PETG', 'FFFFFF', '220', '260']);
		const one = openSpoolTag({ ...base, nozzle_temp_min_c: null, nozzle_temp_max_c: 230 });
		expect([one.min_temp, one.max_temp]).toEqual(['230', '230']);
		expect(openSpoolTag({ ...base, material_code: 'PLA-WOOD' }).type).toBe('PLA-WOOD');
	});

	it('fits an NTAG215, even with a very long brand name', () => {
		// 504 bytes of NDEF on an NTAG215, less the TLV (4) and its end mark
		// (1), the record header (6) and the type, application/json (16).
		const room = 504 - 4 - 1 - 6 - 16;
		const long = openSpoolTag({
			...base,
			material_code: 'PETG-CF',
			finish: 'translucent',
			bed_temp_min_c: 100,
			bed_temp_max_c: 110,
			brand_name: 'Ünïcødé Filament Manufacturing Company '.repeat(10)
		});
		expect(openSpoolBytes(long).length).toBeLessThanOrEqual(room);
		expect(long.brand.length).toBeLessThanOrEqual(64);
		expect(long.brand.startsWith('Ünïcødé Filament')).toBe(true);
		expect(OPENSPOOL_ROOM).toBe(room);
	});

	// The worst a brand or material can be: 4 bytes a character, or 6 once
	// JSON escapes it.
	const worst = {
		...base,
		material_code: 'PETG-CF',
		finish: 'translucent' as const,
		bed_temp_min_c: 100,
		bed_temp_max_c: 110
	};
	it.each([
		['emoji', { brand_name: '🧵'.repeat(100) }],
		['control characters', { brand_name: '\u0001'.repeat(100) }],
		['a long material code', { material_code: 'X'.repeat(600) }],
		['both', { brand_name: '\u0001'.repeat(100), material_code: '\u0001'.repeat(600) }]
	])('fits an NTAG215 with %s', (_, over) => {
		const tag = openSpoolTag({ ...worst, ...over });
		expect(openSpoolBytes(tag).length).toBeLessThanOrEqual(OPENSPOOL_ROOM);
		// Cut by whole characters: no half emoji.
		expect(() => encodeURIComponent(tag.brand)).not.toThrow();
		expect(tag.brand.length).toBeGreaterThan(0);
		expect(tag.type.length).toBeGreaterThan(0);
	});

	it('reads OpenSpool JSON only', () => {
		expect(parseOpenSpool('{"protocol":"openspool","type":"PLA"}')).toEqual({
			protocol: 'openspool',
			type: 'PLA'
		});
		expect(parseOpenSpool('{"protocol":"other"}')).toBeNull();
		expect(parseOpenSpool('[1]')).toBeNull();
		expect(parseOpenSpool('not json')).toBeNull();
	});
});
