import { describe, expect, it } from 'vitest';
import { openSpoolBytes, openSpoolTag, parseOpenSpool } from './openspool.ts';

const ID = '0192f0a4-7b1c-7d2e-9f00-123456789abc';
const base = {
	id: ID,
	brand_name: 'Polymaker',
	material_code: 'PLA-SILK',
	color_hex: '#aabbcc',
	nozzle_temp_min_c: 205,
	nozzle_temp_max_c: 225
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
			rollcall_id: ID
		});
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

	it('fits an NTAG215', () => {
		const long = openSpoolTag({ ...base, brand_name: 'A very long brand name for a spool' });
		expect(openSpoolBytes(long).length).toBeLessThan(400);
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
