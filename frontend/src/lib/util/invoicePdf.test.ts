import { describe, expect, it } from 'vitest';
import type { Order, PaymentMethod } from '#lib/api/types.ts';
import {
	emailPayLink,
	invoiceBranded,
	invoiceClosing,
	invoiceDated,
	invoiceDeposit,
	invoiceFileName,
	invoiceNumber,
	invoicePdf,
	payLink,
	pdfMoney,
	pdfText,
	waysToPay
} from './invoicePdf.ts';

const order = {
	id: 'o1',
	number: 12,
	customer_id: 'c1',
	customer_name: 'Pat Doe',
	address_id: null,
	address: null,
	// Who it was for when it was confirmed: the invoice says them, not the
	// customer as they are now.
	customer_details: {
		name: 'Pat Doe',
		email: 'pat@example.com',
		phone: null,
		address: {
			label: 'Home',
			recipient: null,
			line1: '12 Maple Street',
			line2: null,
			city: 'Springfield',
			region: null,
			postal_code: null,
			country: null
		},
		copied_at: '2026-11-28T10:00:00Z'
	},
	status: 'confirmed',
	source: 'Etsy',
	external_ref: '3412',
	currency: 'USD',
	subtotal: 30,
	discount: 0,
	shipping: 5,
	tax: 0,
	total: 35,
	amount_paid: 20,
	balance: 15,
	payments: [
		{ id: 'p1', amount: 20, method: 'Venmo', paid_on: '2026-12-02', note: null, created_at: '' }
	],
	due_date: '2026-12-20',
	delivery_method: 'ship',
	paid_at: null,
	shipped_at: null,
	carrier: null,
	tracking: null,
	notes: 'Just for me',
	invoice_note: null,
	created_at: '2026-12-01T12:00:00Z',
	updated_at: '2026-12-01T12:00:00Z',
	// Ordered before it came in, as an Etsy order can be.
	ordered_on: '2026-11-28',
	items: [
		{
			id: 'i1',
			description: 'Dragon',
			quantity: 2,
			unit_price: 15,
			filament_name: 'Elegoo PLA Red',
			prints: []
		}
	],
	events: []
} as unknown as Order;

const methods = [
	{
		id: 'm1',
		name: 'Card',
		details: null,
		surcharge_pct: 3,
		surcharge_flat: 0.3,
		recommended: false,
		on_invoices: true
	},
	{
		id: 'm2',
		name: 'Venmo',
		details: '@sams-prints',
		surcharge_pct: 0,
		surcharge_flat: 0,
		recommended: true,
		on_invoices: true
	},
	{
		id: 'm3',
		name: 'Barter',
		details: null,
		surcharge_pct: 0,
		surcharge_flat: 0,
		recommended: false,
		on_invoices: false
	}
] as unknown as PaymentMethod[];

describe('invoicePdf', () => {
	it('words its tax as the invoice page does', async () => {
		const doc = await invoicePdf({
			order: {
				...order,
				tax: 2.48,
				total: 37.48,
				balance: 17.48,
				tax_mode: 'rate',
				tax_details: {
					label: 'Sales tax',
					prices_include: false,
					round_each: false,
					parts: [{ name: 'Texas', rate: 8.25, taxable_amount: 30, tax_amount: 2.48 }],
					total_rate: 8.25,
					seller_tax_id: 'TX-1234567'
				}
			} as unknown as Order,
			brand: {},
			methods: [],
			tax: { enabled: true, country: 'US', tax_id_label: "Seller's permit", tax_id: 'TX-1234567' }
		});
		const raw = doc.output();
		expect(raw).toContain('Sales tax \\(8.25%\\)');
		expect(raw).toContain("Seller's permit: TX-1234567");
		expect(raw).not.toContain('(Tax)');
	});
	it('says when to pay by, not when the work is due', () => {
		const due = { ...order, invoice_number: 7, payment_due_on: '2026-12-30' };
		expect(invoiceDated(due)).toBe('Order #12 · Nov 28, 2026 · Pay by Dec 30, 2026');
		expect(invoiceDated({ ...due, balance: 0 })).toBe('Order #12 · Nov 28, 2026');
		expect(invoiceDated({ ...due, status: 'quote' })).toBe('Nov 28, 2026');
		const quote = { ...order, status: 'quote' as const, valid_until: '2026-12-31' };
		expect(invoiceDated(quote)).toBe('Nov 28, 2026 · Valid until Dec 31, 2026');
		expect(invoiceDated({ ...quote, status: 'confirmed' })).not.toContain('Valid');
	});
	it('asks for the deposit until it is paid', async () => {
		const quote = {
			...order,
			status: 'quote',
			payments: [],
			amount_paid: 0,
			balance: 35,
			deposit: { pct: 50, fixed: null, amount: 17.5, due: 17.5 }
		} as unknown as Order;
		const raw = (await invoicePdf({ order: quote, brand: {}, methods })).output();
		expect(raw).toContain('Deposit to start \\(50%\\)');
		expect(raw).toContain('$17.50');
		// What paying costs is on the deposit, which is what's asked for now.
		expect(raw).toContain('for $18.33 in all');
		const part = { pct: 50, fixed: null, amount: 17.5, due: 7.5 };
		expect(invoiceDeposit({ deposit: part })).toEqual({
			label: 'Left of the deposit',
			amount: 7.5
		});
		expect(invoiceDeposit({ deposit: { ...part, due: 0 } })).toBeNull();
	});
	it('says what is paid on a quote', async () => {
		const quote = { ...order, status: 'quote' } as Order;
		expect((await invoicePdf({ order: quote, brand: {}, methods: [] })).output()).toContain(
			'Balance due'
		);
	});
	it('names the file after the order', () => {
		expect(invoiceFileName(order)).toBe('Invoice 12.pdf');
		expect(invoiceFileName({ ...order, status: 'quote' })).toBe('Quote 12.pdf');
		expect(invoiceFileName({ ...order, invoice_number: 7 })).toBe('Invoice 7.pdf');
	});

	it('calls an invoice by its own number, and a quote by its order', () => {
		expect(invoiceNumber({ ...order, invoice_number: 7 })).toBe('7');
		expect(invoiceNumber(order)).toBe('#12');
		expect(invoiceNumber({ ...order, status: 'quote', invoice_number: null })).toBe('#12');
	});

	it('names its order beside an invoice number', async () => {
		const doc = await invoicePdf({
			order: { ...order, invoice_number: 7 } as Order,
			brand: {},
			methods: []
		});
		const raw = doc.output();
		expect(raw).toContain('Invoice 7');
		expect(raw).toContain('Order #12');
	});

	it('lists the ways to pay that go on invoices, recommended first', () => {
		expect(waysToPay(methods, order).map((m) => m.name)).toEqual(['Venmo', 'Card']);
	});

	const paypal = {
		...methods[0],
		name: 'PayPal',
		link: 'https://paypal.me/sams/{amount}{currency}'
	} as PaymentMethod;

	it('fills a payment link in with what is due, and any surcharge', () => {
		expect(payLink(paypal, 15, 'USD')).toBe('https://paypal.me/sams/15.75USD');
		const plain = { ...paypal, surcharge_pct: 0, surcharge_flat: 0 };
		expect(payLink(plain, 1500, 'JPY')).toBe('https://paypal.me/sams/1500JPY');
		expect(payLink(plain, 0, 'USD')).toBeNull();
		expect(payLink({ ...plain, link: null }, 15, 'USD')).toBeNull();
		expect(payLink({ ...plain, link: 'javascript:alert(1)' }, 15, 'USD')).toBeNull();
	});

	it('puts the link and its QR code on the PDF, while something is due', async () => {
		const raw = (await invoicePdf({ order, brand: {}, methods: [paypal] })).output();
		expect(raw).toContain('/URI (https://paypal.me/sams/15.75USD)');
		expect(raw).toContain('(paypal.me/sams/15.75USD)');
		const paid = { ...order, balance: 0 } as Order;
		expect(
			(await invoicePdf({ order: paid, brand: {}, methods: [paypal] })).output()
		).not.toContain('paypal.me');
	});

	it("leads with the order's own Stripe link while it can be paid", async () => {
		const url = 'https://buy.stripe.com/abc';
		const linked = (state: string, url: string | null) =>
			({
				...order,
				stripe_links: [
					{ id: 'l1', url, amount: 15, currency: 'USD', asks: 'balance', live: true, state }
				]
			}) as unknown as Order;
		const open = linked('open', url);
		expect(waysToPay([], open)[0]).toMatchObject({
			name: 'Pay online',
			details: '$15.00, through Stripe'
		});
		expect(emailPayLink(open, [{ ...paypal, recommended: true }])).toBe(url);
		const raw = (await invoicePdf({ order: open, brand: {}, methods: [] })).output();
		expect(raw).toContain(`/URI (${url})`);
		expect(waysToPay([], linked('closing', null))).toEqual([]);
	});

	it('gives an email the link of the first way to pay that has one', () => {
		const other = { ...paypal, recommended: true, link: 'https://pay.example.com/sam' };
		expect(emailPayLink(order, [paypal, other])).toBe('https://pay.example.com/sam');
		expect(emailPayLink(order, [{ ...other, on_invoices: false }])).toBe('');
		expect(emailPayLink({ ...order, status: 'cancelled' }, [paypal])).toBe('');
	});

	it('keeps to the characters the PDF fonts have', () => {
		expect(pdfText('−5 · Café ‘ok’ 漢')).toBe("-5 · Café 'ok' ?");
		expect(pdfText('Łukasz Dvořák, Kč')).toBe('Lukasz Dvorák, Kc');
	});

	it('makes a PDF with the items, payments, balance and ways to pay', async () => {
		const doc = await invoicePdf({
			order,
			brand: { business_name: "Sam's Prints", note: 'Thank you!' },
			methods
		});
		const raw = doc.output();
		expect(raw.startsWith('%PDF-')).toBe(true);
		for (const text of [
			'Invoice #12',
			"Sam's Prints",
			'BILL TO',
			'Pat Doe',
			'12 Maple Street',
			'pat@example.com',
			'Dragon',
			'Elegoo PLA Red',
			'Balance due',
			'Ways to pay',
			'Venmo \\(recommended\\)',
			'Thank you!',
			'Nov 28, 2026'
		])
			expect(raw).toContain(text);
		expect(raw).not.toContain('Just for me');
	});

	it('leads with a business, with who to deal with there', async () => {
		const business = {
			...order,
			customer_details: { ...order.customer_details, company: 'Maple & Co.' }
		};
		const raw = (await invoicePdf({ order: business, brand: {}, methods })).output();
		expect(raw).toContain('Maple & Co.');
		expect(raw).toContain('Pat Doe');
	});

	it('bills one address and ships to another', async () => {
		const billed = {
			...order,
			customer_details: {
				...order.customer_details,
				billing: {
					label: 'Office',
					recipient: 'Accounts',
					line1: '9 Dock Rd',
					line2: null,
					city: 'Springfield',
					region: null,
					postal_code: null,
					country: null,
					country_code: null
				}
			}
		};
		for (const brand of [{ business_name: "Sam's Prints" }, {}]) {
			const raw = (await invoicePdf({ order: billed, brand, methods })).output();
			for (const text of ['SHIP TO', 'Accounts', '9 Dock Rd', '12 Maple Street'])
				expect(raw).toContain(text);
		}
	});

	it('gives the tracking number only for an order that ships', async () => {
		const tracked = { ...order, carrier: 'UPS', tracking: '1Z999' };
		const shipped = (await invoicePdf({ order: tracked, brand: {}, methods })).output();
		expect(shipped).toContain('tracking number 1Z999');
		const dropped = (
			await invoicePdf({
				order: { ...tracked, delivery_method: 'delivery' },
				brand: {},
				methods
			})
		).output();
		expect(dropped).not.toContain('1Z999');
	});
});

describe('pdfMoney', () => {
	it('keeps a symbol the PDF fonts have', () => {
		expect(pdfMoney(12, 'USD')).toContain('$');
		expect(pdfMoney(12, 'EUR')).toContain('€');
	});

	it('names the currency where its symbol is missing', () => {
		for (const c of ['INR', 'KRW', 'ILS', 'PHP', 'TRY', 'UAH', 'PLN', 'CZK']) {
			const shown = pdfMoney(1200, c);
			expect(shown, c).not.toContain('?');
			expect(shown, c).toContain(c);
		}
	});
});

describe('what the invoice page and the PDF share', () => {
	it('has a business header with any of logo, name or details', () => {
		expect(invoiceBranded({})).toBe(false);
		expect(invoiceBranded({ business_name: "Sam's Prints" })).toBe(true);
	});
	it("ends with the order's own note, else the usual one", () => {
		expect(invoiceClosing({ invoice_note: 'Thanks, Pat!' }, { note: 'Thank you' })).toBe(
			'Thanks, Pat!'
		);
		expect(invoiceClosing({ invoice_note: null }, { note: 'Thank you' })).toBe('Thank you');
		expect(invoiceClosing({ invoice_note: null }, {})).toBe('');
	});
});
