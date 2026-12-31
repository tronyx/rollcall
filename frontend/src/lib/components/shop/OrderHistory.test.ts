// @vitest-environment jsdom
// The order page's History card: every change to the order and its
// payments, newest first, with who made it; and for an order from before
// Rollcall kept that, the statuses it had.
import { render, screen, waitFor, within } from '@testing-library/svelte';
import { describe, expect, it } from 'vitest';
import type { Order } from '#lib/api/types.ts';
import { fakeServer } from '#lib/testing/server.ts';
import OrderHistory from './OrderHistory.svelte';

function order(events: { status: string; note: string | null; created_at: string }[]): Order {
	return { id: 'o1', version: 3, currency: 'USD', events } as unknown as Order;
}

describe('the History card', () => {
	it('lists each change, newest first, with who made it', async () => {
		const asked = fakeServer(({ path }) =>
			path === '/orders/o1/history'
				? [
						{
							at: '2026-12-21T10:00:00Z',
							actor_id: null,
							actor_name: null,
							via: 'Etsy',
							entity: 'order',
							entity_id: 'o1',
							action: 'status',
							changes: { status: ['confirmed', 'shipped'], note: [null, 'On Etsy'] }
						},
						{
							at: '2026-12-20T10:00:00Z',
							actor_id: 'u1',
							actor_name: 'sam',
							via: null,
							entity: 'payment',
							entity_id: 'p1',
							action: 'created',
							changes: { amount: [null, 5], method: [null, 'Cash'], paid_on: [null, '2026-12-20'] }
						}
					]
				: []
		);
		render(OrderHistory, {
			order: order([{ status: 'quote', note: null, created_at: '2026-12-01T10:00:00Z' }])
		});
		const card = await screen.findByRole('region', { name: 'History' });
		// The quote from before the history began, too.
		await waitFor(() => expect(within(card).getAllByRole('listitem')).toHaveLength(3));
		const items = within(card).getAllByRole('listitem');
		expect(items[2].textContent).toContain('Quote');
		expect(items[0].textContent).toContain('Status');
		expect(items[0].textContent).toContain('Etsy');
		expect(items[0].textContent).toContain('Confirmed → Shipped');
		expect(items[0].textContent).toContain('On Etsy');
		expect(items[1].textContent).toContain('sam');
		expect(items[1].textContent).toContain('$5.00 by Cash');
		expect(asked.some((a) => a.path === '/orders/o1/history')).toBe(true);
	});

	it('shows the statuses of an order from before its history was kept', async () => {
		fakeServer(() => []);
		render(OrderHistory, {
			order: order([
				{ status: 'quote', note: null, created_at: '2026-12-01T10:00:00Z' },
				{ status: 'confirmed', note: 'Agreed', created_at: '2026-12-02T10:00:00Z' }
			])
		});
		const card = await screen.findByRole('region', { name: 'History' });
		const items = within(card).getAllByRole('listitem');
		expect(items).toHaveLength(2);
		expect(items[0].textContent).toContain('Confirmed');
		expect(items[0].textContent).toContain('Agreed');
		expect(items[1].textContent).toContain('Quote');
	});
});
