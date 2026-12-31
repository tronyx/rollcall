// @vitest-environment jsdom
// The order page's Credit notes card: what came back, each with its note,
// and a form to take more back.
import { render, screen, waitFor, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';
import type { Credit, Order } from '#lib/api/types.ts';
import { fakeServer } from '#lib/testing/server.ts';
import OrderCredits from './OrderCredits.svelte';

vi.mock('$app/paths', () => ({
	resolve: (p: string, v: Record<string, string> = {}) =>
		p.replace(/\[(\w+)\]/g, (_, k: string) => v[k] ?? k),
	asset: (p: string) => p
}));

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

function order(o: Partial<Order> = {}): Order {
	return {
		id: 'o1',
		number: 12,
		status: 'confirmed',
		currency: 'USD',
		shipping: 8.5,
		tax: 5.32,
		tax_mode: 'rate',
		total: 69.77,
		amount_paid: 69.77,
		balance: 0,
		net_total: 69.77,
		credited: 0,
		payments: [],
		credits: [],
		items: [
			{ id: 'i1', description: 'Dragon', quantity: 2, unit_price: 18 },
			{ id: 'i2', description: 'Dragon egg', quantity: 1, unit_price: 24.95 }
		],
		...o
	} as unknown as Order;
}

const props = (o: Order, onchanged = (_: Order) => {}) => ({
	order: o,
	methods: [],
	write: true,
	onchanged
});

describe('the Credit notes card', () => {
	it('lists each credit note, linked to its page', () => {
		render(OrderCredits, props(order({ credits: [cn1], credited: 17.9, net_total: 51.87 })));
		const card = screen.getByRole('region', { name: 'Credit notes' });
		const item = within(card).getAllByRole('listitem')[0];
		expect(item.textContent).toContain('CN-1');
		expect(item.textContent).toContain('−$17.90');
		expect(item.textContent).toContain('Broke in the post');
		expect(within(item).getByRole('link').getAttribute('href')).toBe('/shop/orders/o1/credits/c1');
	});

	it('takes items and the shipping back, and refunds them', async () => {
		const asked = fakeServer(() => ({ status: 200, body: order({ credits: [cn1] }) }));
		let got: Order | null = null;
		render(
			OrderCredits,
			props(order({ credits: [cn1] }), (o) => (got = o))
		);
		const user = userEvent.setup();
		await user.click(screen.getByRole('button', { name: '+ Take back' }));
		// One dragon is left of the two.
		const dragon = screen.getByLabelText(/Dragon, 1 left/) as HTMLInputElement;
		expect(dragon.max).toBe('1');
		await user.clear(dragon);
		await user.type(dragon, '1');
		await user.click(screen.getByLabelText(/Shipping/));
		await user.type(screen.getByLabelText('Reason'), 'Lost');
		expect((screen.getByLabelText(/Refund the money/) as HTMLInputElement).checked).toBe(true);
		await user.click(screen.getByRole('button', { name: 'Add credit note' }));
		await waitFor(() => expect(asked.length).toBe(1));
		await waitFor(() => expect(got).not.toBeNull());
		expect(asked[0].path).toBe('/orders/o1/credits');
		expect(asked[0].body).toMatchObject({
			items: [{ item_id: 'i1', quantity: 1 }],
			shipping: true,
			reason: 'Lost',
			refund: true
		});
	});

	it('takes an amount back, with the tax in it said by hand on a typed tax', async () => {
		const asked = fakeServer(() => ({ status: 200, body: order() }));
		render(OrderCredits, props(order({ tax_mode: 'manual', amount_paid: 0 })));
		const user = userEvent.setup();
		await user.click(screen.getByRole('button', { name: '+ Take back' }));
		await user.selectOptions(screen.getByLabelText('What comes back'), 'amount');
		await user.type(screen.getByLabelText(/Amount/), '10');
		await user.type(screen.getByLabelText(/Of which tax/), '0.5');
		// Nothing was paid, so nothing is refunded.
		expect((screen.getByLabelText(/Refund the money/) as HTMLInputElement).checked).toBe(false);
		await user.click(screen.getByRole('button', { name: 'Add credit note' }));
		await waitFor(() => expect(asked.length).toBe(1));
		expect(asked[0].body).toMatchObject({ amount: 10, tax: 0.5, refund: false });
		expect(asked[0].body).not.toHaveProperty('items');
	});

	it('takes tax alone back', async () => {
		const asked = fakeServer(() => ({ status: 200, body: order() }));
		render(OrderCredits, props(order()));
		const user = userEvent.setup();
		await user.click(screen.getByRole('button', { name: '+ Take back' }));
		await user.selectOptions(screen.getByLabelText('What comes back'), 'tax');
		expect(screen.queryByLabelText(/Of which tax/)).toBeNull();
		await user.type(screen.getByLabelText(/Tax back/), '5.32');
		await user.click(screen.getByRole('button', { name: 'Add credit note' }));
		await waitFor(() => expect(asked.length).toBe(1));
		expect(asked[0].body).toMatchObject({ tax_only: 5.32 });
	});

	it('says what the server refused', async () => {
		fakeServer(() => ({
			status: 400,
			body: { error: { code: 'bad_request', message: 'Say how many come back.' } }
		}));
		render(OrderCredits, props(order()));
		const user = userEvent.setup();
		await user.click(screen.getByRole('button', { name: '+ Take back' }));
		await user.click(screen.getByRole('button', { name: 'Add credit note' }));
		expect((await screen.findByRole('alert')).textContent).toContain('Say how many come back.');
	});

	it('is not there for a quote, or for a reader with no credits', () => {
		const { container } = render(OrderCredits, props(order({ status: 'quote' })));
		expect(container.textContent?.trim()).toBe('');
		const r = render(OrderCredits, { ...props(order()), write: false });
		expect(r.container.textContent?.trim()).toBe('');
	});
});
