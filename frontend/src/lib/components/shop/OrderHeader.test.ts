// @vitest-environment jsdom
// The top of an order's page: the next action first, how far along it is,
// and the less used actions in a menu.
import { cleanup, render, screen, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';
import type { Order } from '#lib/api/types.ts';
import OrderHeader from './OrderHeader.svelte';

vi.mock('$app/paths', () => ({ resolve: (p: string) => p, asset: (p: string) => p }));

function order(over: Partial<Order> = {}): Order {
	return {
		id: 'o1',
		number: 35,
		customer_id: 'c1',
		customer_name: 'Sam Rivera',
		status: 'printing',
		delivery_method: 'ship',
		currency: 'USD',
		due_date: null,
		paid_at: null,
		amount_paid: 0,
		balance: 18,
		pieces: 3,
		printed: 2,
		...over
	} as Order;
}

function show(o: Order, write = true) {
	const on = {
		oninvoice: vi.fn(),
		onemail: vi.fn(),
		onremind: vi.fn(),
		ontell: vi.fn(),
		onduplicate: vi.fn(),
		onstep: vi.fn(),
		onstatus: vi.fn()
	};
	render(OrderHeader, { order: o, busy: false, write, ...on });
	return on;
}

describe("the top of an order's page", () => {
	it('puts the next action first', async () => {
		const on = show(order());
		const actions = screen.getByRole('group', { name: 'Actions' });
		const first = within(actions).getAllByRole('button')[0];
		expect(first.textContent?.trim()).toBe('Mark Ready');
		await userEvent.click(first);
		expect(on.onstep).toHaveBeenCalledWith('ready');
	});

	it('says who it is for, when it is due and what is left to pay', () => {
		show(order({ due_date: '2099-01-05' }));
		expect(screen.getByRole('link', { name: 'Sam Rivera' })).toBeTruthy();
		expect(screen.getByText(/^Due /)).toBeTruthy();
		expect(screen.getByText('$18.00 to pay')).toBeTruthy();
	});

	it('says when a payment is late, and offers to remind them', async () => {
		const user = userEvent.setup();
		const on = show(order({ payment_due_on: '2020-01-05' }));
		expect(screen.getByText(/Payment late:/)).toBeTruthy();
		await user.click(screen.getByRole('button', { name: 'Remind' }));
		await user.click(screen.getByRole('button', { name: 'More actions' }));
		await user.click(screen.getByRole('button', { name: 'Remind them to pay' }));
		expect(on.onremind).toHaveBeenCalledTimes(2);
	});

	it('says how long a quote holds, and when it no longer does', () => {
		show(order({ status: 'quote', valid_until: '2099-01-05' }));
		expect(screen.getByText(/^Valid until/)).toBeTruthy();
		cleanup();
		show(order({ status: 'quote', valid_until: '2020-01-05' }));
		expect(screen.getByText(/Quote expired:/)).toBeTruthy();
		cleanup();
		show(order({ valid_until: '2020-01-05' }));
		expect(screen.queryByText(/Valid until/)).toBeNull();
	});

	it('marks a deposit until it is paid, on a quote too', () => {
		const deposit = { pct: 50, fixed: null, amount: 9, due: 9 };
		show(order({ status: 'quote', deposit }));
		expect(screen.getByText('Deposit to pay: $9.00')).toBeTruthy();
		cleanup();
		show(order({ deposit: { ...deposit, due: 0 } }));
		expect(screen.queryByText(/Deposit/)).toBeNull();
	});

	it('writes that it has shipped, but not to an Etsy buyer', async () => {
		const user = userEvent.setup();
		const on = show(order({ status: 'shipped' }));
		await user.click(screen.getByRole('button', { name: 'More actions' }));
		await user.click(screen.getByRole('button', { name: 'Email that it shipped' }));
		expect(on.ontell).toHaveBeenCalledOnce();
		cleanup();
		show(order({ status: 'shipped', source: 'Etsy' }));
		await user.click(screen.getByRole('button', { name: 'More actions' }));
		expect(screen.queryByRole('button', { name: /Email that/ })).toBeNull();
	});

	it('says no payment date once it is paid', async () => {
		show(order({ payment_due_on: '2020-01-05', balance: 0 }));
		expect(screen.queryByText(/Pay by/)).toBeNull();
		await userEvent.click(screen.getByRole('button', { name: 'More actions' }));
		expect(screen.queryByRole('button', { name: 'Remind them to pay' })).toBeNull();
	});

	it('shows the steps, with the one it is at', () => {
		show(order());
		const steps = within(screen.getByRole('list', { name: 'Progress' })).getAllByRole('listitem');
		expect(steps.map((s) => s.getAttribute('aria-current'))).toEqual([
			null,
			'step',
			null,
			null,
			null
		]);
		expect(steps[1].textContent).toMatch(/Printing\s+2 of 3/);
	});

	it('offers a confirmed order that is all printed Mark Ready, not Start Printing', async () => {
		const on = show(order({ status: 'confirmed', printed: 3 }));
		expect(screen.queryByRole('button', { name: 'Start Printing' })).toBeNull();
		expect(screen.getByText('Everything on this order is printed.')).toBeTruthy();
		await userEvent.click(screen.getByRole('button', { name: 'Mark Ready' }));
		expect(on.onstep).toHaveBeenCalledWith('ready');
		expect(screen.getByRole('button', { name: 'Start Assembling' })).toBeTruthy();
	});

	it('keeps Packing slip and Duplicate in a menu that Escape closes', async () => {
		const user = userEvent.setup();
		const on = show(order());
		expect(screen.queryByRole('button', { name: 'Duplicate' })).toBeNull();
		const more = screen.getByRole('button', { name: 'More actions' });
		await user.click(more);
		expect(screen.getByRole('link', { name: 'Packing slip' }).getAttribute('href')).toBe(
			'/shop/orders/slips?ids=o1'
		);
		await user.keyboard('{Escape}');
		expect(screen.queryByRole('button', { name: 'Duplicate' })).toBeNull();
		await user.click(more);
		await user.click(screen.getByRole('button', { name: 'Duplicate' }));
		expect(on.onduplicate).toHaveBeenCalledOnce();
	});

	it('has no menu when there is nothing to put in it', () => {
		show(order({ status: 'quote' }), false);
		expect(screen.queryByRole('button', { name: 'More actions' })).toBeNull();
	});

	it('shows no steps for a cancelled order', () => {
		show(order({ status: 'cancelled' }));
		expect(screen.queryByRole('list', { name: 'Progress' })).toBeNull();
		expect(screen.queryByText(/to pay/)).toBeNull();
	});
});
