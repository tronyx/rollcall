// @vitest-environment jsdom
import { render, screen } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { afterEach, expect, it, vi } from 'vitest';
import { fakeServer, refusal } from '#lib/testing/server.ts';
import WooSettings from './WooSettings.svelte';

const off = {
	store_url: null,
	store_name: null,
	key_ending: null,
	connected: false,
	auto_sync: false,
	synced_at: null,
	last_error: null
};
const on = {
	...off,
	store_url: 'https://shop.example.com',
	store_name: "Sam's Store",
	key_ending: 'abc1234',
	connected: true,
	auto_sync: true
};

afterEach(() => vi.unstubAllGlobals());

it('connects a store, says why when it refuses, and reads it', async () => {
	let refuse = true;
	const asked = fakeServer(({ method, path }) => {
		if (path.endsWith('/sync')) return { status: 200, body: { added: 2, updated: 0, status: on } };
		if (method === 'GET') return off;
		return refuse ? refusal(400, 'bad_request', 'Your store refused the key.') : on;
	});
	render(WooSettings, {});
	const user = userEvent.setup();
	await user.type(await screen.findByLabelText('Store address'), 'shop.example.com');
	await user.type(screen.getByLabelText('Consumer key'), 'ck_1');
	await user.type(screen.getByLabelText('Consumer secret'), 'cs_1');
	await user.click(screen.getByRole('button', { name: 'Connect' }));
	expect((await screen.findByRole('alert')).textContent).toBe('Your store refused the key.');
	// What was typed is still there to mend.
	expect((screen.getByLabelText('Consumer key') as HTMLInputElement).value).toBe('ck_1');
	refuse = false;
	await user.click(screen.getByRole('button', { name: 'Connect' }));
	expect(await screen.findByText("Sam's Store")).toBeTruthy();
	expect(asked.at(-1)?.body).toEqual({
		store_url: 'shop.example.com',
		consumer_key: 'ck_1',
		consumer_secret: 'cs_1',
		auto_sync: true
	});
	expect(screen.queryByLabelText('Consumer secret')).toBeNull();
	await user.click(screen.getByRole('button', { name: 'Read orders now' }));
	expect(await screen.findByText('2 new orders')).toBeTruthy();
});

it('turns the schedule off without the key, and says how a read failed', async () => {
	const failed = { ...on, last_error: "Couldn't reach your store." };
	const asked = fakeServer(({ method, path, body }) => {
		if (path.endsWith('/sync')) return refusal(400, 'bad_request', "Couldn't reach your store.");
		if (method === 'PUT') return { ...on, auto_sync: (body as typeof on).auto_sync };
		return asked.some((a) => a.path.endsWith('/sync')) ? failed : on;
	});
	render(WooSettings, {});
	const user = userEvent.setup();
	await user.click(await screen.findByLabelText('Every 15 minutes'));
	expect(asked.at(-1)?.body).toEqual({ store_url: on.store_url, auto_sync: false });
	await user.click(screen.getByRole('button', { name: 'Read orders now' }));
	expect(await screen.findAllByText("Couldn't reach your store.")).toHaveLength(1);
});
