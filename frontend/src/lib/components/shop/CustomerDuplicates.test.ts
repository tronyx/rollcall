// @vitest-environment jsdom
// On a customer's page: others who may be the same person, to merge into
// this one or to say they aren't.
import { render, screen, waitFor, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { fakeServer } from '#lib/testing/server.ts';
import CustomerDuplicates from './CustomerDuplicates.svelte';

vi.mock('$app/paths', () => ({ resolve: (p: string) => p, asset: (p: string) => p }));

function person(id: string, name: string, over: Record<string, unknown> = {}) {
	return {
		id,
		name,
		kind: 'person' as const,
		company: null,
		payment_days: null,
		tags: [] as string[],
		tax: {
			status: 'taxable' as const,
			exempt_reason: null,
			exempt_region: null,
			exempt_certificate: null,
			exempt_until: null,
			tax_id: null
		},
		email: null,
		phone: null,
		notes: null,
		addresses: [],
		created_at: '2026-12-01T10:00:00Z',
		archived_at: null,
		order_count: 0,
		open_orders: 0,
		last_ordered_on: null,
		spent: {},
		paid: {},
		owed: {},
		...over
	};
}

const sam = person('c1', 'Sam Lee', { email: 'sam@example.com', phone: '555-0142' });
const samuel = person('c2', 'Samuel Lee', {
	email: 'SAM@example.com',
	order_count: 3,
	addresses: [{ id: 'a9' }]
});

describe('possible duplicates of a customer', () => {
	afterEach(() => vi.unstubAllGlobals());

	it("asks for those with this one's email, phone or name, and merges one in", async () => {
		const merged = { ...sam, order_count: 3 };
		const asked = fakeServer(({ method, path }) => {
			if (path.startsWith('/customers/matches')) return [{ customer: samuel, on: ['email'] }];
			if (method === 'POST' && path === '/customers/c1/merge') return merged;
			return {};
		});
		const onmerged = vi.fn();
		render(CustomerDuplicates, { customer: sam, write: true, onmerged });
		const user = userEvent.setup();
		const box = await screen.findByRole('region', { name: 'May be the same person' });
		const ask = asked.find((a) => a.path.startsWith('/customers/matches'))!.path;
		expect(ask).toContain('except=c1');
		expect(ask).toContain('email=sam%40example.com');
		expect(ask).toContain('phone=555-0142');
		expect(within(box).getByText(/same email/)).toBeTruthy();
		await user.click(within(box).getByRole('button', { name: 'Merge into Sam Lee' }));
		// It says what happens, and that it can't be undone, before doing it.
		const confirm = within(box).getByRole('group');
		expect(within(confirm).getByText(/3 orders and 1 address move to Sam Lee/)).toBeTruthy();
		expect(within(confirm).getByText(/can't be undone/)).toBeTruthy();
		await user.click(within(confirm).getByRole('button', { name: 'Merge' }));
		await waitFor(() => expect(onmerged).toHaveBeenCalledWith(merged));
		expect(asked.find((a) => a.path === '/customers/c1/merge')?.body).toEqual({ from: 'c2' });
	});

	it('leaves one out once they are said not to be the same', async () => {
		const asked = fakeServer(({ path }) => {
			if (path.startsWith('/customers/matches')) return [{ customer: samuel, on: ['email'] }];
			return { status: 204, body: null };
		});
		render(CustomerDuplicates, { customer: sam, write: true, onmerged: vi.fn() });
		const user = userEvent.setup();
		const box = await screen.findByRole('region', { name: 'May be the same person' });
		await user.click(within(box).getByRole('button', { name: 'Not the same' }));
		await waitFor(() =>
			expect(screen.queryByRole('region', { name: 'May be the same person' })).toBeNull()
		);
		expect(asked.find((a) => a.path === '/customers/c1/not-same')?.body).toEqual({ other: 'c2' });
	});

	it('shows a viewer who they are, with nothing to do', async () => {
		fakeServer(() => [{ customer: samuel, on: ['email'] }]);
		render(CustomerDuplicates, { customer: sam, write: false, onmerged: vi.fn() });
		expect(await screen.findByRole('region', { name: 'May be the same person' })).toBeTruthy();
		expect(screen.queryByRole('button', { name: /Merge/ })).toBeNull();
	});
});
