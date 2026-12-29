// @vitest-environment jsdom
// Packing slips for one order or several, a page each, with no prices.
import { render, screen, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';
import { fakeServer } from '#lib/testing/server.ts';
import Page from './+page@.svelte';

vi.mock('$app/paths', () => ({ resolve: (p: string) => p, asset: (p: string) => p }));
const state = vi.hoisted(() => ({
	url: new URL('http://rollcall.test/shop/orders/slips?ids=o1,o2')
}));
vi.mock('$app/state', () => ({ page: state }));
const saved = vi.hoisted(() => ({ names: [] as string[], orders: 0 }));
vi.mock('#lib/util/slipPdf.ts', async (original) => ({
	...(await original<typeof import('#lib/util/slipPdf.ts')>()),
	slipsPdf: async ({ orders }: { orders: unknown[] }) => {
		saved.orders = orders.length;
		return { save: (name: string) => saved.names.push(name) };
	}
}));

const order = (id: string, number: number, name: string) => ({
	id,
	number,
	status: 'ready',
	currency: 'USD',
	delivery_method: 'ship',
	ordered_on: '2026-12-20',
	source: null,
	external_ref: null,
	invoice_note: null,
	customer_details: {
		name,
		company: null,
		address: {
			recipient: null,
			line1: `${number} Elm Road`,
			line2: null,
			city: 'Austin',
			region: 'TX',
			postal_code: null,
			country: null
		}
	},
	items: [{ id: `${id}-i`, description: 'Dragon', quantity: 2, unit_price: 40 }]
});

describe('the packing slips page', () => {
	it('shows a slip for each order asked for, without prices, and saves them as one PDF', async () => {
		fakeServer(({ path }) => {
			if (path === '/orders/o1') return { status: 200, body: order('o1', 7, 'Ada Lane') };
			if (path === '/orders/o2') return { status: 200, body: order('o2', 8, 'Bo Ray') };
			if (path === '/orders/invoice') return { note: 'Thank you!' };
			return {};
		});
		render(Page);
		const slips = await screen.findAllByRole('article');
		expect(slips).toHaveLength(2);
		expect(within(slips[0]).getByText('Ada Lane')).toBeTruthy();
		expect(within(slips[1]).getByText('8 Elm Road')).toBeTruthy();
		expect(within(slips[0]).getAllByText('Thank you!')).toHaveLength(1);
		expect(screen.queryByText(/\$40/)).toBeNull();
		await userEvent.setup().click(screen.getByRole('button', { name: 'Download PDF' }));
		expect(saved.orders).toBe(2);
		expect(saved.names).toEqual(['packing-slips.pdf']);
	});
});
