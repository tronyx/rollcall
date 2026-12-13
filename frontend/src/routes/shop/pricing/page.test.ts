// @vitest-environment jsdom
import { render, screen, waitFor } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { fakeServer } from '#lib/testing/server.ts';
import Page from './+page.svelte';

vi.mock('$app/paths', () => ({ resolve: (p: string) => p, asset: (p: string) => p }));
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
