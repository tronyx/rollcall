// @vitest-environment jsdom
// The Orders list can show one customer's orders, by their id: two people
// with the same name stay apart, and a chip says whose orders these are.
import { render, screen, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { Order } from '#lib/api/types.ts';
import { session } from '#lib/state/session.svelte.ts';
import { fakeServer } from '#lib/testing/server.ts';
import Page from './+page.svelte';

vi.mock('$app/paths', () => ({ resolve: (p: string) => p, asset: (p: string) => p }));

let n = 0;
function order(customer_id: string | null, customer_name: string | null, item: string): Order {
	n += 1;
	return {
		id: `o${n}`,
		number: n,
		customer_id,
		customer_name,
		address_id: null,
		address: null,
		status: 'completed',
		source: null,
		external_ref: null,
		currency: 'USD',
		tax: 0,
		discount: 0,
		shipping: 0,
		due_date: null,
		delivery_method: 'ship',
		paid_at: null,
		shipped_at: null,
		carrier: null,
		tracking: null,
		notes: null,
		created_at: '2026-12-01T12:00:00Z',
		updated_at: '2026-12-01T12:00:00Z',
		ordered_on: '2026-12-01',
		pieces: 1,
		printed: 1,
		grams: 0,
		cost: null,
		profit: null,
		events: [],
		items: [{ description: item, quantity: 1, unit_price: 10 }],
		subtotal: 10,
		total: 10,
		payments: [],
		amount_paid: 10,
		balance: 0
	} as unknown as Order;
}

describe('orders of one customer', () => {
	afterEach(() => {
		session.user = null;
		vi.unstubAllGlobals();
		history.replaceState(null, '', '/');
	});

	function open(search: string) {
		session.user = { id: 'u1', username: 'me', role: 'admin' } as never;
		history.replaceState(null, '', `/shop/orders${search}`);
		fakeServer(({ path }) =>
			path === '/orders'
				? [
						order('c1', 'Sam Lee', 'Dragon'),
						order('c2', 'Sam Lee', 'Lamp'),
						order(null, null, 'Sam Lee keychain')
					]
				: []
		);
		render(Page);
	}

	it('shows only that customer, even beside someone of the same name', async () => {
		open('?view=all&customer_id=c1');
		expect(await screen.findByText('Dragon')).toBeTruthy();
		expect(screen.queryByText('Lamp')).toBeNull();
		expect(screen.queryByText('Sam Lee keychain')).toBeNull();
		const chip = screen.getByRole('group', { name: 'Filter' });
		expect(within(chip).getByText('Customer: Sam Lee')).toBeTruthy();
	});

	it('clears the customer with the chip, and from the address', async () => {
		open('?view=all&customer_id=c1');
		await screen.findByText('Dragon');
		await userEvent.setup().click(screen.getByRole('button', { name: 'Show every customer' }));
		expect(await screen.findByText('Lamp')).toBeTruthy();
		expect(screen.getByText('Sam Lee keychain')).toBeTruthy();
		expect(new URL(location.href).searchParams.get('customer_id')).toBeNull();
	});
});
