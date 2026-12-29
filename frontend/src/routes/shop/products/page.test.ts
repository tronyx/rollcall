// @vitest-environment jsdom
// The Products list: what the shop sells with its options and prices,
// searched, and archived ones on their own tab.
import { render, screen, waitFor } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { prefs } from '#lib/state/prefs.svelte.ts';
import { session } from '#lib/state/session.svelte.ts';
import { fakeServer, refusal } from '#lib/testing/server.ts';
import Page from './+page.svelte';

vi.mock('$app/paths', () => ({
	resolve: (p: string, params: Record<string, string> = {}) =>
		p.replace(/\[(\w+)\]/g, (_, k) => params[k]),
	asset: (p: string) => p
}));
vi.mock('$app/navigation', () => ({ goto: vi.fn(), beforeNavigate: vi.fn() }));

const product = (id: string, name: string, sku: string, archived_at: string | null = null) => ({
	id,
	name,
	model_id: null,
	model_name: null,
	plates: 1,
	pieces_per_plate: 1,
	currency: 'USD',
	notes: null,
	archived_at,
	version: 1,
	options: [{ id: `${id}o`, name: null, sku, filament_id: null, price: 5, quantity_prices: [] }]
});

describe('the products list', () => {
	afterEach(() => {
		session.user = null;
		prefs.shop = null;
		vi.unstubAllGlobals();
		history.replaceState(null, '', '/');
	});

	function open(list: unknown = null) {
		session.user = { id: 'u1', username: 'me', role: 'admin' } as never;
		return fakeServer(({ path }) =>
			path === '/products'
				? (list ?? [
						product('p1', 'Dragon', 'DRG-1'),
						product('p2', 'Tower', 'TWR-1'),
						product('p3', 'Old vase', 'VS-1', '2026-11-01T10:00:00Z')
					])
				: []
		);
	}

	it('lists them, each a link to its own page, and searches SKUs', async () => {
		open();
		render(Page);
		const dragon = await screen.findByRole('link', { name: /Dragon/ });
		expect(dragon.getAttribute('href')).toBe('/shop/products/p1');
		expect(screen.queryByText('Old vase')).toBeNull();
		await userEvent.type(screen.getByRole('searchbox'), 'twr');
		await waitFor(() => expect(screen.queryByText('Dragon')).toBeNull());
		expect(screen.getByText('Tower')).toBeTruthy();
	});

	it('keeps archived ones on their own tab', async () => {
		open();
		render(Page);
		await userEvent.click(await screen.findByRole('button', { name: /Archived/ }));
		expect(screen.getByText('Old vase')).toBeTruthy();
		expect(screen.queryByText('Dragon')).toBeNull();
	});

	it('offers a first product, but not to someone who only looks', async () => {
		open([]);
		const { unmount } = render(Page);
		expect(await screen.findByText('No products yet')).toBeTruthy();
		expect(screen.getAllByRole('link', { name: '+ New product' })[0].getAttribute('href')).toBe(
			'/shop/products/new'
		);
		unmount();
		prefs.shop = { owner_id: 'u2', owner_name: 'alice', role: 'viewer' };
		render(Page);
		expect(await screen.findByText('No products yet')).toBeTruthy();
		expect(screen.queryByRole('link', { name: '+ New product' })).toBeNull();
	});

	it('can be tried again when it does not load', async () => {
		open(refusal(500, 'internal', 'It broke.'));
		render(Page);
		expect(await screen.findByRole('button', { name: 'Try again' })).toBeTruthy();
	});
});
