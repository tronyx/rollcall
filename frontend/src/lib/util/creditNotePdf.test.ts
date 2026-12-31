// A credit note as a PDF: what came back, its tax, and the refund.
import { describe, expect, it } from 'vitest';
import type { Credit, Order } from '#lib/api/types.ts';
import { creditNotePdf } from './creditNotePdf.ts';
import { invoicePdf } from './invoicePdf.ts';

const cn1: Credit = {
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
	taxes: [],
	created_at: '2026-12-28T10:00:00Z'
};

const order = {
	id: 'o1',
	number: 12,
	invoice_number: 7,
	status: 'confirmed',
	currency: 'USD',
	ordered_on: '2026-12-01',
	due_date: null,
	subtotal: 60.95,
	discount: 5,
	shipping: 8.5,
	tax: 5.32,
	total: 69.77,
	net_total: 51.87,
	credited: 17.9,
	amount_paid: 51.87,
	balance: 0,
	tax_mode: 'rate',
	tax_details: {
		label: 'Sales tax',
		total_rate: 8.25,
		prices_include: false,
		round_each: false,
		parts: []
	},
	customer_details: { name: 'Pat Doe', email: null, phone: null, address: null },
	items: [
		{ id: 'i1', description: 'Dragon', quantity: 2, unit_price: 18 },
		{ id: 'i2', description: 'Dragon egg', quantity: 1, unit_price: 24.95 }
	],
	payments: [
		{ id: 'p1', kind: 'payment', amount: 69.77, paid_on: '2026-12-01', method: 'Card' },
		{ id: 'p2', kind: 'refund', amount: 17.9, paid_on: '2026-12-28', method: 'Card' }
	],
	credits: [cn1]
} as unknown as Order;

describe('the credit note PDF', () => {
	it('says what came back, its tax and the refund, naming the invoice', async () => {
		const raw = (await creditNotePdf({ order, credit: cn1, brand: {} })).output();
		expect(raw).toContain('Credit note CN-1');
		expect(raw).toContain('For invoice 7');
		expect(raw).toContain('Dragon');
		expect(raw).toContain('$16.53');
		expect(raw).toContain('Sales tax \\(8.25%\\)');
		expect(raw).toContain('$17.90');
		expect(raw).toContain('Refunded');
		expect(raw).toContain('Broke in the post');
		expect(raw).toContain('Pat Doe');
	});
});

describe('an invoice with a credit note', () => {
	it('lists the credit, so the balance adds up', async () => {
		const raw = (await invoicePdf({ order, brand: {}, methods: [] })).output();
		expect(raw).toContain('Credit note CN-1');
		expect(raw).toContain('-$17.90');
	});
});
