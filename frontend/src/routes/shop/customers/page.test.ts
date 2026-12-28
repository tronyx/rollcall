// @vitest-environment jsdom
// A customer with orders is archived, not deleted: hidden from the list
// until Show archived, and brought back with Unarchive. One with no orders
// is still deleted.
import { render, screen, waitFor, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { session } from '#lib/state/session.svelte.ts';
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

function customer(id: string, name: string, orders: number, archived_at: string | null = null) {
	return {
		id,
		name,
		email: null,
		phone: null,
		notes: null,
		addresses: [],
		created_at: '2026-12-01T10:00:00Z',
		archived_at,
		order_count: orders,
		spent: {}
	};
}

describe('archiving a customer', () => {
	afterEach(() => {
		session.user = null;
		vi.unstubAllGlobals();
	});

	function open() {
		session.user = { id: 'u1', username: 'me', role: 'admin' } as never;
		let dana = customer('c1', 'Dana', 2);
		const asked = fakeServer(({ method, path }) => {
			if (path === '/customers/c1/archive')
				dana = customer('c1', 'Dana', 2, '2026-12-20T10:00:00Z');
			if (path === '/customers/c1/unarchive') dana = customer('c1', 'Dana', 2);
			if (method === 'POST' && path.startsWith('/customers/c1/')) return dana;
			if (path === '/customers')
				return [
					dana,
					customer('c2', 'Kim', 0),
					customer('c3', 'Old Pat', 1, '2026-11-01T10:00:00Z')
				];
			return [];
		});
		render(Page);
		return asked;
	}

	it('hides archived customers until Show archived', async () => {
		open();
		await screen.findByText('Dana');
		expect(screen.queryByText('Old Pat')).toBeNull();
		const user = userEvent.setup();
		await user.click(screen.getByLabelText('Show archived'));
		expect(await screen.findByText('Old Pat')).toBeTruthy();
	});

	it('archives a customer with orders, and unarchives them', async () => {
		const asked = open();
		const user = userEvent.setup();
		await user.click(await screen.findByText('Dana'));
		const dialog = await screen.findByRole('dialog');
		expect(within(dialog).queryByRole('button', { name: 'Delete' })).toBeNull();
		await user.click(within(dialog).getByRole('button', { name: 'Archive' }));
		await waitFor(() => expect(asked.some((a) => a.path === '/customers/c1/archive')).toBe(true));
		await user.click(await within(dialog).findByRole('button', { name: 'Unarchive' }));
		await waitFor(() => expect(asked.some((a) => a.path === '/customers/c1/unarchive')).toBe(true));
	});

	it('lets a viewer of the shop look but not change it', async () => {
		prefs.shop = { owner_id: 'u9', owner_name: 'alice', role: 'viewer' };
		open();
		const user = userEvent.setup();
		await user.click(await screen.findByText('Dana'));
		const dialog = await screen.findByRole('dialog');
		expect(within(dialog).queryByRole('button', { name: 'Archive' })).toBeNull();
		expect(within(dialog).queryByRole('button', { name: 'Edit' })).toBeNull();
		prefs.shop = null;
	});

	it('still deletes a customer with no orders', async () => {
		open();
		const user = userEvent.setup();
		await user.click(await screen.findByText('Kim'));
		const dialog = await screen.findByRole('dialog');
		expect(within(dialog).getByRole('button', { name: 'Delete' })).toBeTruthy();
		expect(within(dialog).queryByRole('button', { name: 'Archive' })).toBeNull();
	});
});
