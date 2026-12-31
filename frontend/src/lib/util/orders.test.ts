import { describe, expect, it } from 'vitest';
import {
	blankOrder,
	discountTooBig,
	VIEWS,
	itemKey,
	localToday,
	nextAction,
	nextStep,
	orderSteps,
	otherStep,
	overdue,
	platesDone,
	slicedPlates,
	surchargeOn,
	surchargeText,
	rateText,
	taxChoiceOf,
	toDraft,
	totals
} from './orders.ts';
import type { Order, OrderStatus } from '#lib/api/types.ts';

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
		const ship = 'ship' as const;
		expect(nextStep({ status: 'quote', delivery_method: ship })).toEqual({
			status: 'confirmed',
			label: 'Confirm Order'
		});
		expect(nextStep({ status: 'printing', delivery_method: ship })?.status).toBe('ready');
		expect(otherStep({ status: 'printing' })).toEqual({
			status: 'assembling',
			label: 'Start Assembling'
		});
		expect(nextStep({ status: 'assembling', delivery_method: ship })?.status).toBe('ready');
		expect(otherStep({ status: 'assembling' })).toBeNull();
		expect(otherStep({ status: 'confirmed' })).toBeNull();
		expect(nextStep({ status: 'shipped', delivery_method: ship })?.label).toBe('Mark Completed');
		expect(nextStep({ status: 'completed', delivery_method: ship })).toBeNull();
		expect(nextStep({ status: 'cancelled', delivery_method: ship })).toBeNull();
	});

	it('moves a ready order on the way it reaches its customer', () => {
		expect(nextStep({ status: 'ready', delivery_method: 'ship' })).toEqual({
			status: 'shipped',
			label: 'Mark Shipped'
		});
		expect(nextStep({ status: 'ready', delivery_method: 'pickup' })).toEqual({
			status: 'pickup',
			label: 'Ready for Pickup'
		});
		expect(nextStep({ status: 'ready', delivery_method: 'delivery' })).toEqual({
			status: 'delivery',
			label: 'Ready for Delivery'
		});
		// No second way on from Ready: the method chooses.
		expect(otherStep({ status: 'ready' })).toBeNull();
		expect(nextStep({ status: 'pickup', delivery_method: 'pickup' })).toEqual({
			status: 'completed',
			label: 'Mark Picked Up'
		});
		expect(nextStep({ status: 'delivery', delivery_method: 'delivery' })).toEqual({
			status: 'completed',
			label: 'Mark Delivered'
		});
	});

	it('is overdue only while still to be sent or dropped off', () => {
		const today = new Date('2026-12-09T12:00:00Z');
		expect(overdue({ due_date: '2026-12-08', status: 'printing' }, today)).toBe(true);
		expect(overdue({ due_date: '2026-12-09', status: 'printing' }, today)).toBe(false);
		expect(overdue({ due_date: '2026-12-08', status: 'assembling' }, today)).toBe(true);
		expect(overdue({ due_date: '2026-12-08', status: 'delivery' }, today)).toBe(true);
		expect(overdue({ due_date: '2026-12-09', status: 'delivery' }, today)).toBe(false);
		expect(overdue({ due_date: '2026-12-08', status: 'shipped' }, today)).toBe(false);
		expect(overdue({ due_date: '2026-12-08', status: 'pickup' }, today)).toBe(false);
		expect(overdue({ due_date: null, status: 'confirmed' }, today)).toBe(false);
	});

	it("isn't late on its due date late in the evening, where UTC is already tomorrow", () => {
		const zone = process.env.TZ;
		process.env.TZ = 'America/Los_Angeles';
		try {
			// 9 December at 20:00 in Los Angeles is 10 December in UTC.
			const evening = new Date('2026-12-10T04:00:00Z');
			expect(overdue({ due_date: '2026-12-09', status: 'printing' }, evening)).toBe(false);
			expect(overdue({ due_date: '2026-12-08', status: 'printing' }, evening)).toBe(true);
		} finally {
			if (zone === undefined) delete process.env.TZ;
			else process.env.TZ = zone;
		}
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

describe('plates', () => {
	const plate = (n: number) => ({ plate: n });
	it("takes the plate count a model's sliced 3MF has", () => {
		expect(slicedPlates([{ plates: [] }, { plates: [1, 2, 3].map(plate) }])).toBe(3);
		// Two 3MFs that agree.
		expect(slicedPlates([{ plates: [1, 2].map(plate) }, { plates: [1, 2].map(plate) }])).toBe(2);
	});
	it("doesn't guess between 3MFs that differ, or without one", () => {
		expect(slicedPlates([{ plates: [1].map(plate) }, { plates: [1, 2].map(plate) }])).toBeNull();
		expect(slicedPlates([{ plates: [] }])).toBeNull();
		expect(slicedPlates([])).toBeNull();
	});
	it('says how many plates are printed of the ones the pieces need', () => {
		const item = { plates: 6, plates_printed: 4, quantity: 2, printed_by_hand: 0 };
		expect(platesDone(item)).toBe('4 of 12 plates printed');
		// A piece marked printed by hand needs no plates.
		expect(platesDone({ ...item, printed_by_hand: 1 })).toBe('4 of 6 plates printed');
		expect(platesDone({ ...item, plates_printed: 20 })).toBe('12 of 12 plates printed');
	});
	it('says nothing for a piece of one plate', () => {
		expect(
			platesDone({ plates: 1, plates_printed: 3, quantity: 3, printed_by_hand: 0 })
		).toBeNull();
		expect(
			platesDone({ plates: 3, plates_printed: 0, quantity: 1, printed_by_hand: 1 })
		).toBeNull();
	});
});

describe('tax on an order', () => {
	const calculated = {
		...toDraft({
			customer_id: null,
			address_id: null,
			billing_address_id: null,
			status: 'quote',
			source: null,
			external_ref: null,
			currency: 'USD',
			discount: 0,
			shipping: 5,
			tax: 1.9,
			tax_included: 0,
			tax_mode: 'rate',
			tax_details: null,
			ordered_on: '2026-12-28',
			due_date: null,
			delivery_method: 'ship',
			carrier: null,
			tracking: null,
			notes: null,
			invoice_note: null,
			version: 3,
			items: [
				{ id: 'i1', description: 'Sign', quantity: 2, plates: 1, unit_price: 10, taxable: false }
			]
		} as unknown as Order)
	};

	it('keeps a worked-out tax worked out from the order’s copy, and items’ taxable', () => {
		expect(calculated.tax_details).toEqual({ mode: 'rate' });
		expect(calculated.items?.[0].taxable).toBe(false);
	});

	it('keeps an untaxed order’s reason, and leaves a typed one as it was', () => {
		const o = {
			tax_mode: 'untaxed',
			tax_details: { untaxed_reason: 'resale', untaxed_note: 'On file' }
		} as unknown as Order;
		expect(taxChoiceOf(o)).toEqual({
			mode: 'untaxed',
			untaxed_reason: 'resale',
			untaxed_note: 'On file'
		});
		expect(taxChoiceOf({ tax_mode: 'manual', tax_details: null } as unknown as Order)).toBeNull();
	});

	it('limits a discount to the items and shipping while the tax is worked out', () => {
		const d = { ...calculated, discount: 25 };
		expect(discountTooBig(d)).toBe(false);
		d.discount = 25.01;
		// The typed tax doesn't count: it's worked out again.
		expect(discountTooBig(d)).toBe(true);
	});

	it('names a rate with its percent', () => {
		expect(rateText({ name: 'Austin, TX', total: 8.25 })).toBe('Austin, TX · 8.25%');
		expect(rateText({ name: 'Quebec', total: 14.975 })).toBe('Quebec · 14.975%');
	});
});

describe('the work board', () => {
	it('has a tab for each stage, then money, then the rest', () => {
		expect(VIEWS.map((v) => v.label)).toEqual([
			'To print',
			'Printing',
			'To send',
			'Unpaid',
			'Quotes',
			'Shipped and done',
			'Cancelled',
			'All',
			'Archived'
		]);
	});
});

describe('the steps of an order', () => {
	const steps = (status: OrderStatus, delivery_method: 'ship' | 'pickup' | 'delivery' = 'ship') =>
		orderSteps({ status, delivery_method }).map((s) => `${s.label}:${s.at}`);

	it('says which are done, which it is at, and what is to come', () => {
		expect(steps('ready')).toEqual([
			'Confirmed:done',
			'Printing:done',
			'Ready:now',
			'Shipped:next',
			'Completed:next'
		]);
	});

	it('follows how it reaches the customer', () => {
		expect(steps('ready', 'pickup')[3]).toBe('Pending pickup:next');
		expect(steps('delivery', 'delivery')[3]).toMatch(/:now$/);
		// Moved to pickup by hand, though it ships.
		expect(steps('pickup')[3]).toBe('Pending pickup:now');
	});

	it('has a step for a quote or assembling only while it is one', () => {
		expect(steps('quote')[0]).toBe('Quote:now');
		expect(steps('assembling')[2]).toBe('Assembling:now');
		expect(steps('confirmed')).toHaveLength(5);
	});

	it('ends with every step done, and has none once cancelled', () => {
		expect(steps('completed').at(-1)).toBe('Completed:done');
		expect(steps('cancelled')).toEqual([]);
	});
});

describe('the action on an order', () => {
	const at = (status: OrderStatus, pieces: number, printed: number) =>
		nextAction({ status, delivery_method: 'ship', pieces, printed });

	it('is the next step', () => {
		expect(at('confirmed', 3, 2)?.label).toBe('Start Printing');
		// Nothing to print is not everything printed.
		expect(at('confirmed', 0, 0)?.label).toBe('Start Printing');
	});

	it('skips printing when everything is printed', () => {
		expect(at('confirmed', 3, 3)).toEqual({ status: 'ready', label: 'Mark Ready' });
		expect(at('quote', 3, 3)?.status).toBe('confirmed');
	});
});
