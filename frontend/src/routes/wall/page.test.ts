// @vitest-environment jsdom
import { cleanup, render, screen } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { Dryer } from '#lib/api/types.ts';
import { makeSpool } from '#lib/testing/fixtures.ts';
import { fakeServer } from '#lib/testing/server.ts';

vi.mock('$app/paths', () => ({ resolve: (p: string) => p, asset: (p: string) => p }));

const { default: Page } = await import('./+page.svelte');
const { resetServerClock } = await import('#lib/state/serverClock.ts');
const { hosting } = await import('#lib/state/hosting.svelte.ts');
const { HOSTED_PRINTERS } = await import('#lib/util/hosted.ts');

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
	hosting.hosted = false;
	resetServerClock();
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

	it('invites connecting a printer when there are none', async () => {
		serve([]);
		render(Page);
		expect(await screen.findByText(/and its slots show here/)).toBeTruthy();
		expect(screen.getByRole('link', { name: 'Printers page' })).toBeTruthy();
		expect(screen.queryByText(HOSTED_PRINTERS)).toBeNull();
	});

	it('says how printers connect on a hosted Rollcall, with nothing to connect here', async () => {
		hosting.hosted = true;
		serve([]);
		render(Page);
		expect(await screen.findByText(HOSTED_PRINTERS)).toBeTruthy();
		expect(screen.queryByText(/and its slots show here/)).toBeNull();
		expect(screen.queryByRole('link', { name: 'Printers page' })).toBeNull();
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
	it("counts down by the server's clock when the device's is an hour behind", async () => {
		const ahead = 60 * 60_000;
		// Two hours planned, half a minute short of 30 minutes ago by the device.
		const startedAt = new Date(Date.now() - 29.5 * 60_000).toISOString();
		const timed = {
			...dryer,
			drying: [
				{
					...dryer.drying[0],
					planned_min: 120,
					started_at: startedAt,
					ends_at: new Date(Date.parse(startedAt) + 120 * 60_000).toISOString()
				}
			]
		} as unknown as Dryer;
		fakeServer(({ path }) => {
			if (path === '/time') return { now: new Date(Date.now() + ahead).toISOString() };
			if (path === '/dryers') return [timed];
			if (path === '/spools/spool-a')
				return { status: 200, body: makeSpool({ id: 'spool-a', remaining_weight_g: 455 }) };
			return [];
		});
		render(Page);
		// By the device it would be 1 h 30 min left; by the server, 30 min.
		expect(await screen.findByText('30 min left')).toBeTruthy();
		expect(screen.queryByText('1 h 30 min left')).toBeNull();
	});
});
