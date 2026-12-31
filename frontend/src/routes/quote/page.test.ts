// @vitest-environment jsdom
// The page a customer's link opens, for someone who isn't signed in.
import { render, screen } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { fakeServer, refusal } from '#lib/testing/server.ts';
import Page from './+page.svelte';

const at = vi.hoisted(() => ({ page: { url: new URL('http://x/quote#tok') } }));
vi.mock('$app/state', () => at);

const quote = {
	number: 12,
	customer_name: 'Pat',
	currency: 'USD',
	ordered_on: '2026-12-30',
	valid_until: '2027-01-15',
	items: [{ description: 'Vase', filament: 'Prusament PLA Red', quantity: 2, unit_price: 35 }],
	subtotal: 70,
	discount: 5,
	shipping: 5,
	tax: 0,
	tax_included: 0,
	total: 70,
	deposit: 35,
	note: 'Made in two weeks'
};
const open = {
	state: 'open',
	business_name: 'Alice Prints',
	business_details: null,
	logo: null,
	quote,
	has_pdf: true,
	accepted_at: null,
	accepted_name: null
};
const accepted = {
	...open,
	state: 'accepted',
	accepted_at: '2026-12-30T10:00:00Z',
	accepted_name: 'Pat Doe'
};
const none = { ...open, quote: null, has_pdf: false };

beforeEach(() => (at.page.url = new URL('http://x/quote#tok')));
afterEach(() => vi.unstubAllGlobals());

it('shows the quote and accepts it with a name', async () => {
	const asked = fakeServer(({ path }) => (path.endsWith('accept') ? accepted : open));
	render(Page);
	expect(await screen.findByRole('heading', { name: 'Quote 12' })).toBeTruthy();
	expect(screen.getByText('Alice Prints')).toBeTruthy();
	expect(screen.getByText(/2 × \$35.00 · Prusament PLA Red/)).toBeTruthy();
	expect(screen.getByText('Made in two weeks')).toBeTruthy();
	// Opening it accepts nothing.
	expect(asked.map((a) => a.path)).toEqual(['/customer/quote']);
	expect(asked[0].body).toEqual({ token: 'tok' });

	const button = screen.getByRole('button', { name: 'Accept the quote' });
	await userEvent.click(button);
	expect((await screen.findByRole('alert')).textContent).toContain('Type your name');
	expect(asked.length).toBe(1);

	await userEvent.type(screen.getByLabelText('Your full name'), ' Pat Doe ');
	await userEvent.click(button);
	expect(await screen.findByRole('heading', { name: 'Quote accepted' })).toBeTruthy();
	expect(asked.at(-1)?.body).toEqual({ token: 'tok', name: 'Pat Doe' });
	expect(screen.queryByRole('button', { name: 'Accept the quote' })).toBeNull();
});

it.each([
	['changed', 'This quote has changed since the link was sent.'],
	['expired', 'This link has expired.'],
	['closed', 'This quote is closed.']
])('says so when it’s %s', async (state, said) => {
	fakeServer(() => ({ ...none, state }));
	render(Page);
	expect(await screen.findByRole('heading', { name: said })).toBeTruthy();
	expect(screen.getByText(/Ask Alice Prints for a new link/)).toBeTruthy();
	expect(screen.queryByRole('button')).toBeNull();
});

it('says so when the quote changes as it’s being accepted', async () => {
	let changed = false;
	fakeServer(({ path }) => {
		if (path.endsWith('accept')) {
			changed = true;
			return refusal(409, 'conflict', 'Too late.');
		}
		return changed ? { ...none, state: 'changed' } : open;
	});
	render(Page);
	await userEvent.type(await screen.findByLabelText('Your full name'), 'Pat');
	await userEvent.click(screen.getByRole('button', { name: 'Accept the quote' }));
	expect(await screen.findByRole('heading', { name: /has changed/ })).toBeTruthy();
});

it('opens nothing for a stopped link, or without one', async () => {
	const asked = fakeServer(() => refusal(404, 'not_found', 'quote not found'));
	const { unmount } = render(Page);
	const said = { name: 'This link doesn’t open a quote.' };
	expect(await screen.findByRole('heading', said)).toBeTruthy();
	unmount();
	at.page.url = new URL('http://x/quote');
	render(Page);
	expect(await screen.findByRole('heading', said)).toBeTruthy();
	expect(asked.length).toBe(1);
});
