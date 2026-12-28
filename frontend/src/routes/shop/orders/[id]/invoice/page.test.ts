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
