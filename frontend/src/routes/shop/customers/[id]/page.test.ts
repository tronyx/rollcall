// @vitest-environment jsdom
// A customer has a page of their own: what they owe and ordered, their
// orders, addresses and notes, with Archive for one with orders and Delete
// for one with none.
import { render, screen, waitFor, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { goto } from '$app/navigation';
import { session } from '#lib/state/session.svelte.ts';
import { prefs } from '#lib/state/prefs.svelte.ts';
import { fakeServer, refusal } from '#lib/testing/server.ts';
import Page from './+page.svelte';

const where = vi.hoisted(() => ({ params: { id: 'c1' } }));
vi.mock('$app/state', () => ({ page: where }));
vi.mock('$app/paths', () => ({ resolve: (p: string) => p, asset: (p: string) => p }));
vi.mock('$app/navigation', () => ({ goto: vi.fn(), beforeNavigate: vi.fn() }));

HTMLDialogElement.prototype.showModal = function () {
	this.open = true;
};
HTMLDialogElement.prototype.close = function () {
	this.open = false;
	this.dispatchEvent(new Event('close'));
};

function customer(over: Record<string, unknown> = {}): Record<string, unknown> {
	return {
		id: 'c1',
		name: 'Maple & Co.',
		email: 'orders@maple.example',
		phone: '555-0177',
		notes: 'Prefers matte black.',
		addresses: [
			{
				id: 'a1',
				customer_id: 'c1',
				label: 'Shop',
				recipient: null,
				line1: '4 High St',
				line2: null,
				city: 'Springfield',
				region: 'IL',
				postal_code: '62704',
				country: null,
				country_code: 'US',
				ships_default: true,
				bills_default: false
			},
			{
				id: 'a2',
				customer_id: 'c1',
				label: 'Office',
				recipient: 'Accounts',
				line1: '9 Dock Rd',
				line2: null,
				city: 'Springfield',
				region: 'IL',
				postal_code: '62701',
				country: null,
				country_code: 'US',
				ships_default: false,
				bills_default: true
			}
		],
		created_at: '2026-03-04T10:00:00Z',
		archived_at: null,
		order_count: 2,
		open_orders: 1,
		last_ordered_on: '2026-12-20',
		spent: { USD: 150 },
		paid: { USD: 96 },
		owed: { USD: 54 },
		...over
	};
}

function order(id: string, number: number, status: string, total: number, balance: number) {
	return {
		id,
		number,
		status,
		customer_id: 'c1',
		customer_name: 'Maple & Co.',
		currency: 'USD',
		total,
		balance,
		amount_paid: total - balance,
		paid_at: balance ? null : '2026-11-05T10:00:00Z',
		ordered_on: '2026-12-20',
		due_date: null,
		items: [{ description: 'Door corner', quantity: 6 }]
	};
}

describe('a customer page', () => {
	afterEach(() => {
		session.user = null;
		prefs.shop = null;
		vi.unstubAllGlobals();
	});

	function open(c = customer()) {
		session.user = { id: 'u1', username: 'me', role: 'admin' } as never;
		let now = c;
		return fakeServer(({ method, path }) => {
			if (path === '/customers/c1/archive') now = { ...now, archived_at: '2026-12-28T10:00:00Z' };
			if (path === '/customers/c1/unarchive') now = { ...now, archived_at: null };
			if (path === '/customers/c1/erase') {
				if (!now.order_count) return { status: 204, body: null };
				now = {
					...now,
					name: 'Erased customer',
					kind: 'person',
					company: null,
					email: null,
					phone: null,
					notes: null,
					tags: [],
					addresses: [],
					archived_at: '2026-12-28T10:00:00Z'
				};
			}
			if (method === 'DELETE') return { status: 204, body: null };
			if (path.startsWith('/customers/c1')) return now;
			if (path.startsWith('/orders'))
				return [order('o6', 6, 'ready', 54, 54), order('o4', 4, 'completed', 96, 0)];
			return [];
		});
	}

	it('says when they are tax exempt', async () => {
		open(
			customer({
				tax: {
					status: 'exempt',
					exempt_reason: 'resale',
					exempt_region: 'TX',
					exempt_certificate: '4471',
					exempt_until: null,
					tax_id: null
				}
			})
		);
		render(Page);
		expect(
			await screen.findByText('Tax exempt: buys to resell, in TX, certificate 4471')
		).toBeTruthy();
	});

	it('shows what they owe and ordered, their orders, addresses and notes', async () => {
		const asked = open();
		render(Page);
		expect(await screen.findByRole('heading', { name: 'Maple & Co.' })).toBeTruthy();
		const owed = screen.getByText('Owed').closest('div')!;
		expect(within(owed as HTMLElement).getByText('$54.00')).toBeTruthy();
		expect(screen.getByText('$150.00')).toBeTruthy();
		expect(screen.getByRole('link', { name: /#6/ }).getAttribute('href')).toBe('/shop/orders/[id]');
		// The date and what's left to pay, with a space each side of the dot.
		expect(screen.getByText('Dec 20, 2026 · $54.00 to pay')).toBeTruthy();
		expect(document.title).toBe('Maple & Co. · Rollcall');
		expect(screen.getByText('4 High St')).toBeTruthy();
		expect(screen.getByText('Prefers matte black.')).toBeTruthy();
		expect(screen.getByRole('link', { name: 'orders@maple.example' })).toBeTruthy();
		// Only their orders are asked for.
		expect(
			asked.some((a) => a.path.startsWith('/orders?') && a.path.includes('customer_id=c1'))
		).toBe(true);
	});

	it('downloads everything kept about them, for a customer who asks', async () => {
		open();
		render(Page);
		await screen.findByRole('heading', { name: 'Maple & Co.' });
		const data = screen.getByRole('region', { name: 'Their data' });
		const link = within(data).getByRole('link', { name: 'Download their data' });
		expect(link.getAttribute('href')).toMatch(/\/api\/customers\/c1\/export$/);
		expect(link.hasAttribute('download')).toBe(true);
	});

	it('marks where orders ship and invoices go, and lets a writer change them', async () => {
		const asked = open();
		render(Page);
		const user = userEvent.setup();
		const shop = (await screen.findByText('4 High St')).closest('li')!;
		expect(within(shop).getByText('Ships here')).toBeTruthy();
		expect(within(shop).queryByText('Bills here')).toBeNull();
		expect(within(shop).getByText('United States')).toBeTruthy();
		const office = screen.getByText('9 Dock Rd').closest('li')!;
		expect(within(office).getByText('Bills here')).toBeTruthy();
		await user.click(within(office).getByRole('button', { name: 'Ship here' }));
		await waitFor(() =>
			expect(
				asked.some(
					(a) =>
						a.method === 'PUT' &&
						a.path === '/customers/c1/addresses/a2' &&
						(a.body as Record<string, unknown>).ships_default === true
				)
			).toBe(true)
		);
		await user.click(within(office).getByRole('button', { name: 'Change Office' }));
		expect(await screen.findByRole('dialog', { name: 'Change Office' })).toBeTruthy();
	});

	it('archives one with orders, and unarchives them', async () => {
		const asked = open();
		render(Page);
		const user = userEvent.setup();
		await user.click(await screen.findByRole('button', { name: 'Archive' }));
		await waitFor(() => expect(asked.some((a) => a.path === '/customers/c1/archive')).toBe(true));
		await user.click(await screen.findByRole('button', { name: 'Unarchive' }));
		await waitFor(() => expect(asked.some((a) => a.path === '/customers/c1/unarchive')).toBe(true));
		expect(screen.queryByRole('button', { name: 'Delete' })).toBeNull();
	});

	it('deletes one with no orders, and goes back to the list', async () => {
		open(customer({ order_count: 0, open_orders: 0, spent: {}, paid: {}, owed: {} }));
		render(Page);
		const user = userEvent.setup();
		await user.click(await screen.findByRole('button', { name: 'Delete' }));
		await user.click(await screen.findByRole('button', { name: 'Delete' }));
		await waitFor(() => expect(goto).toHaveBeenCalledWith('/shop/customers'));
	});

	it('erases one who asks, saying what goes, and keeps their orders', async () => {
		const asked = open();
		render(Page);
		const user = userEvent.setup();
		const data = await screen.findByRole('region', { name: 'Their data' });
		await user.click(within(data).getByRole('button', { name: 'Erase Maple & Co.' }));
		expect(within(data).getByText(/Their 2 orders stay, as .Erased customer./)).toBeTruthy();
		expect(within(data).getByText(/Backups made before still hold/)).toBeTruthy();
		await user.click(within(data).getByRole('button', { name: 'Erase' }));
		await waitFor(() => expect(asked.some((a) => a.path === '/customers/c1/erase')).toBe(true));
		expect(await screen.findByRole('heading', { name: 'Erased customer' })).toBeTruthy();
	});

	it('erases one with no orders altogether, back to the list', async () => {
		open(customer({ order_count: 0, open_orders: 0, spent: {}, paid: {}, owed: {} }));
		render(Page);
		const user = userEvent.setup();
		const data = await screen.findByRole('region', { name: 'Their data' });
		await user.click(within(data).getByRole('button', { name: /^Erase/ }));
		expect(within(data).getByText(/They have no orders, so they're deleted/)).toBeTruthy();
		await user.click(within(data).getByRole('button', { name: 'Erase' }));
		await waitFor(() => expect(goto).toHaveBeenCalledWith('/shop/customers'));
	});

	it('lets a viewer of the shop look but not change it', async () => {
		prefs.shop = { owner_id: 'u9', owner_name: 'alice', role: 'viewer' };
		open();
		render(Page);
		await screen.findByRole('heading', { name: 'Maple & Co.' });
		expect(screen.queryByRole('button', { name: 'Archive' })).toBeNull();
		expect(screen.queryByRole('button', { name: 'Edit' })).toBeNull();
		expect(screen.queryByRole('link', { name: 'New order' })).toBeNull();
		expect(screen.queryByRole('button', { name: /^Erase/ })).toBeNull();
	});

	it('says so when there is no such customer', async () => {
		session.user = { id: 'u1', username: 'me', role: 'admin' } as never;
		fakeServer(({ path }) =>
			path.startsWith('/customers') ? refusal(404, 'not_found', 'customer not found') : []
		);
		render(Page);
		expect(await screen.findByText("This customer isn't here")).toBeTruthy();
	});
});
