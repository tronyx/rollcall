// @vitest-environment jsdom
import { fireEvent, render, screen } from '@testing-library/svelte';
import { flushSync } from 'svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { prefs } from '#lib/state/prefs.svelte.ts';

const api = vi.hoisted(() => ({
	queue: vi.fn(async () => []),
	models: vi.fn(async () => []),
	printers: vi.fn(async () => []),
	addToQueue: vi.fn(async () => ({})),
	orders: vi.fn(async (): Promise<unknown[]> => [
		{
			id: 'o7',
			number: 7,
			customer_name: 'Riverside Game Shop',
			items: [
				{
					id: 'i1',
					description: 'Dice tower',
					model_id: 'm1',
					model_name: 'Dice Tower',
					quantity: 3,
					printed: 0
				}
			]
		}
	])
}));
vi.mock('#lib/api/client.ts', async (original) => ({
	...(await original<typeof import('#lib/api/client.ts')>()),
	api
}));

const { default: Queue } = await import('./+page.svelte');

afterEach(() => {
	prefs.orders = false;
	prefs.ordersKnown = false;
});

describe('the print queue page', () => {
	it('lists order items to queue once it learns the Shop is on, after it opened', async () => {
		// Opened straight from its address: the Shop setting isn't known yet.
		render(Queue);
		expect(api.orders).not.toHaveBeenCalled();

		prefs.orders = true;
		prefs.ordersKnown = true;
		flushSync();
		expect(await screen.findByText('For your orders')).toBeTruthy();
		expect(screen.getByRole('button', { name: 'Queue 3' })).toBeTruthy();
		expect(api.orders).toHaveBeenCalledWith({
			status: 'confirmed,printing,assembling,ready,pickup,delivery'
		});
	});

	it('queues two orders of a model as one entry for both', async () => {
		const item = (id: string, quantity: number) => ({
			id,
			description: 'Clip',
			model_id: 'm2',
			model_name: 'Clip',
			quantity,
			printed: 0
		});
		api.orders.mockResolvedValueOnce([
			{ id: 'o8', number: 8, customer_name: null, items: [item('i8', 20)] },
			{ id: 'o9', number: 9, customer_name: 'Ada', items: [item('i9', 8)] }
		]);
		prefs.orders = true;
		prefs.ordersKnown = true;
		render(Queue);
		await fireEvent.click(await screen.findByRole('button', { name: 'Queue all 28 together' }));
		expect(api.addToQueue).toHaveBeenCalledWith({
			model_id: 'm2',
			for_items: [
				{ order_item_id: 'i8', pieces: 20 },
				{ order_item_id: 'i9', pieces: 8 }
			]
		});
	});

	it('queues an item of two plates as an entry for each', async () => {
		api.orders.mockResolvedValueOnce([
			{
				id: 'o8',
				number: 8,
				customer_name: null,
				items: [
					{
						id: 'i8',
						description: 'Castle',
						model_id: 'm2',
						model_name: 'Castle',
						quantity: 2,
						printed: 0,
						plates: 2
					}
				]
			}
		]);
		api.addToQueue.mockClear();
		prefs.orders = true;
		prefs.ordersKnown = true;
		render(Queue);
		await fireEvent.click(await screen.findByRole('button', { name: 'Queue 2' }));
		for (const plate of [1, 2])
			await vi.waitFor(() =>
				expect(api.addToQueue).toHaveBeenCalledWith({
					model_id: 'm2',
					plate,
					pieces_each: 1,
					for_items: [{ order_item_id: 'i8', pieces: 2 }]
				})
			);
		expect(api.addToQueue).toHaveBeenCalledTimes(2);
	});

	it('says which orders an entry prints for, and its pieces a copy', async () => {
		api.queue.mockResolvedValueOnce([
			{
				id: 'q1',
				model_id: 'm2',
				model_name: 'Clip',
				thumbnail_url: null,
				plate: null,
				copies: 2,
				done: 0,
				done_by_hand: 0,
				printer_id: null,
				printer_name: null,
				position: 0,
				note: null,
				created_at: '2026-12-29T00:00:00Z',
				seconds_each: null,
				needs: [],
				covered: null,
				pieces_each: 14,
				for_items: [
					{
						order_item_id: 'i9',
						order_id: 'o9',
						number: 9,
						customer_name: 'Ada',
						description: 'Clip',
						due_date: null,
						pieces: 8
					}
				]
			}
		] as never);
		render(Queue);
		expect(await screen.findByText(/14 pieces a copy/)).toBeTruthy();
		expect(screen.getByRole('link', { name: '#9' }).getAttribute('href')).toContain(
			'/shop/orders/o9'
		);
		expect(screen.getByText(/· Ada \(8\)/)).toBeTruthy();
	});
});
