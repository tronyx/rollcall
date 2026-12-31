// @vitest-environment jsdom
import { render, screen, waitFor } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import userEvent from '@testing-library/user-event';
import { goto } from '$app/navigation';
import { prefs } from '#lib/state/prefs.svelte.ts';
import { session } from '#lib/state/session.svelte.ts';
import { fakeServer } from '#lib/testing/server.ts';
import Page from './+page.svelte';

vi.mock('$app/paths', () => ({
	resolve: (p: string, params: Record<string, string> = {}) =>
		p.replace(/\[(\w+)\]/g, (_, k) => params[k]),
	asset: (p: string) => p
}));
vi.mock('$app/navigation', () => ({ goto: vi.fn() }));
vi.mock('$app/state', () => ({ page: { url: new URL('http://rollcall.test/shop/pricing') } }));

function open(rates: Record<string, number>) {
	localStorage.setItem('rollcall.priceRates', JSON.stringify(rates));
	fakeServer(({ path }) => (path.startsWith('/settings') ? {} : []));
	render(Page);
}

describe('the price bar', () => {
	afterEach(() => {
		localStorage.clear();
		vi.unstubAllGlobals();
	});

	it('splits the price into costs, fees and profit', async () => {
		open({ feePct: 10, marginPct: 30 });
		const bar = await screen.findByRole('img', { name: /How the price splits/ });
		expect(bar.getAttribute('aria-label')).toMatch(/Profit \d+%/);
		expect(bar.getAttribute('aria-label')).toMatch(/Fees \d+%/);
	});

	it('warns instead of splitting when fees and profit leave nothing for the costs', async () => {
		open({ feePct: 60, marginPct: 50 });
		await waitFor(() => expect(screen.getByRole('img', { name: /No price covers/ })).toBeTruthy());
		expect(screen.queryByRole('img', { name: /How the price splits/ })).toBeNull();
	});
});

describe('saving the price as a product', () => {
	afterEach(() => {
		session.user = null;
		prefs.shop = null;
		localStorage.clear();
		vi.mocked(goto).mockReset();
		vi.unstubAllGlobals();
	});

	/** Two pieces from 100 g at 20 a kilogram, 20% tax on top. */
	async function price() {
		session.user = { id: 'u1', username: 'me', role: 'admin' } as never;
		open({ feePct: 0, marginPct: 0, laborPerHour: 0, failurePct: 0, taxPct: 20 });
		const user = userEvent.setup();
		const grams = await screen.findByLabelText('Grams of Filament');
		await user.clear(grams);
		await user.type(grams, '100');
		const pieces = screen.getByLabelText('Pieces a plate');
		await user.clear(pieces);
		await user.type(pieces, '2');
		return user;
	}

	it('opens a new product with the price of one piece, before tax', async () => {
		const user = await price();
		await user.click(screen.getByRole('button', { name: 'Save as product' }));
		const to = new URL(String(vi.mocked(goto).mock.calls[0][0]), 'http://rollcall.test');
		expect(to.pathname).toBe('/shop/products/new');
		expect(to.searchParams.get('pieces')).toBe('2');
		expect(to.searchParams.get('price')).toBe('1');
	});

	it('is not offered to a viewer', async () => {
		prefs.shop = { role: 'viewer' } as never;
		await price();
		expect(screen.queryByRole('button', { name: 'Save as product' })).toBeNull();
	});
});
