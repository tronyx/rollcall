// @vitest-environment jsdom
// The order page's card with the link a quote's customer accepts it with.
import { render, screen, waitFor } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { afterEach, expect, it, vi } from 'vitest';
import type { Order, QuoteLink as Link } from '#lib/api/types.ts';
import { fakeServer, refusal } from '#lib/testing/server.ts';
import QuoteLink from './QuoteLink.svelte';

vi.mock('$app/paths', () => ({ resolve: (p: string) => p, asset: (p: string) => p }));
vi.mock('#lib/util/invoicePdf.ts', async (real) => ({
	...(await real<object>()),
	invoicePdf: async () => ({}),
	pdfBase64: () => 'UERG'
}));

const AT = '2026-12-30T10:00:00Z';
const link = (l: Partial<Link> = {}): Link => ({
	state: 'open',
	created_at: AT,
	expires_at: '2027-01-29T10:00:00Z',
	accepted_at: null,
	accepted_name: null,
	changed: false,
	document_id: 'd1',
	...l
});
const order = (o: Record<string, unknown> = {}) =>
	({
		id: 'o1',
		status: 'quote',
		version: 7,
		archived_at: null,
		quote_link: null,
		...o
	}) as unknown as Order;

afterEach(() => vi.unstubAllGlobals());

function show(
	o: Order,
	props: Record<string, unknown> = {},
	enabled = true,
	broken = '',
	origin: string | null = null
) {
	const asked = fakeServer(({ path, method }) => {
		if (path === broken) return refusal(500, 'internal', 'It broke.');
		if (path === '/orders/quote-links') return { enabled, origin };
		if (path === '/orders/o1/quote-link')
			return method === 'POST'
				? { status: 200, body: { token: 'abc123', order: order({ quote_link: link() }) } }
				: { status: 200, body: order() };
		return {};
	});
	const onchanged = vi.fn();
	const all = { order: o, methods: [], write: true, dirty: false, onchanged, ...props };
	const { rerender } = render(QuoteLink, all);
	// The page hands the changed order back.
	onchanged.mockImplementation((n: Order) => rerender({ ...all, order: n }));
	return { asked, onchanged };
}

it('makes a link from the order as it is, shows it once and stops it', async () => {
	const { asked, onchanged } = show(order());
	await userEvent.click(await screen.findByRole('button', { name: 'Make a link' }));
	const url = `${location.origin}/quote#abc123`;
	expect(await screen.findByText(url)).toBeTruthy();
	expect(screen.getByText(/only works on your own network/)).toBeTruthy();
	expect(asked.find((a) => a.method === 'POST')?.body).toEqual({ version: 7, pdf: 'UERG' });
	expect(screen.getByRole('button', { name: 'Copy link' })).toBeTruthy();

	await userEvent.click(screen.getByRole('button', { name: 'Stop the link' }));
	await waitFor(() => expect(onchanged).toHaveBeenCalledTimes(2));
	expect(await screen.findByRole('button', { name: 'Make a link' })).toBeTruthy();
	expect(screen.queryByText(url)).toBeNull();
});

it('starts at the public address when there is one, and says when it can’t be reached', async () => {
	show(order(), {}, true, '', 'https://rollcall.example.com');
	await userEvent.click(await screen.findByRole('button', { name: 'Make a link' }));
	expect(await screen.findByText('https://rollcall.example.com/quote#abc123')).toBeTruthy();
	expect(screen.queryByText(/only works on your own network/)).toBeNull();
});

it('doesn’t make one from a PDF that would miss the shop’s details', async () => {
	const { asked } = show(order(), {}, true, '/orders/invoice');
	await userEvent.click(await screen.findByRole('button', { name: 'Make a link' }));
	expect((await screen.findByRole('alert')).textContent).toContain('Something went wrong');
	expect(asked.some((a) => a.method === 'POST')).toBe(false);
});

it('waits for changes to be saved', async () => {
	show(order(), { dirty: true });
	const b = (await screen.findByRole('button', { name: 'Make a link' })) as HTMLButtonElement;
	expect(b.disabled).toBe(true);
	expect(screen.getByText('Save your changes first.')).toBeTruthy();
});

it('a link made before can’t be shown, only stopped or replaced', async () => {
	show(order({ quote_link: link() }));
	expect(await screen.findByRole('button', { name: 'Make a new link' })).toBeTruthy();
	expect(screen.getByText('Waiting for them to accept.')).toBeTruthy();
	expect(screen.queryByRole('button', { name: 'Copy link' })).toBeNull();
});

it('says who accepted, and when the quote changed after', async () => {
	const accepted = { state: 'accepted', accepted_name: 'Pat Doe', accepted_at: AT } as const;
	show(order({ quote_link: link(accepted) }));
	expect(await screen.findByText('Pat Doe')).toBeTruthy();
	expect(screen.getByText(/Confirm the order when/)).toBeTruthy();
	expect(screen.queryByRole('button')).toBeNull();
});

it('asks for a new link once an accepted quote changed', async () => {
	show(order({ quote_link: link({ state: 'accepted', accepted_name: 'Pat', changed: true }) }));
	expect(await screen.findByRole('button', { name: 'Make a new link' })).toBeTruthy();
	expect(screen.getByText(/has changed since they accepted/)).toBeTruthy();
});

it.each([
	['when links are off', order(), {}, false],
	['to someone who only looks', order(), { write: false }, true],
	['on a confirmed order', order({ status: 'confirmed' }), {}, true]
])('offers nothing %s', async (_, o, props, enabled) => {
	const { asked } = show(o, props, enabled);
	await waitFor(() => expect(asked.length).toBe(1));
	await new Promise((r) => setTimeout(r));
	expect(screen.queryByRole('region')).toBeNull();
});
