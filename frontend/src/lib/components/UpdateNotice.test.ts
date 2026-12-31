// @vitest-environment jsdom
import { render, screen } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { UpdateStatus } from '#lib/api/types.ts';
import { fakeServer } from '#lib/testing/server.ts';
import UpdateNotice from './UpdateNotice.svelte';

const status = (over: Partial<UpdateStatus> = {}): UpdateStatus => ({
	version: '0.2.0',
	commit: 'c703b97',
	channel: 'develop',
	checking: true,
	checked_at: '2026-12-06T14:00:00Z',
	error: null,
	newer: null,
	latest_release: null,
	release_newer: false,
	...over
});

afterEach(() => {
	vi.unstubAllGlobals();
	localStorage.clear();
});

describe('the update notice', () => {
	it('says nothing when this is the newest build', async () => {
		const asked = fakeServer(() => status());
		render(UpdateNotice);
		await vi.waitFor(() => expect(asked.length).toBe(1));
		expect(screen.queryByRole('status')).toBeNull();
	});

	it('counts the changes in a newer preview', async () => {
		fakeServer(() =>
			status({
				newer: { commit: 'abc1234', changes: 3, published_at: null, url: 'https://example.test/c' }
			})
		);
		render(UpdateNotice);
		expect(await screen.findByText('A newer Rollcall preview is out')).toBeTruthy();
		expect(screen.getByRole('status').textContent).toContain('with 3 changes');
	});

	it('says to run the new installer on Windows', async () => {
		const newer = {
			commit: 'abc1234',
			changes: 1,
			published_at: null,
			url: 'https://example.test/c'
		};
		fakeServer((a) =>
			a.path === '/about' ? { details: { install: 'windows' } } : status({ newer })
		);
		render(UpdateNotice);
		expect((await screen.findByRole('status')).textContent).toContain(
			'Download the new installer and run it.'
		);
	});

	it('names a release with a higher version', async () => {
		fakeServer(() =>
			status({
				channel: 'main',
				release_newer: true,
				latest_release: { version: '0.3.0', published_at: null, url: 'https://example.test/r' }
			})
		);
		render(UpdateNotice);
		expect(await screen.findByText('Rollcall 0.3.0 is out')).toBeTruthy();
	});
});
