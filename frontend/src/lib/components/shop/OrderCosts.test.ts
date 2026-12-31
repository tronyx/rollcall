// @vitest-environment jsdom
// What an order cost: shown, and saved apart from the order's form.
import { render, screen, waitFor } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { describe, expect, it } from 'vitest';
import type { Order } from '#lib/api/types.ts';
import { fakeServer } from '#lib/testing/server.ts';
import OrderCosts from './OrderCosts.svelte';

const order = (o: Partial<Order> = {}) =>
	({
		id: 'o1',
		currency: 'USD',
		costs: [],
		postage: null,
		labor_minutes: null,
		labor_rate: null,
		labor_cost: 0,
		...o
	}) as unknown as Order;
const filled = {
	costs: [{ label: 'Box', amount: 1.25 }],
	postage: 4.5,
	labor_minutes: 25,
	labor_rate: 20,
	labor_cost: 8.33
};

describe("an order's costs", () => {
	it('are filled in, leaving out an empty line', async () => {
		const asked = fakeServer(() => order(filled));
		let got: Order | null = null;
		render(OrderCosts, { order: order(), write: true, onchanged: (o: Order) => (got = o) });
		const user = userEvent.setup();
		await user.click(screen.getByRole('button', { name: '+ Add costs' }));
		await user.type(screen.getByLabelText('Postage you paid'), '4.5');
		await user.click(screen.getByRole('button', { name: '+ Add cost' }));
		await user.type(screen.getByLabelText('Cost 1'), 'Box');
		await user.type(screen.getByLabelText('Amount of cost 1'), '1.25');
		await user.click(screen.getByRole('button', { name: '+ Add cost' }));
		await user.type(screen.getByLabelText('Your time (minutes)'), '25');
		await user.click(screen.getByRole('button', { name: 'Save costs' }));
		await waitFor(() => expect(got).not.toBeNull());
		expect(asked[0]).toMatchObject({ method: 'PUT', path: '/orders/o1/costs' });
		expect(asked[0].body).toEqual({
			costs: [{ label: 'Box', amount: 1.25 }],
			postage: 4.5,
			labor_minutes: 25,
			labor_rate: null
		});
	});

	it('clears the postage when it is emptied, rather than making it 0', async () => {
		const asked = fakeServer(() => order());
		render(OrderCosts, { order: order(filled), write: true, onchanged: () => {} });
		const user = userEvent.setup();
		await user.click(screen.getByRole('button', { name: 'Change costs' }));
		await user.clear(screen.getByLabelText('Postage you paid'));
		await user.click(screen.getByRole('button', { name: 'Save costs' }));
		await waitFor(() => expect(asked.length).toBe(1));
		expect(asked[0].body).toMatchObject({ postage: null, labor_rate: 20 });
	});

	it('say when they come from the products', async () => {
		const { rerender } = render(OrderCosts, {
			order: order({ ...filled, costs_from_products: true }),
			write: true,
			onchanged: () => {}
		});
		expect(screen.getByText(/from the products/)).toBeTruthy();
		await rerender({ order: order({ postage: 4, costs_from_products: true }) });
		expect(screen.queryByText(/from the products/)).toBeNull();
	});

	it('are only shown to a viewer, and only when there are some', async () => {
		const { rerender } = render(OrderCosts, {
			order: order(filled),
			write: false,
			onchanged: () => {}
		});
		expect(screen.getByText('$8.33')).toBeTruthy();
		expect(screen.queryByRole('button')).toBeNull();
		await rerender({ order: order() });
		expect(screen.queryByRole('region', { name: 'Costs' })).toBeNull();
	});
});
