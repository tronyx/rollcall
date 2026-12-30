// @vitest-environment jsdom
import { render, screen, waitFor } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { afterEach, expect, it, vi } from 'vitest';
import type { Order, StripeLink } from '#lib/api/types.ts';
import { fakeServer } from '#lib/testing/server.ts';
import StripePay from './StripePay.svelte';

const link = (l: Partial<StripeLink> = {}): StripeLink => ({
	id: 'l1',
	url: 'https://buy.stripe.com/abc',
	amount: 35,
	currency: 'USD',
	asks: 'balance',
	live: true,
	state: 'open',
	payment_id: null,
	refunded: null,
	disputed: false,
	problem: null,
	created_at: '2026-12-30T10:00:00Z',
	paid_at: null,
	...l
});
const order = (o: Record<string, unknown> = {}) =>
	({
		id: 'o1',
		status: 'confirmed',
		currency: 'USD',
		balance: 35,
		deposit: null,
		payments: [],
		stripe_links: [],
		...o
	}) as unknown as Order;

afterEach(() => vi.unstubAllGlobals());

function show(o: Order, write = true, answer: Order = o, connected = true) {
	const asked = fakeServer(({ path }) =>
		path === '/orders/stripe' ? { connected } : { status: 200, body: answer }
	);
	const got: Order[] = [];
	const view = render(StripePay, { order: o, write, onchanged: (x: Order) => got.push(x) });
	return { asked, got, view };
}

it('makes a link for the deposit or all of it', async () => {
	const made = order({ stripe_links: [link({ asks: 'deposit', amount: 10 })] });
	const { asked, got, view } = show(
		order({ deposit: { pct: null, fixed: 10, amount: 10, due: 10 } }),
		true,
		made
	);
	expect(await screen.findByRole('button', { name: 'Link for all of it, $35.00' })).toBeTruthy();
	await userEvent.click(screen.getByRole('button', { name: 'Link for the deposit, $10.00' }));
	await waitFor(() => expect(got).toHaveLength(1));
	expect(asked.at(-1)).toMatchObject({
		method: 'POST',
		path: '/orders/o1/stripe-link',
		body: { asks: 'deposit' }
	});
	await view.rerender({ order: made });
	expect(screen.getByText('Stripe link for the deposit, $10.00')).toBeTruthy();
	expect(screen.getByRole('button', { name: 'Close link' })).toBeTruthy();
});

it('shows nothing without a key or a link, and no buttons to a viewer', async () => {
	const { asked, view } = show(order(), true, order(), false);
	await waitFor(() => expect(asked).toHaveLength(1));
	expect(screen.queryByRole('group', { name: 'Stripe' })).toBeNull();
	view.unmount();
	show(order({ stripe_links: [link()] }), false);
	expect(screen.getByRole('button', { name: 'Copy link' })).toBeTruthy();
	expect(screen.queryByRole('button', { name: 'Close link' })).toBeNull();
});

it('checks a link, and says when it is not paid yet', async () => {
	show(order({ stripe_links: [link()] }));
	await userEvent.click(screen.getByRole('button', { name: 'Check now' }));
	expect(await screen.findByText('Not paid yet.')).toBeTruthy();
});

it('points out a refund until it is recorded, and a dispute', async () => {
	const paid = link({ state: 'paid', url: null, refunded: 10, disputed: true });
	const { view } = show(order({ balance: 0, stripe_links: [paid] }));
	expect(screen.getByText(/\$10.00 was given back at Stripe. Add a refund for it/)).toBeTruthy();
	expect(screen.getByText(/disputed a Stripe payment/)).toBeTruthy();
	const refund = { id: 'p2', kind: 'refund', amount: 10, voided_at: null };
	await view.rerender({ order: order({ balance: 10, stripe_links: [paid], payments: [refund] }) });
	expect(screen.queryByText(/given back at Stripe/)).toBeNull();
});

it('waits for a slow payment, without offering another link', async () => {
	show(order({ stripe_links: [link({ state: 'processing', url: null })] }));
	expect(screen.getByText(/\$35.00 is on its way/)).toBeTruthy();
	await screen.findByRole('button', { name: 'Check now' });
	expect(screen.queryByRole('button', { name: /payment link for/ })).toBeNull();
});
