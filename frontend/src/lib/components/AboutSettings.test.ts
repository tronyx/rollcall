// @vitest-environment jsdom
import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { About, UpdateStatus } from '#lib/api/types.ts';
import { makeUser } from '#lib/testing/fixtures.ts';
import { fakeServer } from '#lib/testing/server.ts';
import { session } from '#lib/state/session.svelte.ts';
import { whatsNew } from '#lib/state/whatsNew.svelte.ts';
import AboutSettings from './AboutSettings.svelte';

const about = (over: Partial<About> = {}): About => ({
	version: '0.2.0',
	commit: 'c703b97',
	commit_url: 'https://github.com/tronyx/rollcall/commit/c703b97',
	channel: 'preview',
	image_tags: ['develop'],
	repository_url: 'https://github.com/tronyx/rollcall',
	changelog_url: 'https://github.com/tronyx/rollcall/blob/main/CHANGELOG.md',
	docs_url: 'https://docs.rollcallapp.dev/',
	license: 'AGPL-3.0-or-later',
	hosted: false,
	details: null,
	...over
});

const status = (over: Partial<UpdateStatus> = {}): UpdateStatus => ({
	version: '0.2.0',
	commit: 'c703b97',
	channel: 'develop',
	checking: true,
	checked_at: '2026-12-06T14:00:00Z',
	error: null,
	newer: null,
	latest_release: {
		version: '0.2.0',
		published_at: '2026-12-06T13:50:00Z',
		url: 'https://github.com/tronyx/rollcall/releases/tag/v0.2.0'
	},
	release_newer: false,
	...over
});

afterEach(() => {
	vi.unstubAllGlobals();
	session.user = null;
});

describe('Settings › About', () => {
	it('shows a member the version, tags and links, and asks nothing about updates', async () => {
		session.user = makeUser('member');
		const asked = fakeServer(() => about());
		render(AboutSettings);
		expect(await screen.findByText('0.2.0')).toBeTruthy();
		expect(screen.getByText(':develop')).toBeTruthy();
		expect(screen.getByRole('link', { name: 'c703b97' }).getAttribute('href')).toContain(
			'/commit/'
		);
		expect(screen.getByRole('link', { name: 'GitHub repository' })).toBeTruthy();
		expect(screen.getByRole('link', { name: 'Website' }).getAttribute('href')).toBe(
			'https://rollcallapp.dev'
		);
		expect(screen.queryByRole('button', { name: 'Check for updates' })).toBeNull();
		expect(asked.map((a) => a.path)).toEqual(['/about']);
	});

	it('shows the ways to support Rollcall', async () => {
		session.user = makeUser('member');
		fakeServer(() => about());
		render(AboutSettings);
		const sponsors = await screen.findByRole('link', { name: 'GitHub Sponsors' });
		expect(sponsors.getAttribute('href')).toBe('https://github.com/sponsors/tronyx');
		expect(screen.getByRole('link', { name: 'Ko-fi' }).getAttribute('href')).toBe(
			'https://ko-fi.com/tronyx'
		);
	});

	it('Changelog opens the changelog window', async () => {
		session.user = makeUser('member');
		fakeServer(() => about());
		render(AboutSettings);
		await fireEvent.click(await screen.findByRole('button', { name: 'Changelog' }));
		expect(whatsNew.open).toBe(true);
		expect(whatsNew.mode).toBe('all');
		whatsNew.open = false;
	});

	it('lets an admin check for updates and shows what was found', async () => {
		session.user = makeUser('admin');
		const asked = fakeServer((a) => {
			if (a.path === '/about')
				return about({
					details: {
						install: 'docker',
						platform: 'linux x86_64',
						database: 'PostgreSQL',
						database_version: '18.1',
						started_at: '2026-12-06T13:00:00Z',
						software: [{ name: 'Rust', version: '1.94.0' }]
					}
				});
			if (a.method === 'POST')
				return status({
					newer: {
						commit: 'abc1234',
						changes: 3,
						published_at: null,
						url: 'https://github.com/tronyx/rollcall/compare/c703b97...develop-build'
					}
				});
			return status();
		});
		render(AboutSettings);
		// Opening About looks on its own, with no click.
		expect(await screen.findByText(/A newer preview is out with 3 changes/)).toBeTruthy();
		expect(asked.filter((a) => a.method === 'POST' && a.path === '/update/check')).toHaveLength(1);
		expect(screen.getByText('PostgreSQL 18.1')).toBeTruthy();
		expect(screen.getByText('1.94.0')).toBeTruthy();
		expect(screen.getByText('Svelte')).toBeTruthy();
		// The button still looks again.
		await fireEvent.click(screen.getByRole('button', { name: 'Check for updates' }));
		await waitFor(() =>
			expect(asked.filter((a) => a.method === 'POST' && a.path === '/update/check')).toHaveLength(2)
		);
	});

	it('keeps what was known when the check on opening fails', async () => {
		session.user = makeUser('admin');
		fakeServer((a) => {
			if (a.path === '/about') return about();
			if (a.method === 'POST') throw new Error('offline');
			return status();
		});
		render(AboutSettings);
		expect(await screen.findByText('This is the newest build.')).toBeTruthy();
		expect(screen.queryByText(/could not be started/)).toBeNull();
		expect(screen.getByRole('button', { name: 'Check for updates' })).toBeTruthy();
	});
});
