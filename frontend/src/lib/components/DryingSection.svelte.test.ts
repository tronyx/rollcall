// @vitest-environment jsdom
import { render, screen, waitFor } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { makeSpool } from '#lib/testing/fixtures.ts';
import { fakeServer } from '#lib/testing/server.ts';
import { resetServerClock } from '#lib/state/serverClock.ts';
import DryingSection from './DryingSection.svelte';

afterEach(() => {
	vi.unstubAllGlobals();
	resetServerClock();
});

describe('DryingSection', () => {
	it("counts down by the server's clock when the device's is an hour behind", async () => {
		const ahead = 60 * 60_000;
		// Two hours planned, half a minute short of 30 minutes ago by the device.
		const startedAt = new Date(Date.now() - 29.5 * 60_000).toISOString();
		const run = {
			id: 'run',
			spool_id: 'spool-a',
			spool_name: 'Black PLA',
			batch_id: 'b1',
			dryer_id: null,
			dryer_name: null,
			slot: null,
			temperature_c: 50,
			planned_min: 120,
			started_at: startedAt,
			ends_at: new Date(Date.parse(startedAt) + 120 * 60_000).toISOString(),
			ended_at: null,
			ended_by: null,
			note: null
		};
		fakeServer(({ path }) => {
			if (path === '/time') return { now: new Date(Date.now() + ahead).toISOString() };
			if (path === '/spools/spool-a/drying')
				return { sessions: [run], suggested: { temperature_c: null, planned_min: null } };
			return [];
		});
		render(DryingSection, {
			spool: makeSpool({ id: 'spool-a', status: 'drying' }),
			card: '',
			onchanged: () => {}
		});
		// By the device it would be 1 h 30 min left; by the server, 30 min.
		expect(await screen.findByText(/· 30 min left$/)).toBeTruthy();
	});

	it("doesn't sync the clock again when the same run is read again", async () => {
		const startedAt = new Date(Date.now() - 10 * 60_000).toISOString();
		const run = {
			id: 'run',
			spool_id: 'spool-a',
			spool_name: 'Black PLA',
			batch_id: 'b1',
			dryer_id: null,
			dryer_name: null,
			slot: null,
			temperature_c: 50,
			planned_min: 120,
			started_at: startedAt,
			ends_at: new Date(Date.parse(startedAt) + 120 * 60_000).toISOString(),
			ended_at: null,
			ended_by: null,
			note: null
		};
		const asked = fakeServer(({ path }) => {
			if (path === '/time') return { now: new Date().toISOString() };
			if (path === '/spools/spool-a/drying')
				return { sessions: [{ ...run }], suggested: { temperature_c: null, planned_min: null } };
			return [];
		});
		const count = (p: string) => asked.filter((a) => a.path === p).length;
		const props = $state({
			spool: makeSpool({ id: 'spool-a', status: 'drying', last_dried_at: null }),
			card: '',
			onchanged: () => {}
		});
		render(DryingSection, { props });
		await waitFor(() => expect(count('/time')).toBe(3));
		// The spool changed elsewhere: its runs are read again, the same one running.
		props.spool = { ...props.spool, last_dried_at: new Date().toISOString() };
		await waitFor(() => expect(count('/spools/spool-a/drying')).toBe(2));
		await new Promise((r) => setTimeout(r, 50));
		expect(count('/time')).toBe(3);
	});
});
