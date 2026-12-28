// @vitest-environment jsdom
// Settings › Shop › People: who the shop is shared with, as staff or a
// viewer, added by username and taken out again.
import { render, screen, waitFor, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { describe, expect, it } from 'vitest';
import { fakeServer } from '#lib/testing/server.ts';
import ShopMembersSettings from './ShopMembersSettings.svelte';

const sam = { user_id: 'u2', username: 'sam', role: 'staff', created_at: '2026-12-20T10:00:00Z' };
const val = { user_id: 'u3', username: 'val', role: 'viewer', created_at: '2026-12-21T10:00:00Z' };

describe('the People card', () => {
	it('lists the members, adds one and takes one out', async () => {
		const asked = fakeServer(({ method, path }) => {
			if (method === 'POST' && path === '/orders/members') return { status: 201, body: val };
			if (method === 'DELETE') return { status: 204, body: null };
			return [sam];
		});
		render(ShopMembersSettings);
		const card = await screen.findByRole('region', { name: 'People' });
		expect(await within(card).findByText('sam')).toBeTruthy();
		expect(card.textContent).toContain('Staff');

		const user = userEvent.setup();
		await user.type(within(card).getByLabelText('Username'), 'val');
		await user.selectOptions(within(card).getByLabelText('Role'), 'viewer');
		await user.click(within(card).getByRole('button', { name: 'Add' }));
		expect(await within(card).findByText('val')).toBeTruthy();
		expect(asked.find((a) => a.method === 'POST')?.body).toEqual({
			username: 'val',
			role: 'viewer'
		});

		await user.click(within(card).getAllByRole('button', { name: 'Remove' })[0]);
		await user.click(within(card).getByRole('button', { name: 'Remove sam' }));
		await waitFor(() => expect(within(card).queryByText('sam')).toBeNull());
		expect(asked.some((a) => a.method === 'DELETE' && a.path === '/orders/members/u2')).toBe(true);
	});
});
