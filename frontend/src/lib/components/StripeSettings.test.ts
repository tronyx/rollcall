// @vitest-environment jsdom
import { render, screen } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { afterEach, expect, it, vi } from 'vitest';
import { fakeServer, refusal } from '#lib/testing/server.ts';
import StripeSettings from './StripeSettings.svelte';

const off = {
	connected: false,
	live: false,
	key_ending: null as string | null,
	open_links: 0,
	checked_at: null,
	last_error: null
};
const on = { ...off, connected: true, key_ending: 'wxyz', open_links: 1 };

afterEach(() => vi.unstubAllGlobals());

it('connects with a key, and says when it is a test one', async () => {
	let refuse = true;
	const asked = fakeServer(({ method }) => {
		if (method !== 'PUT') return off;
		return refuse ? refusal(400, 'validation', 'Make a restricted key instead.') : on;
	});
	const user = userEvent.setup();
	render(StripeSettings);
	const key = await screen.findByLabelText('Restricted key');
	expect(key.getAttribute('type')).toBe('password');
	await user.type(key, 'made_up');
	await user.click(screen.getByRole('button', { name: 'Connect' }));
	expect((await screen.findByRole('alert')).textContent).toContain('restricted key instead');

	refuse = false;
	await user.click(screen.getByRole('button', { name: 'Connect' }));
	expect(await screen.findByText(/its links take test cards/)).toBeTruthy();
	expect(screen.getByText(/1 link is waiting/)).toBeTruthy();
	expect(screen.queryByLabelText('Restricted key')).toBeNull();
	expect(asked.at(-1)?.body).toEqual({ secret_key: 'made_up' });
});

it('removes the key, and asks again when a link stays open', async () => {
	let gone = false;
	const asked = fakeServer(({ method, path }) => {
		if (method !== 'DELETE') return gone ? off : on;
		if (!path.includes('anyway'))
			return refusal(400, 'validation', "An open link couldn't be closed.");
		gone = true;
		return { status: 204, body: null };
	});
	const user = userEvent.setup();
	render(StripeSettings);
	await user.click(await screen.findByRole('button', { name: 'Remove' }));
	await user.click(screen.getByRole('button', { name: 'Remove' }));
	expect((await screen.findByRole('alert')).textContent).toContain("couldn't be closed");
	await user.click(screen.getByRole('button', { name: 'Remove anyway' }));
	expect(await screen.findByLabelText('Restricted key')).toBeTruthy();
	expect(asked.filter((a) => a.method === 'DELETE')).toHaveLength(2);
});
