import { describe, expect, it } from 'vitest';
import { searchSpools } from './spoolSearch.ts';

const spool = (over: Partial<Parameters<typeof searchSpools>[0][0]> = {}) => ({
	brand_name: 'Bambu Lab',
	product_name: 'PLA Basic',
	material_code: 'PLA',
	color_name: 'Jade White',
	label_code: 'A12',
	location_name: 'Dry box',
	...over
});

describe('searchSpools', () => {
	const list = [
		spool(),
		spool({
			brand_name: 'Polymaker',
			product_name: null,
			material_code: 'PETG',
			color_name: 'Black',
			label_code: null,
			location_name: null
		})
	];

	it('returns everything for an empty query', () => {
		expect(searchSpools(list, '  ')).toHaveLength(2);
	});

	it('needs every word, in any field, ignoring case', () => {
		expect(searchSpools(list, 'pla white')).toEqual([list[0]]);
		expect(searchSpools(list, 'petg BLACK')).toEqual([list[1]]);
		expect(searchSpools(list, 'pla black')).toEqual([]);
	});

	it('finds a label with or without the #', () => {
		expect(searchSpools(list, 'a12')).toEqual([list[0]]);
		expect(searchSpools(list, '#A12')).toEqual([list[0]]);
	});

	it('finds a location', () => {
		expect(searchSpools(list, 'dry')).toEqual([list[0]]);
	});

	it('finds a spool by the printer it is loaded in', () => {
		const loaded = spool({
			color_name: 'Red',
			in_printers: [{ printer_name: 'Voron 2.4', slot: 0 }]
		});
		expect(searchSpools([...list, loaded], 'voron')).toEqual([loaded]);
		expect(searchSpools([...list, loaded], 'red voron')).toEqual([loaded]);
	});
});
