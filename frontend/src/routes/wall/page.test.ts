// @vitest-environment jsdom
import { cleanup, render, screen } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { Dryer } from '#lib/api/types.ts';
import { makeSpool } from '#lib/testing/fixtures.ts';
import { fakeServer } from '#lib/testing/server.ts';

vi.mock('$app/paths', () => ({ resolve: (p: string) => p, asset: (p: string) => p }));

const { default: Page } = await import('./+page.svelte');

const started = new Date(Date.now() - 30 * 60_000).toISOString();

const dryer = {
	id: 'd1',
	name: 'Box dryer',
	model: null,
	slots: 2,
	notes: null,
	photo_url: null,
	drying: [
		{
			id: 'run-1',
			spool_id: 'spool-a',
			spool_name: 'Prusament PLA Black (R-0001)',
			batch_id: 'b1',
			slot: 1,
			temperature_c: 50,
			planned_min: null,
			started_at: started,
			ends_at: null,
			ended_at: null,
			color_hex: '#111111',
			color_hex_secondary: null,
			color_hexes: ['#111111'],
			color_name: 'Black',
			multi_color: null,
			finish: null
		}
	]
} as unknown as Dryer;

/** A server with no printers, and `dryers`. */
function serve(dryers: Dryer[]) {
	return fakeServer(({ path }) => {
		if (path === '/dryers') return dryers;
		// Wrapped: a spool's own `status` would read as the reply's.
		if (path === '/spools/spool-a')
			return { status: 200, body: makeSpool({ id: 'spool-a', remaining_weight_g: 455 }) };
		return [];
	});
}

afterEach(() => {
	cleanup();
	vi.useRealTimers();
	vi.unstubAllGlobals();
});

describe('Wall view', () => {
	it('has no Dryers section for an account without dryers', async () => {
		serve([]);
		render(Page);
		expect(await screen.findByText('No connected printers yet.')).toBeTruthy();
		expect(screen.getByRole('heading', { level: 1 }).textContent?.trim()).toBe('Printers');
		expect(screen.queryByRole('heading', { name: 'Dryers' })).toBeNull();
	});

	it('shows the dryers after the printers, with the grams of the spools drying', async () => {
		const asked = serve([dryer]);
		render(Page);
		expect(await screen.findByRole('heading', { name: 'Dryers' })).toBeTruthy();
		expect(screen.getByRole('heading', { level: 1 }).textContent?.trim()).toBe(
			'Printers and dryers'
		);
		expect(screen.getByRole('heading', { name: 'Box dryer' })).toBeTruthy();
		// The drying spool is read, for its grams left.
		expect(asked.some((a) => a.path === '/spools/spool-a')).toBe(true);
		expect(await screen.findByText('455 g')).toBeTruthy();
	});

	it('says the wall could not load when an answer makes no sense', async () => {
		fakeServer(({ path }) => (path === '/printer-connections' ? null : []));
		render(Page);
		expect((await screen.findByRole('alert')).textContent).toContain('Could not load the wall.');
	});

	it('stops its refresh and its clock when it closes', async () => {
		vi.useFakeTimers();
		serve([dryer]);
		const { unmount } = render(Page);
		await vi.advanceTimersByTimeAsync(0);
		expect(vi.getTimerCount()).toBeGreaterThan(0);
		unmount();
		expect(vi.getTimerCount()).toBe(0);
	});
});
