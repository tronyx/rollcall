import { describe, expect, it } from 'vitest';
import { slotChoices, slotName } from './shelf.ts';

describe('slotChoices', () => {
	it('gives one slot to a printer with one tool and no connection', () => {
		expect(slotChoices({ extra_nozzles: [] }, null)).toEqual([{ slot: 0, label: 'The printer' }]);
	});

	it('gives each tool of a printer with several', () => {
		const p = { extra_nozzles: [{ tool: 1, diameter_mm: 0.4 }] };
		expect(slotChoices(p, null).map((c) => c.label)).toEqual(['Tool T0', 'Tool T1']);
	});

	it('gives the filament slots set on a printer that is not connected', () => {
		const p = { extra_nozzles: [], filament_slots: 4 };
		expect(slotChoices(p, null).map((c) => c.label)).toEqual([
			'Slot 1',
			'Slot 2',
			'Slot 3',
			'Slot 4'
		]);
	});
});

describe('slotName', () => {
	it('names a Bambu Lab AMS slot', () => {
		expect(slotName(2, { kind: 'bambu' })).toBe('AMS 1 · slot 3');
	});

	it('counts from 1 without a connection', () => {
		expect(slotName(0, null)).toBe('slot 1');
	});
});
