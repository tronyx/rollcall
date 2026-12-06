import { describe, expect, it } from 'vitest';
import {
	checkDeduct,
	checkReading,
	expectedGross,
	inUseWeight,
	maxDeduct,
	quickAmounts,
	quickLabel
} from './deduct.ts';

const spool = (remaining: number, initial = 1000, count = 1) => ({
	initial_weight_g: initial,
	remaining_weight_g: remaining,
	spool_count: count
});

describe('quick amounts', () => {
	it('come from the settings, with 10 and 50 when they say nothing', () => {
		expect(quickAmounts(null)).toEqual([10, 50]);
		expect(quickAmounts({})).toEqual([10, 50]);
		expect(quickAmounts({ quick_deduct_1_g: 2.5, quick_deduct_2_g: 25 })).toEqual([2.5, 25]);
		expect(quickAmounts({ quick_deduct_1_g: 0, quick_deduct_2_g: null })).toEqual([10, 50]);
	});

	it('label without needless decimals', () => {
		expect(quickLabel(10)).toBe('−10g');
		expect(quickLabel(2.5)).toBe('−2.5g');
		expect(quickLabel(100)).toBe('−100g');
	});
});

describe('checkDeduct', () => {
	it('is fine within what is left, down to the last gram', () => {
		expect(checkDeduct(spool(810), 10)).toBe('ok');
		expect(checkDeduct(spool(810), 810)).toBe('ok');
	});

	it('asks before taking more than is left', () => {
		expect(checkDeduct(spool(810), 810.01)).toBe('empties');
		expect(checkDeduct(spool(40), 50)).toBe('empties');
		expect(checkDeduct(spool(40), 1100)).toBe('empties');
	});

	it('calls more than the spool ever held a typo', () => {
		expect(maxDeduct(spool(810))).toBe(1100);
		expect(checkDeduct(spool(810), 1100.01)).toBe('impossible');
		expect(checkDeduct(spool(810), 99999)).toBe('impossible');
		// Three spools in one entry held three times as much.
		expect(checkDeduct(spool(2500, 3000, 3), 2600)).toBe('empties');
		expect(checkDeduct(spool(2500, 3000, 3), 3400)).toBe('impossible');
	});
});

describe('expected scale reading', () => {
	it('is what is left plus the empty spool', () => {
		expect(expectedGross(spool(810), 224)).toBe(1034);
		expect(expectedGross(spool(0), 224)).toBe(224);
		expect(expectedGross(spool(810), null)).toBeNull();
	});

	it('weighs only the spool in use of an entry of several', () => {
		// 3 × 1000 g with 2600 g left: two full ones and one at 600 g.
		expect(inUseWeight(spool(2600, 3000, 3))).toBe(600);
		expect(expectedGross(spool(2600, 3000, 3), 250)).toBe(850);
		// All full: the one on the scale is a full one.
		expect(inUseWeight(spool(3000, 3000, 3))).toBe(1000);
		// Exactly two left: the one in use is full.
		expect(inUseWeight(spool(2000, 3000, 3))).toBe(1000);
		expect(inUseWeight(spool(0, 3000, 3))).toBe(0);
	});
});

describe('checkReading', () => {
	it('is fine for a reading above the empty spool', () => {
		expect(checkReading(spool(810), 900, 224)).toEqual({ net: 676, kind: 'ok' });
	});

	it('warns when the reading is under the empty spool', () => {
		expect(checkReading(spool(810), 100, 224)).toEqual({ net: 0, kind: 'below_empty' });
	});

	it('warns when the reading is exactly the empty spool', () => {
		expect(checkReading(spool(810), 224, 224)).toEqual({ net: 0, kind: 'empties' });
	});

	it('catches a reading no spool of this size could give', () => {
		expect(checkReading(spool(810), 2240, 224).kind).toBe('too_much');
		expect(checkReading(spool(810), 1300, 224).kind).toBe('ok');
		expect(checkReading(spool(810), 1330, 224).kind).toBe('too_much');
	});
});
