import { describe, expect, it } from 'vitest';
import type { Spool } from '#lib/api/types.ts';
import { mergePlan } from './merge.ts';

let n = 0;
function spool(over: Partial<Spool> = {}): Spool {
	n += 1;
	return {
		id: `s${n}`,
		access: 'owner',
		status: 'sealed',
		filament_id: 'f1',
		is_refill: false,
		spool_count: 1,
		spool_weight_g: 1000,
		initial_weight_g: 1000,
		purchase_price: 20,
		currency: 'USD',
		created_at: `2026-12-0${n % 9}T00:00:00Z`,
		...over
	} as Spool;
}

describe('mergePlan', () => {
	it('folds the others into the oldest', () => {
		const a = spool({ created_at: '2026-12-05T00:00:00Z' });
		const b = spool({ created_at: '2026-12-01T00:00:00Z' });
		const c = spool({ created_at: '2026-12-03T00:00:00Z' });
		const plan = mergePlan([a, b, c]);
		expect(plan.ok).toBe(true);
		if (!plan.ok) return;
		expect(plan.into.id).toBe(b.id);
		expect(plan.from.map((s) => s.id)).toEqual([c.id, a.id]);
		expect(plan.spools).toBe(3);
		expect(plan.filled).toBeNull();
	});

	it('counts spools with no price at the average per gram of the priced ones', () => {
		const spools = [
			spool({ purchase_price: 20 }),
			spool({ purchase_price: null }),
			spool({ purchase_price: 50, spool_count: 2, initial_weight_g: 2000 }),
			spool({ purchase_price: null, currency: 'EUR' })
		];
		const plan = mergePlan(spools);
		expect(plan.ok).toBe(true);
		if (!plan.ok) return;
		// 70 for 3000 g: 23.33 a 1 kg spool.
		expect(plan.filled).toEqual({ spools: 2, each: 23.33, currency: 'USD' });
	});

	it('fills in nothing when no entry has a price', () => {
		const plan = mergePlan([spool({ purchase_price: null }), spool({ purchase_price: null })]);
		expect(plan.ok && plan.filled).toBeNull();
	});

	it('says why spools cannot be merged', () => {
		const why = (spools: Spool[]) => {
			const plan = mergePlan(spools);
			return plan.ok ? null : plan.reason;
		};
		expect(why([spool()])).toMatch(/two or more/);
		expect(why([spool(), spool({ status: 'active' })])).toMatch(/sealed/);
		expect(why([spool(), spool({ access: 'edit' })])).toMatch(/your own/);
		expect(why([spool(), spool({ filament_id: 'f2' })])).toMatch(/same filament/);
		expect(why([spool(), spool({ is_refill: true })])).toMatch(/refill/);
		expect(why([spool(), spool({ spool_weight_g: 750 })])).toMatch(/size/);
		// A currency without a price doesn't count.
		expect(why([spool(), spool({ currency: 'EUR', purchase_price: null })])).toBeNull();
	});

	it('converts prices in other currencies to the oldest entry’s', () => {
		const usd = spool({ created_at: '2026-12-01T00:00:00Z' });
		const eur = spool({ currency: 'EUR', created_at: '2026-12-02T00:00:00Z' });
		const gbp = spool({ currency: 'GBP', created_at: '2026-12-03T00:00:00Z' });
		const plan = mergePlan([gbp, eur, usd]);
		expect(plan.ok).toBe(true);
		if (!plan.ok) return;
		expect(plan.converted).toEqual({ from: ['EUR', 'GBP'], to: 'USD' });
		// One currency: nothing to convert.
		const same = mergePlan([spool(), spool()]);
		expect(same.ok && same.converted).toBeNull();
	});

	it('leaves out the average when it would mix currencies', () => {
		const plan = mergePlan([
			spool({ created_at: '2026-12-01T00:00:00Z' }),
			spool({ currency: 'EUR' }),
			spool({ purchase_price: null })
		]);
		expect(plan.ok && plan.filled).toEqual({ spools: 1, each: null, currency: 'USD' });
	});
});
