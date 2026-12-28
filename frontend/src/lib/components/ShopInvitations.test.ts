// @vitest-environment jsdom
// Settings › Shop › Invites: the invites into other shops sent to this
// login, accepted or declined. Nothing shows when there are none.
import { render, screen, waitFor, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { describe, expect, it } from 'vitest';
import { fakeServer } from '#lib/testing/server.ts';
import { prefs } from '#lib/state/prefs.svelte.ts';
import ShopInvitations from './ShopInvitations.svelte';

const from = (owner_id: string, owner_name: string, role = 'staff') => ({
	owner_id,
	owner_name,
	role,
	created_at: '2026-12-20T10:00:00Z',
	expires_at: '2027-01-03T10:00:00Z'
});

describe('the Invites card', () => {
	it('shows nothing without an invite', async () => {
		const asked = fakeServer(() => []);
		const { container } = render(ShopInvitations);
		await waitFor(() => expect(asked.some((a) => a.path === '/orders/shop/invites')).toBe(true));
		expect(container.textContent?.trim()).toBe('');
	});

	it('declines one invite and accepts another, then works in that shop', async () => {
		const asked = fakeServer(({ method, path }) => {
			if (path === '/orders/shop/invites')
				return [from('a1', 'alice'), from('b1', 'bob', 'viewer')];
			if (method === 'DELETE') return { status: 204, body: null };
			if (method === 'POST') return { owner_id: 'a1', owner_name: 'alice', role: 'staff' };
			if (path === '/orders/shop') return { owner_id: 'a1', owner_name: 'alice', role: 'staff' };
			if (path === '/orders/settings') return { enabled: true };
			return {};
		});
		render(ShopInvitations);
		const card = await screen.findByRole('region', { name: 'Invites' });
		const text = () => card.textContent?.replace(/\s+/g, ' ');
		expect(text()).toContain('alice invites you into their shop as staff.');
		expect(text()).toContain('bob invites you into their shop as a viewer.');

		const user = userEvent.setup();
		await user.click(within(card).getByRole('button', { name: "Decline bob's invite" }));
		await waitFor(() => expect(card.textContent).not.toContain('bob'));
		expect(asked.some((a) => a.method === 'DELETE' && a.path === '/orders/shop/invites/b1')).toBe(
			true
		);

		await user.click(within(card).getByRole('button', { name: "Accept alice's invite" }));
		await waitFor(() => expect(prefs.shop?.owner_name).toBe('alice'));
		expect(
			asked.some((a) => a.method === 'POST' && a.path === '/orders/shop/invites/a1/accept')
		).toBe(true);
		await waitFor(() => expect(screen.queryByRole('region', { name: 'Invites' })).toBeNull());
	});
});
