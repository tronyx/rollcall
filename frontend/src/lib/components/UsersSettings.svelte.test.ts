// @vitest-environment jsdom
import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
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
			: {
					registration_enabled: false,
					local_network_for_all: false,
					customer_links: a.method === 'PUT',
					storage_quota_mb: null
				}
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

describe('Settings › Accounts: links for customers', () => {
	it('is off until it’s ticked', async () => {
		const asked = server();
		render(UsersSettings);
		const box = (await screen.findByRole('checkbox', {
			name: /send customers a link/
		})) as HTMLInputElement;
		expect(box.checked).toBe(false);

		await fireEvent.click(box);
		await waitFor(() => expect(box.disabled).toBe(false));
		expect(box.checked).toBe(true);
		expect(asked.at(-1)?.body).toEqual({ customer_links: true });
	});
});
