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

describe('the work board', () => {
	afterEach(() => {
		session.user = null;
		vi.unstubAllGlobals();
		history.replaceState(null, '', '/');
	});

	/** An order at a stage, due on a day, with an item of a model to print. */
	function at(status: Order['status'], due: string | null, extra: Partial<Order> = {}): Order {
		const o = order('c1', 'Sam Lee', 'Dragon');
		return {
			...o,
			status,
			due_date: due,
			printed: 0,
			pieces: 3,
			items: [
				{
					id: `${o.id}-i`,
					description: 'Dragon',
					quantity: 3,
					printed: 0,
					model_id: 'm1',
					model_name: 'Dragon',
					unit_price: 10
				}
			],
			...extra
		} as unknown as Order;
	}

	function open(search: string, orders: Order[]) {
		session.user = { id: 'u1', username: 'me', role: 'admin' } as never;
		history.replaceState(null, '', `/shop/orders${search}`);
		const asked = fakeServer(({ method, path }) => {
			if (method !== 'GET') return {};
			if (path === '/orders') return orders;
			return [];
		});
		render(Page);
		return asked;
	}

	it('opens on To print, due first, and keeps the tab and sort in the address', async () => {
		const late = at('confirmed', '2026-12-02');
		const later = at('confirmed', '2026-12-28');
		const none = at('confirmed', null);
		open('?view=open', [none, later, late, at('printing', null)]);
		await screen.findAllByText(/Dragon/);
		expect(screen.getByRole('button', { name: /^To print/ }).getAttribute('aria-pressed')).toBe(
			'true'
		);
		const numbers = () => screen.getAllByTestId('order-number').map((e) => e.textContent?.trim());
		expect(numbers()).toEqual([`#${late.number}`, `#${later.number}`, `#${none.number}`]);
		const user = userEvent.setup();
		await user.selectOptions(screen.getByRole('combobox', { name: 'Sort' }), 'number');
		expect(numbers()).toEqual([`#${none.number}`, `#${later.number}`, `#${late.number}`]);
		await user.click(screen.getByRole('button', { name: /^Printing/ }));
		const url = new URL(location.href);
		expect(url.searchParams.get('view')).toBe('printing');
		expect(url.searchParams.get('sort')).toBe('number');
	});

	it('moves a row on, queues what it needs, and sends shipping to the order', async () => {
		const o = at('confirmed', null);
		const ready = at('ready', null);
		const asked = open('?view=all', [o, ready]);
		const user = userEvent.setup();
		await user.click(await screen.findByRole('button', { name: 'Start Printing' }));
		expect(asked).toContainEqual({
			method: 'POST',
			path: `/orders/${o.id}/status`,
			body: { status: 'printing', note: null }
		});
		await user.click(screen.getAllByRole('button', { name: 'Queue 3' })[0]);
		expect(asked).toContainEqual({
			method: 'POST',
			path: '/queue',
			body: { model_id: 'm1', for_items: [{ order_item_id: `${o.id}-i`, pieces: 3 }] }
		});
		expect(screen.getByRole('link', { name: 'Ship…' })).toBeTruthy();
	});

	it('moves several orders at the same stage on together', async () => {
		const a = at('printing', null);
		const b = at('assembling', null);
		const c = at('ready', null);
		const asked = open('?view=all', [a, b, c]);
		const user = userEvent.setup();
		await user.click(await screen.findByRole('checkbox', { name: `Select #${a.number}` }));
		await user.click(screen.getByRole('checkbox', { name: `Select #${b.number}` }));
		expect(screen.getByRole('link', { name: 'Packing slips (2)' }).getAttribute('href')).toBe(
			`/shop/orders/slips?ids=${a.id},${b.id}`
		);
		await user.click(screen.getByRole('button', { name: 'Mark Ready (2)' }));
		for (const x of [a, b])
			expect(asked).toContainEqual({
				method: 'POST',
				path: `/orders/${x.id}/status`,
				body: { status: 'ready', note: null }
			});
		// A ready order beside them has another next step: no button for all.
		await user.click(screen.getByRole('checkbox', { name: `Select #${a.number}` }));
		await user.click(screen.getByRole('checkbox', { name: `Select #${c.number}` }));
		expect(screen.queryByRole('button', { name: /\(2\)$/ })).toBeNull();
		expect(screen.getByText(/at the same stage/)).toBeTruthy();
	});

	it('ships the ready orders ticked, with a tracking number each', async () => {
		const a = at('ready', null);
		const b = at('ready', null);
		const asked = open('?view=all', [a, b]);
		const user = userEvent.setup();
		await user.click(await screen.findByRole('checkbox', { name: `Select #${a.number}` }));
		await user.click(screen.getByRole('checkbox', { name: `Select #${b.number}` }));
		await user.click(screen.getByRole('button', { name: 'Ship (2)' }));
		await user.type(screen.getByLabelText('Carrier, for all'), 'UPS');
		await user.type(screen.getByLabelText(`Tracking number for #${a.number}`), '1Z1');
		await user.type(screen.getByLabelText(`Tracking number for #${b.number}`), '1Z2');
		await user.click(screen.getByRole('button', { name: 'Mark 2 shipped' }));
		for (const [x, tr] of [
			[a, '1Z1'],
			[b, '1Z2']
		] as const)
			expect(asked).toContainEqual({
				method: 'POST',
				path: `/orders/${x.id}/status`,
				body: { status: 'shipped', carrier: 'UPS', tracking: tr }
			});
	});
});
