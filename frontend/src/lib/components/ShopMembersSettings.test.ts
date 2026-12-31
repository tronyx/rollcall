// @vitest-environment jsdom
// Settings › Shop › People: who the shop is shared with, as staff or a
// viewer. Someone is invited by username, joins once they accept, and is
// taken out again; an invite that waits can be taken back.
import { render, screen, waitFor, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { describe, expect, it } from 'vitest';
import { fakeServer } from '#lib/testing/server.ts';
import ShopMembersSettings from './ShopMembersSettings.svelte';

const sam = { user_id: 'u2', username: 'sam', role: 'staff', created_at: '2026-12-20T10:00:00Z' };
const val = {
	user_id: 'u3',
	username: 'val',
	role: 'viewer',
	created_at: '2026-12-21T10:00:00Z',
	expires_at: '2027-01-04T10:00:00Z'
};

describe('the People card', () => {
	it('lists the members, invites one, takes the invite back and takes a member out', async () => {
		const asked = fakeServer(({ method, path }) => {
			if (method === 'POST' && path === '/orders/invites') return { status: 201, body: val };
			if (method === 'DELETE') return { status: 204, body: null };
			if (path === '/orders/invites') return [];
			return [sam];
		});
		render(ShopMembersSettings);
		const card = await screen.findByRole('region', { name: 'People' });
		expect(await within(card).findByText('sam')).toBeTruthy();
		expect(card.textContent).toContain('Staff');

		const user = userEvent.setup();
		await user.type(within(card).getByLabelText('Username'), 'val');
		await user.selectOptions(within(card).getByLabelText('Role'), 'viewer');
		await user.click(within(card).getByRole('button', { name: 'Invite' }));
		const invited = await within(card).findByRole('list', { name: 'Invited' });
		expect(within(invited).getByText('val')).toBeTruthy();
		expect(invited.textContent).toContain('waits for an answer');
		expect(asked.find((a) => a.method === 'POST')?.body).toEqual({
			username: 'val',
			role: 'viewer'
		});

		await user.click(within(card).getByRole('button', { name: 'Cancel the invite to val' }));
		await waitFor(() => expect(within(card).queryByRole('list', { name: 'Invited' })).toBeNull());
		expect(asked.some((a) => a.method === 'DELETE' && a.path === '/orders/invites/u3')).toBe(true);

		await user.click(within(card).getAllByRole('button', { name: 'Remove' })[0]);
		await user.click(within(card).getByRole('button', { name: 'Remove sam' }));
		await waitFor(() => expect(within(card).queryByText('sam')).toBeNull());
		expect(asked.some((a) => a.method === 'DELETE' && a.path === '/orders/members/u2')).toBe(true);
	});
});
