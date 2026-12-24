// @vitest-environment jsdom
import { render, screen } from '@testing-library/svelte';
import { flushSync } from 'svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { prefs } from '#lib/state/prefs.svelte.ts';

const api = vi.hoisted(() => ({
	queue: vi.fn(async () => []),
	models: vi.fn(async () => []),
	printers: vi.fn(async () => []),
	orders: vi.fn(async () => [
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
});
