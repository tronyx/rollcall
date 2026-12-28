// @vitest-environment jsdom
import { render, screen, waitFor } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { fakeServer } from '#lib/testing/server.ts';
import { session } from '#lib/state/session.svelte.ts';
import Page from './+page.svelte';

vi.mock('$app/paths', () => ({ resolve: (p: string) => p, asset: (p: string) => p }));
vi.mock('$app/navigation', () => ({ goto: vi.fn(), beforeNavigate: vi.fn() }));
vi.mock('$app/state', () => ({
	page: { params: { id: 'new' }, url: new URL('http://rollcall.test/shop/orders/new') }
}));

HTMLDialogElement.prototype.showModal = function () {
	this.open = true;
};
HTMLDialogElement.prototype.close = function () {
	this.open = false;
	this.dispatchEvent(new Event('close'));
};

const customer = { id: 'c1', name: 'Ada', email: null, phone: null, notes: null, addresses: [] };

function open() {
	session.user = { id: 'u1', username: 'me', role: 'admin' } as never;
	const asked = fakeServer(({ method, path }) => {
		if (method === 'POST' && path.startsWith('/customers')) return customer;
		if (path.startsWith('/settings')) return { default_currency: 'USD' };
		return [];
	});
	render(Page);
	return asked;
}

describe('a new customer added from a new order', () => {
	afterEach(() => {
		session.user = null;
		vi.unstubAllGlobals();
	});

	it('is added by Enter in its name, without saving the order', async () => {
		const asked = open();
		const user = userEvent.setup();
		await user.click(await screen.findByRole('button', { name: '+ New customer' }));
		await user.type(screen.getByLabelText("New customer's name"), 'Ada{Enter}');
		await waitFor(() =>
			expect(asked.some((a) => a.method === 'POST' && a.path.startsWith('/customers'))).toBe(true)
		);
		expect(asked.some((a) => a.method === 'POST' && a.path.startsWith('/orders'))).toBe(false);
	});

	it('is added by Enter in its email too', async () => {
		const asked = open();
		const user = userEvent.setup();
		await user.click(await screen.findByRole('button', { name: '+ New customer' }));
		await user.type(screen.getByLabelText("New customer's name"), 'Ada');
		await user.type(screen.getByLabelText("New customer's email"), 'ada@example.com{Enter}');
		await waitFor(() =>
			expect(asked.some((a) => a.method === 'POST' && a.path.startsWith('/customers'))).toBe(true)
		);
		expect(asked.some((a) => a.method === 'POST' && a.path.startsWith('/orders'))).toBe(false);
	});
});
