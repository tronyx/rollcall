// @vitest-environment jsdom
// The invoice page: Download PDF saves the file and keeps a copy on the
// order, so what the customer was given can be found again.
import { render, screen, waitFor, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';
import { fakeServer } from '#lib/testing/server.ts';
import Page from './+page@.svelte';

vi.mock('$app/paths', () => ({ resolve: (p: string) => p, asset: (p: string) => p }));
vi.mock('$app/state', () => ({ page: { params: { id: 'o1' } } }));
const saved = vi.hoisted(() => ({ names: [] as string[] }));
vi.mock('#lib/util/invoicePdf.ts', async (original) => ({
	...(await original<typeof import('#lib/util/invoicePdf.ts')>()),
	invoicePdf: async () => ({ save: (name: string) => saved.names.push(name) }),
	pdfBase64: () => 'JVBERi0xLjQKJSVFT0YK'
}));

const order = {
	id: 'o1',
	number: 12,
	status: 'confirmed',
	currency: 'USD',
	items: [],
	payments: [],
	events: [],
	subtotal: 0,
	discount: 0,
	shipping: 0,
	tax: 0,
	total: 0,
	amount_paid: 0,
	balance: 0,
	address: null,
	customer_details: { name: 'Ada', email: null, phone: null, address: null, copied_at: null },
	ordered_on: '2026-12-01',
	due_date: null
};

describe('the invoice page', () => {
	it('says the VAT inside its prices, and never adds it again', async () => {
		fakeServer(({ path }) => {
			if (path === '/orders/o1')
				return {
					status: 200,
					body: {
						...order,
						items: [
							{ id: 'i1', description: 'Vase', quantity: 1, unit_price: 36.35, taxable: true },
							{ id: 'i2', description: 'Gift card', quantity: 1, unit_price: 10, taxable: false }
						],
						currency: 'GBP',
						subtotal: 46.35,
						total: 46.35,
						balance: 46.35,
						tax: 0,
						tax_included: 6.06,
						before_tax: 40.29,
						tax_mode: 'rate',
						updated_at: '2026-12-27T10:00:00Z',
						tax_details: {
							label: 'VAT',
							prices_include: true,
							round_each: false,
							parts: [{ name: 'VAT', rate: 20, taxable_amount: 36.35, tax_amount: 6.06 }],
							total_rate: 20,
							seller_tax_id: 'GB123456789'
						}
					}
				};
			if (path === '/orders/tax')
				return { enabled: true, country: 'GB', tax_id_label: 'VAT number', tax_id: 'GB123456789' };
			if (path === '/payment-methods') return [];
			return {};
		});
		render(Page);
		expect(await screen.findByText('Includes VAT (20%)')).toBeTruthy();
		expect(screen.getByText('£6.06')).toBeTruthy();
		expect(screen.getByText('Total before VAT')).toBeTruthy();
		expect(await screen.findByText('VAT number: GB123456789')).toBeTruthy();
		// The gift card is left out of the VAT.
		const card = screen.getByText('Gift card').closest('td')!;
		expect(within(card).getByText('No tax')).toBeTruthy();
		expect(screen.queryByText(/^Tax$/)).toBeNull();
	});
	it('bills one address and ships to another', async () => {
		const line = (line1: string, recipient: string | null = null) => ({
			label: 'x',
			recipient,
			line1,
			line2: null,
			city: 'Springfield',
			region: null,
			postal_code: null,
			country: null,
			country_code: null
		});
		fakeServer(({ path }) => {
			if (path === '/orders/o1')
				return {
					status: 200,
					body: {
						...order,
						delivery_method: 'ship',
						customer_details: {
							...order.customer_details,
							name: 'Maple & Co.',
							address: line('4 High St'),
							billing: line('9 Dock Rd', 'Accounts')
						}
					}
				};
			if (path === '/payment-methods') return [];
			return {};
		});
		render(Page);
		const bill = (await screen.findByText('9 Dock Rd')).parentElement!;
		expect(within(bill).getByText('Accounts')).toBeTruthy();
		const ship = screen.getByText('Ship to').parentElement!;
		expect(within(ship).getByText('4 High St')).toBeTruthy();
		expect(within(bill).queryByText('4 High St')).toBeNull();
	});

	it('shows a payment link with its QR code', async () => {
		fakeServer(({ path }) => {
			if (path === '/orders/o1') return { status: 200, body: { ...order, total: 15, balance: 15 } };
			if (path === '/payment-methods')
				return [
					{
						id: 'm1',
						name: 'PayPal',
						on_invoices: true,
						surcharge_pct: 0,
						surcharge_flat: 0,
						link: 'https://paypal.me/sams/{amount}{currency}'
					}
				];
			return {};
		});
		render(Page);
		const link = await screen.findByRole('link', { name: 'paypal.me/sams/15.00USD' });
		expect(link.getAttribute('href')).toBe('https://paypal.me/sams/15.00USD');
		expect(screen.getByRole('img', { name: 'QR code to pay with PayPal' })).toBeTruthy();
	});

	it('keeps a copy of the PDF it downloads', async () => {
		const asked = fakeServer(({ method, path }) => {
			if (method === 'POST' && path === '/orders/o1/documents') return { status: 201, body: {} };
			if (path === '/orders/o1') return { status: 200, body: order };
			if (path === '/payment-methods') return [];
			return {};
		});
		render(Page);
		const user = userEvent.setup();
		await user.click(await screen.findByRole('button', { name: 'Download PDF' }));
		await waitFor(() =>
			expect(asked.some((a) => a.method === 'POST' && a.path === '/orders/o1/documents')).toBe(true)
		);
		expect(saved.names).toEqual(['Invoice 12.pdf']);
		expect(asked.find((a) => a.path === '/orders/o1/documents')?.body).toEqual({
			pdf: 'JVBERi0xLjQKJSVFT0YK'
		});
	});
});
