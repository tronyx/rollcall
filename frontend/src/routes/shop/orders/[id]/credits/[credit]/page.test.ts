// @vitest-environment jsdom
// A credit note's page: what came back, its tax and the refund, to print
// or download as a PDF.
import { render, screen, waitFor } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';
import { fakeServer } from '#lib/testing/server.ts';
import Page from './+page@.svelte';

vi.mock('$app/paths', () => ({ resolve: (p: string) => p, asset: (p: string) => p }));
const params = vi.hoisted(() => ({ id: 'o1', credit: 'c1' }));
vi.mock('$app/state', () => ({ page: { params } }));
const saved = vi.hoisted(() => ({ names: [] as string[] }));
vi.mock('#lib/util/creditNotePdf.ts', () => ({
	creditNotePdf: async () => ({ save: (name: string) => saved.names.push(name) })
}));

const order = {
	id: 'o1',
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
	customer_details: { name: 'Pat Doe', email: null, phone: null, address: null },
	items: [{ id: 'i1', description: 'Dragon', quantity: 2, unit_price: 18 }],
	payments: [{ id: 'p2', kind: 'refund', amount: 17.9, paid_on: '2026-12-28', method: 'Card' }],
	credits: [
		{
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
		}
	]
};

function serve() {
	fakeServer(({ path }) =>
		path === '/orders/o1' ? { status: 200, body: order } : { status: 200, body: {} }
	);
}

describe('the credit note page', () => {
	it('says what came back, its tax and the refund, naming the invoice', async () => {
		serve();
		render(Page);
		expect(
			(await screen.findByRole('heading', { name: 'Credit note CN-1' })).textContent
		).toBeTruthy();
		const text = document.body.textContent ?? '';
		expect(text).toContain('For invoice 7 · Order #12');
		expect(text).toContain('Dragon');
		expect(text).toContain('$16.53');
		expect(text).toContain('Sales tax (8.25%)');
		expect(text).toContain('$17.90');
		expect(text).toContain('Refunded');
		expect(text).toContain('Broke in the post');
		expect(text).toContain('Pat Doe');
	});

	it('downloads it as a PDF named after it', async () => {
		serve();
		render(Page);
		const user = userEvent.setup();
		await user.click(await screen.findByRole('button', { name: 'Download PDF' }));
		await waitFor(() => expect(saved.names).toEqual(['Credit note CN-1.pdf']));
	});

	it("says so when there's no such credit note", async () => {
		params.credit = 'nope';
		serve();
		render(Page);
		expect((await screen.findByRole('alert')).textContent).toContain('No such credit note');
		params.credit = 'c1';
	});
});
