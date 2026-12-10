import { describe, expect, it } from 'vitest';
import {
	blankOrder,
	localToday,
	nextStep,
	otherStep,
	overdue,
	surchargeOn,
	surchargeText,
	totals
} from './orders.ts';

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
