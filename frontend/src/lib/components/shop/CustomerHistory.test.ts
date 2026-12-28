// @vitest-environment jsdom
// A customer's history: what happened to their orders and to them, newest
// first, each order named.
import { render, screen, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { fakeServer } from '#lib/testing/server.ts';
import CustomerHistory from './CustomerHistory.svelte';

function entry(over: Record<string, unknown>) {
	return {
		at: '2026-12-20T10:00:00Z',
		actor_id: 'u1',
		actor_name: 'sam',
		via: null,
		entity: 'order',
		entity_id: 'o1',
		order_id: 'o1',
		action: 'created',
		changes: {},
		...over
	};
}

const orders = [{ id: 'o1', number: 12, currency: 'USD' }] as never;

describe("a customer's history", () => {
	afterEach(() => vi.unstubAllGlobals());

	it('names each order, and says what was merged in', async () => {
		fakeServer(() => [
			entry({
				entity: 'customer',
				entity_id: 'c1',
				order_id: null,
				action: 'merged',
				changes: { from: 'Samuel Lee', orders: 2 }
			}),
			entry({ action: 'status', changes: { status: ['quote', 'confirmed'] } }),
			entry({ order_id: 'o9', entity_id: 'o9' })
		]);
		render(CustomerHistory, { customerId: 'c1', orders });
		const card = await screen.findByRole('region', { name: 'History' });
		const items = within(card).getAllByRole('listitem');
		expect(items[0].textContent).toContain('Merged in Samuel Lee');
		expect(items[0].textContent).toContain('2 orders moved here');
		expect(items[1].textContent).toContain('#12');
		expect(items[1].textContent).toContain('Confirmed');
		// One no longer here is still named as an order.
		expect(items[2].textContent).toContain('An order');
	});

	it('shows the latest ten, then the rest on asking', async () => {
		fakeServer(() => Array.from({ length: 14 }, () => entry({})));
		render(CustomerHistory, { customerId: 'c1', orders });
		const user = userEvent.setup();
		const card = await screen.findByRole('region', { name: 'History' });
		expect(within(card).getAllByRole('listitem')).toHaveLength(10);
		await user.click(within(card).getByRole('button', { name: 'Show all 14' }));
		expect(within(card).getAllByRole('listitem')).toHaveLength(14);
	});
});
