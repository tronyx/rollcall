// @vitest-environment jsdom
import { render, screen } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { expect, it, vi } from 'vitest';
import { fakeServer } from '#lib/testing/server.ts';
import EtsySettings from './EtsySettings.svelte';

vi.mock('$app/paths', () => ({ resolve: (p: string) => p, asset: (p: string) => p }));

const etsy = (over: Record<string, unknown> = {}) => ({
	keystring: 'abc123',
	has_secret: true,
	connected: true,
	shop_id: '555',
	shop_name: 'SamsPrints',
	auto_sync: false,
	synced_at: null,
	last_error: null,
	fee_pct: 6.5,
	fee_item: 0,
	...over
});

it("keeps Etsy's other fees, and none when emptied", async () => {
	const asked = fakeServer(({ method, body }) =>
		etsy(method === 'PUT' ? (body as Record<string, unknown>) : {})
	);
	render(EtsySettings, {});
	const pct = (await screen.findByLabelText('Percent of the order')) as HTMLInputElement;
	const item = screen.getByLabelText('For each item sold') as HTMLInputElement;
	expect([pct.value, item.value]).toEqual(['6.5', '']);
	const user = userEvent.setup();
	await user.clear(pct);
	await user.type(item, '0.2');
	await user.click(screen.getByRole('button', { name: 'Save fees' }));
	expect(await screen.findByText('Saved.')).toBeTruthy();
	// The schedule stays as it was.
	expect(asked.at(-1)?.body).toEqual({
		keystring: 'abc123',
		auto_sync: false,
		fee_pct: 0,
		fee_item: 0.2
	});
	expect([pct.value, item.value]).toEqual(['', '0.2']);
});

it('asks for the fees only once a shop is connected', async () => {
	fakeServer(() => etsy({ connected: false }));
	render(EtsySettings, {});
	expect(await screen.findByRole('button', { name: 'Connect to Etsy' })).toBeTruthy();
	expect(screen.queryByLabelText('Percent of the order')).toBeNull();
});
