import { describe, expect, it } from 'vitest';
import type { Order } from '#lib/api/types.ts';
import { DEFAULT_MESSAGE, DEFAULT_SUBJECT, fillTemplate } from './invoiceEmail.ts';

const order = {
	number: 12,
	status: 'confirmed',
	currency: 'USD',
	total: 35,
	balance: 15
} as Order;

describe('fillTemplate', () => {
	it('fills in the order, customer and business', () => {
		const brand = { business_name: "Sam's Prints" };
		expect(fillTemplate(DEFAULT_SUBJECT, order, { name: 'Pat Doe' }, brand)).toBe(
			"Invoice #12 from Sam's Prints"
		);
		expect(fillTemplate(DEFAULT_MESSAGE, order, { name: 'Pat Doe' }, brand)).toBe(
			"Hi Pat,\n\nYour invoice #12 is attached. The amount due is $15.00.\n\nThank you!\nSam's Prints"
		);
	});

	it('greets the person at a business, or the business when there is no one', () => {
		const brand = {};
		const maple = { name: 'Jo Park', kind: 'business' as const, company: 'Maple & Co.' };
		expect(fillTemplate('Hi {customer},', order, maple, brand)).toBe('Hi Jo,');
		expect(fillTemplate('Hi {customer},', order, { ...maple, name: 'Maple & Co.' }, brand)).toBe(
			'Hi Maple & Co.,'
		);
	});

	it("gives an invoice's own number", () => {
		const invoice = { ...order, invoice_number: 7 } as Order;
		expect(fillTemplate('{Kind} {number}', invoice, null, {})).toBe('Invoice 7');
	});

	it('asks a quote for its total and leaves no gaps where details are missing', () => {
		const quote = { ...order, status: 'quote' } as Order;
		expect(fillTemplate(DEFAULT_SUBJECT, quote, null, {})).toBe('Quote #12');
		expect(fillTemplate(DEFAULT_MESSAGE, quote, null, {})).toBe(
			'Hi,\n\nYour quote #12 is attached. The amount due is $35.00.\n\nThank you!'
		);
		expect(fillTemplate('{unknown} {total}', quote, null, {})).toBe('{unknown} $35.00');
	});
});
