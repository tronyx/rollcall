// A credit note's lines and totals, the same on its page and in its PDF.
import { describe, expect, it } from 'vitest';
import type { Credit, Order } from '#lib/api/types.ts';
import { creditFileName, creditLeft, creditNote, creditNumber } from './creditNote.ts';

const credit = (c: Partial<Credit>): Credit => ({
	id: 'c1',
	number: 1,
	credited_on: '2026-12-28',
	charged: 16.53,
	tax: 1.37,
	money: 17.9,
	shipping: 0,
	shipping_tax: 0,
	tax_estimated: false,
	reason: 'Broke in the post',
	note: null,
	refund_id: 'p2',
	items: [{ item_id: 'i1', quantity: 1, charged: 16.53, tax: 1.37 }],
	taxes: [
		{ name: 'Texas', rate: 6.25, tax_amount: 1.04 },
		{ name: 'City', rate: 1, tax_amount: 0.17 },
		{ name: 'Transit', rate: 1, tax_amount: 0.16 }
	],
	created_at: '2026-12-28T10:00:00Z',
	...c
});

const austin = {
	number: 12,
	invoice_number: 7,
	status: 'confirmed',
	currency: 'USD',
	shipping: 8.5,
	tax_mode: 'rate',
	tax_details: {
		label: 'Sales tax',
		total_rate: 8.25,
		prices_include: false,
		round_each: false,
		parts: []
	},
	items: [
		{ id: 'i1', description: 'Dragon', quantity: 2 },
		{ id: 'i2', description: 'Dragon egg', quantity: 1 }
	],
	payments: [{ id: 'p2', kind: 'refund', amount: 17.9, method: 'Card', paid_on: '2026-12-28' }],
	credits: [] as Credit[]
} as unknown as Order;

describe('a credit note', () => {
	it('is numbered on its own, and names the invoice', () => {
		const c = credit({});
		expect(creditNumber(c)).toBe('CN-1');
		expect(creditFileName(c)).toBe('Credit note CN-1.pdf');
		const n = creditNote(austin, c);
		expect(n.title).toBe('Credit note CN-1');
		expect(n.against).toBe('For invoice 7 · Order #12');
	});

	it('lists the items back at what was charged, with the tax added', () => {
		const n = creditNote(austin, credit({}));
		expect(n.lines).toEqual([{ label: 'Dragon', quantity: 1, amount: 16.53 }]);
		expect(n.subtotal).toBe(16.53);
		expect(n.added).toEqual([{ label: 'Sales tax (8.25%)', amount: 1.37 }]);
		expect(n.included).toEqual([]);
		expect(n.total).toBe(17.9);
		expect(n.refund?.method).toBe('Card');
	});

	it('lists shipping, an amount and tax alone', () => {
		const ship = creditNote(
			austin,
			credit({ items: [], charged: 8.5, tax: 0.7, money: 9.2, shipping: 8.5, shipping_tax: 0.7 })
		);
		expect(ship.lines).toEqual([{ label: 'Shipping', quantity: null, amount: 8.5 }]);
		const some = creditNote(austin, credit({ items: [], charged: 9.24, tax: 0.76, money: 10 }));
		expect(some.lines).toEqual([{ label: 'Credit', quantity: null, amount: 9.24 }]);
		const tax = creditNote(austin, credit({ items: [], charged: 0, tax: 1, money: 1 }));
		expect(tax.lines).toEqual([]);
		expect(tax.added[0].amount).toBe(1);
	});

	it('says tax inside the prices, and a typed tax as estimated', () => {
		const vat = {
			...austin,
			currency: 'GBP',
			tax_details: { ...austin.tax_details!, label: 'VAT', total_rate: 20, prices_include: true }
		} as Order;
		const n = creditNote(vat, credit({ charged: 10.8, tax: 1.8, money: 10.8, taxes: [] }));
		expect(n.added).toEqual([]);
		expect(n.included).toEqual([{ label: 'Includes VAT (20%)', amount: 1.8 }]);
		expect(n.total).toBe(10.8);
		const typed = { ...austin, tax_mode: 'manual', tax_details: null } as unknown as Order;
		const e = creditNote(typed, credit({ tax: 0.72, tax_estimated: true, taxes: [] }));
		expect(e.added).toEqual([{ label: 'Tax (estimated)', amount: 0.72 }]);
		// Each part, where the order rounds them one by one.
		const each = {
			...austin,
			tax_details: { ...austin.tax_details!, round_each: true }
		} as Order;
		expect(creditNote(each, credit({})).added.map((l) => l.label)).toEqual([
			'Texas (6.25%)',
			'City (1%)',
			'Transit (1%)'
		]);
	});

	it('says what is left to take back', () => {
		const o = {
			...austin,
			credits: [credit({}), credit({ id: 'c2', items: [], shipping: 8.5 })]
		} as Order;
		const left = creditLeft(o);
		expect(left.items.get('i1')).toBe(1);
		expect(left.items.get('i2')).toBe(1);
		expect(left.shipping).toBe(false);
		expect(creditLeft(austin).shipping).toBe(true);
	});
});
