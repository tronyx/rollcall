import { describe, expect, it } from 'vitest';
import { powerLine, recordRows } from './records';
import type { UsageRecords } from '#lib/api/types.ts';

const href = (id: string) => `/models/${id}`;
const none: UsageRecords = {
	most_printed_model: null,
	favorite_filament: null,
	longest_print: null,
	shortest_print: null,
	most_filament: null,
	least_filament: null
};
const print = (over = {}) => ({
	id: 'p1',
	name: 'Benchy',
	model_id: 'm1',
	printer_name: 'X1C',
	duration_s: 10800,
	grams: 12.5,
	...over
});
const full: UsageRecords = {
	most_printed_model: { id: 'm9', name: 'Vase', prints: 2 },
	favorite_filament: {
		filament_id: 'f1',
		name: 'Bambu PLA · Red',
		color_hex: '#ff0000',
		grams: 145,
		prints: 3
	},
	longest_print: print(),
	shortest_print: print({ id: 'p2', name: 'Clip', model_id: null }),
	most_filament: print({ id: 'p3', name: 'Big', grams: 500 }),
	least_filament: print({ id: 'p4', name: 'Tiny', grams: 1.5 })
};

describe('recordRows', () => {
	it('gives six rows in order', () => {
		const rows = recordRows(full, href);
		expect(rows.map((r) => r.label)).toEqual([
			'Most printed model',
			'Favorite filament',
			'Longest print',
			'Shortest print',
			'Most filament',
			'Least filament'
		]);
		expect(rows[0]).toMatchObject({ name: 'Vase', detail: '2 prints', href: '/models/m9' });
		expect(rows[1]).toMatchObject({
			name: 'Bambu PLA · Red',
			detail: '145 g · 3 prints',
			href: null
		});
		expect(rows[2]).toMatchObject({ name: 'Benchy', detail: '3 h · X1C', href: '/models/m1' });
		expect(rows[3].href).toBeNull();
		expect(rows[4].detail).toBe('500 g');
		expect(rows[5].detail).toBe('1.5 g');
	});

	it('says "1 print" for one', () => {
		const r = { ...full, most_printed_model: { id: 'm', name: 'V', prints: 1 } };
		expect(recordRows(r, href)[0].detail).toBe('1 print');
	});

	it('shows just the duration without a printer', () => {
		const r = { ...full, longest_print: print({ printer_name: null }) };
		expect(recordRows(r, href)[2].detail).toBe('3 h');
	});

	it('leaves out null records, and all null gives none', () => {
		expect(recordRows({ ...full, favorite_filament: null }, href)).toHaveLength(5);
		expect(recordRows(none, href)).toEqual([]);
	});
});

describe('powerLine', () => {
	it('gives the kWh and what it cost', () => {
		const line = powerLine({ power_kwh: 0.59, power_cost: 0.09, power_currency: 'USD' });
		expect(line).toMatch(/^0\.59 kWh · .*0\.09 electricity$/);
	});

	it('gives just the kWh without a cost', () => {
		expect(powerLine({ power_kwh: 12.345, power_cost: null, power_currency: null })).toBe(
			'12.3 kWh'
		);
		expect(powerLine({ power_kwh: 0.3, power_cost: 0.1, power_currency: null })).toBe('0.3 kWh');
	});

	it('is null for a printer without watts', () => {
		expect(powerLine({ power_kwh: null, power_cost: null, power_currency: null })).toBeNull();
	});
});
