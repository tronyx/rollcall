import { describe, expect, it } from 'vitest';
import type { Order, PaymentMethod } from '#lib/api/types.ts';
import {
	DEFAULT_MESSAGE,
	DEFAULT_REMINDER,
	DEFAULT_SUBJECT,
	fillTemplate
} from './invoiceEmail.ts';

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

	it('says the date to pay by, and leaves its line out without one', () => {
		const due = { ...order, payment_due_on: '2026-12-20' } as Order;
		expect(fillTemplate(DEFAULT_MESSAGE, due, null, {})).toContain(
			'The amount due is $15.00.\nPlease pay by Dec 20, 2026.\n\nThank you!'
		);
		expect(fillTemplate(DEFAULT_REMINDER, due, null, {})).toContain(
			'$15.00 is still to pay on invoice #12, which is attached.\nThe date to pay by: Dec 20, 2026.'
		);
		expect(fillTemplate(DEFAULT_REMINDER, order, null, {})).not.toMatch(/pay by|pay_by/);
		// One already paid asks for nothing.
		expect(fillTemplate(DEFAULT_MESSAGE, { ...due, balance: 0 }, null, {})).not.toMatch(/pay by/);
		// A subject is one line, so only the date goes.
		expect(fillTemplate('Pay {number} {pay_by}', order, null, {})).toBe('Pay #12');
	});

	it('says how long a quote holds, and nothing of it on an invoice', () => {
		const quote = { ...order, status: 'quote', valid_until: '2026-12-31' } as Order;
		expect(fillTemplate(DEFAULT_MESSAGE, quote, null, {})).toContain(
			'\nThis quote is valid until Dec 31, 2026.\n'
		);
		const confirmed = { ...quote, status: 'confirmed' } as Order;
		expect(fillTemplate(DEFAULT_MESSAGE, confirmed, null, {})).not.toMatch(/valid/);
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

	it('asks for the deposit until it is paid', () => {
		const deposit = { pct: 50, fixed: null, amount: 17.5, due: 17.5 };
		const quote = { ...order, status: 'quote', balance: 35, deposit } as Order;
		expect(fillTemplate(DEFAULT_MESSAGE, quote, null, {})).toContain(
			'The amount due is $35.00.\nTo start, please pay a deposit of $17.50.\n\nThank you!'
		);
		const paid = { ...quote, deposit: { ...deposit, due: 0 } };
		expect(fillTemplate(DEFAULT_MESSAGE, paid, null, {})).not.toMatch(/deposit/);
	});

	it('gives a link to pay with while there is one', () => {
		const way = {
			name: 'PayPal',
			on_invoices: true,
			surcharge_pct: 0,
			surcharge_flat: 0,
			link: 'https://paypal.me/sams/{amount}'
		} as unknown as PaymentMethod;
		expect(fillTemplate(DEFAULT_MESSAGE, order, null, {}, [way])).toContain(
			'The amount due is $15.00.\nPay online: https://paypal.me/sams/15.00\n\nThank you!'
		);
		expect(fillTemplate(DEFAULT_REMINDER, order, null, {}, [way])).toContain('Pay online: https');
		expect(fillTemplate(DEFAULT_REMINDER, order, null, {})).not.toContain('Pay online');
	});

	it('asks a quote for what is left and leaves no gaps where details are missing', () => {
		const quote = { ...order, status: 'quote' } as Order;
		expect(fillTemplate(DEFAULT_SUBJECT, quote, null, {})).toBe('Quote #12');
		expect(fillTemplate(DEFAULT_MESSAGE, quote, null, {})).toBe(
			'Hi,\n\nYour quote #12 is attached. The amount due is $15.00.\n\nThank you!'
		);
		expect(fillTemplate('{unknown} {total}', quote, null, {})).toBe('{unknown} $35.00');
	});
});
