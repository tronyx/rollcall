// @vitest-environment jsdom
// The Customers list: archived ones hidden until Show archived, each one a
// link to their own page, and + New customer for those who may change the
// shop.
import { render, screen, waitFor, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { session } from '#lib/state/session.svelte.ts';
import { goto } from '$app/navigation';
import { fakeServer } from '#lib/testing/server.ts';
import { prefs } from '#lib/state/prefs.svelte.ts';
import Page from './+page.svelte';

vi.mock('$app/paths', () => ({ resolve: (p: string) => p, asset: (p: string) => p }));
vi.mock('$app/navigation', () => ({ goto: vi.fn(), beforeNavigate: vi.fn() }));

HTMLDialogElement.prototype.showModal = function () {
	this.open = true;
};
HTMLDialogElement.prototype.close = function () {
	this.open = false;
	this.dispatchEvent(new Event('close'));
};

function customer(
	id: string,
	name: string,
	orders: number,
	archived_at: string | null = null,
	over: Record<string, unknown> = {}
) {
	return {
		id,
		name,
		email: null,
		phone: null,
		notes: null,
		addresses: [],
		tags: [] as string[],
		created_at: '2026-12-01T10:00:00Z',
		archived_at,
		order_count: orders,
		open_orders: 0,
		last_ordered_on: null,
		spent: {},
		paid: {},
		owed: {},
		...over
	};
}

describe('the customers list', () => {
	afterEach(() => {
		session.user = null;
		vi.unstubAllGlobals();
		history.replaceState(null, '', '/');
	});

	function open() {
		session.user = { id: 'u1', username: 'me', role: 'admin' } as never;
		let dana = customer('c1', 'Dana', 2);
		const asked = fakeServer(({ method, path }) => {
			if (path === '/customers/c1/archive')
				dana = customer('c1', 'Dana', 2, '2026-12-20T10:00:00Z');
			if (path === '/customers/c1/unarchive') dana = customer('c1', 'Dana', 2);
			if (method === 'POST' && path.startsWith('/customers/c1/')) return dana;
			if (method === 'POST' && path === '/customers') return customer('c9', 'Robin', 0);
			if (path === '/customers')
				return [
					dana,
					customer('c2', 'Kim', 0, null, { tags: ['school'] }),
					customer('c3', 'Old Pat', 1, '2026-11-01T10:00:00Z'),
					customer('c4', 'Maple & Co.', 6, null, {
						phone: '555-0177',
						open_orders: 1,
						last_ordered_on: '2026-12-20',
						spent: { USD: 412 },
						owed: { USD: 54 }
					})
				];
			return [];
		});
		render(Page);
		return asked;
	}

	it('keeps archived customers to the Archived tab', async () => {
		open();
		await screen.findByText('Dana');
		expect(screen.queryByText('Old Pat')).toBeNull();
		const user = userEvent.setup();
		await user.click(screen.getByRole('button', { name: /^Archived/ }));
		expect(await screen.findByText('Old Pat')).toBeTruthy();
		expect(screen.queryByText('Dana')).toBeNull();
		expect(new URL(location.href).searchParams.get('view')).toBe('archived');
	});

	it('shows only the customers with a tag, and keeps it in the address', async () => {
		open();
		await screen.findByText('Dana');
		const user = userEvent.setup();
		const tags = screen.getByRole('group', { name: 'Tags' });
		await user.click(within(tags).getByRole('button', { name: /^school/ }));
		expect(screen.getByText('Kim')).toBeTruthy();
		expect(screen.queryByText('Dana')).toBeNull();
		expect(new URL(location.href).searchParams.get('tag')).toBe('school');
		await user.click(within(tags).getByRole('button', { name: /^school/ }));
		expect(await screen.findByText('Dana')).toBeTruthy();
	});

	it('downloads every customer for a spreadsheet', async () => {
		open();
		await screen.findByText('Dana');
		const link = screen.getByRole('link', { name: 'Download CSV' });
		expect(link.getAttribute('href')).toMatch(/\/api\/customers\/export\.csv$/);
		expect(link.hasAttribute('download')).toBe(true);
	});

	it('adds up what is owed, and shows who owes it', async () => {
		open();
		await screen.findByText('Dana');
		const tile = screen.getByText('Owed to you').closest('div')!;
		expect(within(tile as HTMLElement).getByText('$54.00')).toBeTruthy();
		const user = userEvent.setup();
		await user.click(screen.getByRole('button', { name: /^Owes money/ }));
		expect(screen.getByText('Maple & Co.')).toBeTruthy();
		expect(screen.queryByText('Dana')).toBeNull();
		expect(screen.getByText('Owes $54.00')).toBeTruthy();
	});

	it('keeps the tab, search and sort in the address', async () => {
		history.replaceState(null, '', '/shop/customers?view=open&q=0177&sort=last');
		open();
		expect(await screen.findByText('Maple & Co.')).toBeTruthy();
		expect(screen.queryByText('Dana')).toBeNull();
		expect((screen.getByLabelText('Search customers') as HTMLInputElement).value).toBe('0177');
		expect((screen.getByLabelText('Sort') as HTMLSelectElement).value).toBe('last');
		const user = userEvent.setup();
		await user.clear(screen.getByLabelText('Search customers'));
		await user.type(screen.getByLabelText('Search customers'), '5550177');
		await waitFor(() => expect(new URL(location.href).searchParams.get('q')).toBe('5550177'));
		expect(screen.getByText('Maple & Co.')).toBeTruthy();
	});

	it('offers to try again when the list did not load', async () => {
		session.user = { id: 'u1', username: 'me', role: 'admin' } as never;
		let fail = true;
		fakeServer(({ path }) => {
			if (path === '/customers' && fail) return { status: 500, body: { error: 'down' } };
			if (path === '/customers') return [customer('c2', 'Kim', 0)];
			return [];
		});
		render(Page);
		const retry = await screen.findByRole('button', { name: 'Try again' });
		fail = false;
		await userEvent.setup().click(retry);
		expect(await screen.findByText('Kim')).toBeTruthy();
	});

	it('opens a customer on their own page', async () => {
		open();
		const link = (await screen.findByText('Dana')).closest('a')!;
		expect(link.getAttribute('href')).toBe('/shop/customers/[id]');
	});

	it('lets a viewer of the shop look but not add', async () => {
		prefs.shop = { owner_id: 'u9', owner_name: 'alice', role: 'viewer' };
		open();
		await screen.findByText('Dana');
		expect(screen.queryByRole('button', { name: /New customer/ })).toBeNull();
		expect(screen.queryByRole('button', { name: 'Import' })).toBeNull();
		prefs.shop = null;
	});

	it('adds a customer, then opens their page', async () => {
		const asked = open();
		const user = userEvent.setup();
		await user.click(await screen.findByRole('button', { name: /New customer/ }));
		const dialog = await screen.findByRole('dialog');
		await user.type(within(dialog).getByLabelText(/Name/), 'Robin');
		await user.click(within(dialog).getByRole('button', { name: 'Add customer' }));
		await waitFor(() =>
			expect(asked.some((a) => a.method === 'POST' && a.path === '/customers')).toBe(true)
		);
		await waitFor(() => expect(goto).toHaveBeenCalledWith('/shop/customers/[id]'));
	});

	it('opens the import from a file', async () => {
		open();
		await userEvent.setup().click(await screen.findByRole('button', { name: 'Import' }));
		expect(await screen.findByLabelText('CSV or JSON file')).toBeTruthy();
	});
});
