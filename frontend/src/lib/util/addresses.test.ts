import { describe, expect, it } from 'vitest';
import { billsTo, shipsTo } from './addresses.ts';

const a = (id: string, ships = false, bills = false) => ({
	id,
	ships_default: ships,
	bills_default: bills
});

describe('default addresses', () => {
	it('is the one marked', () => {
		const c = { addresses: [a('a1', false, true), a('a2', true)] };
		expect(shipsTo(c)?.id).toBe('a2');
		expect(billsTo(c)?.id).toBe('a1');
	});

	it('is the first when none is marked, and nothing without addresses', () => {
		expect(shipsTo({ addresses: [a('a1'), a('a2')] })?.id).toBe('a1');
		expect(billsTo({ addresses: [] })).toBeNull();
		expect(shipsTo(null)).toBeNull();
	});
});
