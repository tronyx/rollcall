// @vitest-environment jsdom
// Settings › Shop for a member of someone's shop: whose it is, and leaving
// it to be back in their own.
import { render, screen, waitFor, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { describe, expect, it } from 'vitest';
import { fakeServer } from '#lib/testing/server.ts';
import { prefs } from '#lib/state/prefs.svelte.ts';
import ShopMembership from './ShopMembership.svelte';

describe('the member card', () => {
	it('says whose shop it is, and leaves it after a confirmation', async () => {
		const asked = fakeServer(({ method, path }) => {
			if (method === 'DELETE') return { status: 204, body: null };
			if (path === '/orders/shop') return { owner_id: 'u2', owner_name: 'sam', role: 'owner' };
			if (path === '/orders/settings') return { enabled: false };
			return {};
		});
		render(ShopMembership, {
			props: { shop: { owner_id: 'u1', owner_name: 'alice', role: 'staff' } }
		});
		const card = screen.getByRole('region', { name: 'Your shop' });
		expect(card.textContent?.replace(/\s+/g, ' ')).toContain(
			"You work in alice's shop as staff. alice sets it up."
		);

		const user = userEvent.setup();
		await user.click(within(card).getByRole('button', { name: 'Leave the shop' }));
		expect(asked.some((a) => a.method === 'DELETE')).toBe(false);
		await user.click(within(card).getByRole('button', { name: 'Leave the shop' }));
		await waitFor(() => expect(prefs.shop?.role).toBe('owner'));
		expect(asked.some((a) => a.method === 'DELETE' && a.path === '/orders/shop')).toBe(true);
	});
});
