import { describe, expect, it } from 'vitest';
import {
	blankOrder,
	discountTooBig,
	inView,
	itemKey,
	localToday,
	nextStep,
	otherStep,
	overdue,
	pastItems,
	surchargeOn,
	surchargeText,
	totals
} from './orders.ts';
import type { Order } from '#lib/api/types.ts';

describe('orders', () => {
	it('adds up the items, then discount, shipping and tax', () => {
		const d = blankOrder('USD');
		d.items = [
			{ id: null, description: 'Dragon', quantity: 2, unit_price: 12.5 },
			{ id: null, description: 'Keychain', quantity: 3, unit_price: 0.1 }
		];
		d.discount = 2;
		d.shipping = 5.5;
		d.tax = 1.25;
		expect(totals(d)).toEqual({ subtotal: 25.3, total: 30.05 });
	});
	it('lets the discount cover the whole total, shipping and tax included', () => {
		const d = blankOrder('USD');
		d.items = [{ id: null, description: 'Dragon', quantity: 2, unit_price: 5 }];
		d.shipping = 2;
		d.tax = 1;
		d.discount = 13;
		expect(discountTooBig(d)).toBe(false);
		expect(totals(d).total).toBe(0);
		d.discount = 13.01;
		expect(discountTooBig(d)).toBe(true);
	});
	it('offers the next step until it is done', () => {
		expect(nextStep({ status: 'quote' })?.status).toBe('confirmed');
		expect(nextStep({ status: 'ready' })?.status).toBe('shipped');
		expect(nextStep({ status: 'pickup' })?.status).toBe('completed');
		expect(otherStep({ status: 'ready' })?.status).toBe('pickup');
		expect(otherStep({ status: 'printing' })).toBeNull();
		expect(nextStep({ status: 'completed' })).toBeNull();
		expect(nextStep({ status: 'cancelled' })).toBeNull();
	});
	it('is overdue only while still to be sent', () => {
		const today = new Date('2026-12-09T12:00:00Z');
		expect(overdue({ due_date: '2026-12-08', status: 'printing' }, today)).toBe(true);
		expect(overdue({ due_date: '2026-12-09', status: 'printing' }, today)).toBe(false);
		expect(overdue({ due_date: '2026-12-08', status: 'shipped' }, today)).toBe(false);
		expect(overdue({ due_date: '2026-12-08', status: 'pickup' }, today)).toBe(false);
		expect(overdue({ due_date: null, status: 'confirmed' }, today)).toBe(false);
	});

	it('works out a surcharge', () => {
		const card = { surcharge_pct: 3, surcharge_flat: 0.3 };
		expect(surchargeOn(card, 50)).toBe(1.8);
		expect(surchargeOn(card, 0)).toBe(0);
		expect(surchargeOn({ surcharge_pct: 0, surcharge_flat: 0 }, 50)).toBe(0);
		expect(surchargeText({ surcharge_pct: 0, surcharge_flat: 0 }, 'USD')).toBe('');
		expect(surchargeText({ surcharge_pct: 3, surcharge_flat: 0 }, 'USD')).toBe('3% surcharge');
	});

	it('gives today in local time', () => {
		expect(localToday(new Date(2026, 0, 5, 23, 30))).toBe('2026-01-05');
	});
});

describe('itemKey', () => {
	it('counts plurals and case as one item', () => {
		expect(itemKey('Dice towers')).toBe(itemKey('dice  tower'));
		expect(itemKey('Boxes')).toBe('box');
		expect(itemKey('Keychain Accessories')).toBe('keychain accessory');
		expect(itemKey('Glass')).toBe('glass');
		expect(itemKey('Dragon')).toBe('dragon');
	});
});

describe('pastItems', () => {
	it('lists each item once, with its newest price', () => {
		const o = (created_at: string, items: [string, number][]) =>
			({
				created_at,
				items: items.map(([description, unit_price]) => ({ description, unit_price }))
			}) as unknown as Order;
		expect(
			pastItems([
				o('2026-11-01T00:00:00Z', [['Dice tower', 20]]),
				o('2026-12-01T00:00:00Z', [
					['Dice towers', 25],
					['Dragon', 40]
				])
			])
		).toEqual([
			{ description: 'Dice towers', unit_price: 25 },
			{ description: 'Dragon', unit_price: 40 }
		]);
	});
});

describe('order tabs', () => {
	const o = (status: Order['status'], balance: number) => ({ status, balance });

	it('keeps an unpaid order open, whatever else it is', () => {
		expect(inView(o('shipped', 20), 'open')).toBe(true);
		expect(inView(o('completed', 0.01), 'open')).toBe(true);
		expect(inView(o('shipped', 20), 'done')).toBe(false);
		// Paid, or overpaid: done.
		expect(inView(o('shipped', 0), 'open')).toBe(false);
		expect(inView(o('completed', -5), 'done')).toBe(true);
	});

	it('leaves quotes and cancelled orders where they are, owed or not', () => {
		expect(inView(o('quote', 50), 'open')).toBe(false);
		expect(inView(o('quote', 50), 'quotes')).toBe(true);
		expect(inView(o('cancelled', 50), 'open')).toBe(false);
		expect(inView(o('cancelled', 50), 'cancelled')).toBe(true);
	});

	it('shows orders still being made as open, paid or not', () => {
		expect(inView(o('printing', 0), 'open')).toBe(true);
		expect(inView(o('pickup', 30), 'open')).toBe(true);
		expect(inView(o('printing', 0), 'all')).toBe(true);
	});
});
