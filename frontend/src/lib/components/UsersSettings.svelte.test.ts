// @vitest-environment jsdom
import { render, screen } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { fakeServer } from '#lib/testing/server.ts';
import { hosting } from '#lib/state/hosting.svelte.ts';
import { HOSTED_LOCAL_OFF } from '#lib/util/hosted.ts';
import UsersSettings from './UsersSettings.svelte';

afterEach(() => {
	vi.unstubAllGlobals();
	hosting.hosted = false;
});

const SWITCH = 'Let everyone connect to addresses on the local network';

function server() {
	return fakeServer((a) =>
		a.path === '/users'
			? []
			: { registration_enabled: false, local_network_for_all: false, storage_quota_mb: null }
	);
}

describe('Settings › Accounts: local network addresses', () => {
	it('has the switch for everyone when not hosted', async () => {
		server();
		render(UsersSettings);

		expect(await screen.findByRole('checkbox', { name: new RegExp(SWITCH) })).toBeTruthy();
		expect(screen.queryByText(HOSTED_LOCAL_OFF)).toBeNull();
	});

	it('has a line in place of the switch when hosted', async () => {
		hosting.hosted = true;
		server();
		render(UsersSettings);

		expect(await screen.findByText(HOSTED_LOCAL_OFF)).toBeTruthy();
		expect(screen.queryByRole('checkbox', { name: new RegExp(SWITCH) })).toBeNull();
		// The other settings stay.
		expect(
			screen.getByRole('checkbox', { name: /Let people create their own accounts/ })
		).toBeTruthy();
	});
});
