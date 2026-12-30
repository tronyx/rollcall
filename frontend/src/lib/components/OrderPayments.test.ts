// @vitest-environment jsdom
// The order page's Payments card: payments and refunds, voided ones struck
// through and no longer counted, and a form for either.
import { render, screen, waitFor, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { describe, expect, it } from 'vitest';
import type { Order, Payment } from '#lib/api/types.ts';
import { fakeServer } from '#lib/testing/server.ts';
import OrderPayments from './OrderPayments.svelte';

const pay = (p: Partial<Payment>): Payment => ({
	id: 'p1',
	kind: 'payment',
	amount: 30,
	method: 'Cash',
	paid_on: '2026-12-01',
	note: null,
	voided_at: null,
	voided_by: null,
	fee: null,
	...p
});

function order(payments: Payment[], amount_paid: number): Order {
	return {
		id: 'o1',
		currency: 'USD',
		total: 30,
		amount_paid,
		balance: 30 - amount_paid,
		payments
	} as unknown as Order;
}

describe('the Payments card', () => {
	it('shows a refund, and a voided payment struck through', () => {
		render(OrderPayments, {
			order: order(
				[
					pay({}),
					pay({ id: 'p2', kind: 'refund', amount: 10, note: 'Chipped' }),
					pay({ id: 'p3', amount: 5, voided_at: '2026-12-03T10:00:00Z', voided_by: 'sam' })
				],
				20
			),
			methods: [],
			write: true,
			onchanged: () => {}
		});
		const card = screen.getByRole('region', { name: 'Payments' });
		const items = within(card).getAllByRole('listitem');
		expect(items[1].textContent).toContain('Refund');
		expect(items[1].textContent).toContain('−$10.00');
		expect(items[2].textContent).toContain('Voided by sam');
		expect(items[2].querySelector('.line-through')).toBeTruthy();
		expect(within(items[2]).queryByRole('button', { name: 'Void' })).toBeNull();
		expect(within(card).getByText('$20.00')).toBeTruthy();
	});

	it('voids a payment after asking', async () => {
		const asked = fakeServer(({ path }) =>
			path === '/orders/o1/payments/p1/void'
				? order([pay({ voided_at: '2026-12-03T10:00:00Z', voided_by: 'me' })], 0)
				: []
		);
		let got: Order | null = null;
		render(OrderPayments, {
			order: order([pay({})], 30),
			methods: [],
			write: true,
			onchanged: (o: Order) => (got = o)
		});
		const user = userEvent.setup();
		await user.click(screen.getByRole('button', { name: 'Void' }));
		await user.click(screen.getByRole('button', { name: 'Void payment' }));
		await waitFor(() => expect(got).not.toBeNull());
		expect(asked.some((a) => a.method === 'POST' && a.path === '/orders/o1/payments/p1/void')).toBe(
			true
		);
	});

	it('records a refund', async () => {
		const asked = fakeServer(() => order([pay({})], 30));
		render(OrderPayments, {
			order: order([pay({})], 30),
			methods: [],
			write: true,
			onchanged: () => {}
		});
		const user = userEvent.setup();
		await user.click(screen.getByRole('button', { name: '+ Add refund' }));
		const amount = screen.getByLabelText(/Amount/) as HTMLInputElement;
		expect(amount.value).toBe('');
		await user.type(amount, '10');
		await user.click(screen.getByRole('button', { name: 'Add refund' }));
		await waitFor(() => expect(asked.length).toBe(1));
		expect(asked[0].body).toMatchObject({ kind: 'refund', amount: 10 });
	});
});
