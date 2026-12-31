// @vitest-environment jsdom
import { fireEvent, render, screen } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { Order } from '#lib/api/types.ts';
import { fakeServer } from '#lib/testing/server.ts';
import PirateShip from './PirateShip.svelte';

const order = (n: number, over: object = {}, country_code: string | null = 'US') =>
	({
		id: `o${n}`,
		number: n,
		customer_name: `Customer ${n}`,
		package_id: null,
		weight_oz: null,
		items: [{ product_option_id: 'x1', quantity: 2 }],
		customer_details: { address: { line1: '1 Elm', country_code } },
		...over
	}) as unknown as Order;

const box = { id: 'p1', name: 'Box', length_in: 8, width_in: 6, height_in: 4, weight_oz: 3 };
const vase = { id: 'v', weight_oz: 5, options: [{ id: 'x1' }] };

function serve() {
	return fakeServer((asked) => {
		if (asked.path.startsWith('/packages')) return [box];
		if (asked.path.startsWith('/products')) return [vase];
		return undefined;
	});
}

async function openUp() {
	const d = screen.getByText('Buy labels at Pirate Ship').closest('details')!;
	d.open = true;
	await fireEvent(d, new Event('toggle'));
}

afterEach(() => {
	vi.unstubAllGlobals();
	vi.restoreAllMocks();
});

describe('a file for Pirate Ship', () => {
	it('works out the weights, saves what each is sent in, then downloads', async () => {
		const asked = serve();
		const click = vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(() => {});
		render(PirateShip, { orders: [order(7), order(8, { weight_oz: 40 })] });
		expect(asked).toHaveLength(0);
		await openUp();
		const seven = (await screen.findByLabelText('Weight for #7 (oz)')) as HTMLInputElement;
		expect(seven.value).toBe('10');
		const user = userEvent.setup();
		await user.selectOptions(screen.getByLabelText('Package, for all'), 'p1');
		// The package counts too; a weight saved before stays.
		expect(seven.value).toBe('13');
		const eight = screen.getByLabelText('Weight for #8 (oz)') as HTMLInputElement;
		expect(eight.value).toBe('40');
		await user.clear(eight);
		await user.type(eight, '41.5');
		await user.click(screen.getByRole('button', { name: 'Download the file (2)' }));
		expect(await screen.findByText(/the file is downloading/)).toBeTruthy();
		expect(asked.at(-1)!.body).toEqual({
			parcels: [
				{ order_id: 'o7', package_id: 'p1', weight_oz: 13 },
				{ order_id: 'o8', package_id: 'p1', weight_oz: 41.5 }
			]
		});
		const link = click.mock.contexts[0] as HTMLAnchorElement;
		expect(link.href).toContain('/api/orders/pirate-ship.csv?ids=o7,o8');
	});

	it('leaves out an order with no address, and points out one going abroad', async () => {
		serve();
		render(PirateShip, {
			orders: [order(7, {}, 'GB'), order(8, { customer_details: { address: null } })]
		});
		await openUp();
		expect(await screen.findByText(/Left out, with no address: #8/)).toBeTruthy();
		expect(screen.getByText(/Going abroad.*#7/)).toBeTruthy();
		expect(screen.getByRole('button', { name: 'Download the file (1)' })).toBeTruthy();
	});
});
