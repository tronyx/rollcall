// @vitest-environment jsdom
// The order form's tax, once tax is turned on in Shop settings.
import { render, screen, waitFor, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { NewOrder, OrderTax, OrderTotals, TaxRate } from '#lib/api/types.ts';
import { type Asked, fakeServer as server, refusal } from '#lib/testing/server.ts';
import { session } from '#lib/state/session.svelte.ts';
import Page from './+page.svelte';

/** The filament the order needs, for its card: none unless a test says. */
const noFilament = { filaments: [], uncounted: [], more_colors: false };
const fakeServer = (answer: (asked: Asked) => unknown) =>
	server((a) => (/^\/orders\/[^/]+\/filament$/.test(a.path) ? noFilament : answer(a)));

vi.mock('$app/paths', () => ({ resolve: (p: string) => p, asset: (p: string) => p }));
vi.mock('$app/navigation', () => ({ goto: vi.fn(), beforeNavigate: vi.fn() }));
const where = vi.hoisted(() => ({
	params: { id: 'new' },
	url: new URL('http://rollcall.test/shop/orders/new')
}));
vi.mock('$app/state', () => ({ page: where }));
Element.prototype.scrollIntoView = () => {};

function rate(over: Partial<TaxRate> = {}): TaxRate {
	return {
		id: 'r1',
		name: 'Austin, TX',
		label: 'Sales tax',
		country: 'US',
		region: 'TX',
		postal_prefixes: ['787'],
		is_home: false,
		prices_include: false,
		shipping_taxed: true,
		round_each: false,
		checked_on: '2026-12-20',
		archived_at: null,
		parts: [{ name: 'Sales tax', rate: 8.25 }],
		total: 8.25,
		...over
	};
}

function copy(over: Partial<OrderTax> = {}): OrderTax {
	return {
		rate_id: 'r1',
		name: 'Austin, TX',
		label: 'Sales tax',
		source: 'saved',
		prices_include: false,
		shipping_taxed: true,
		round_each: false,
		country: 'US',
		region: 'TX',
		postal_code: '78701',
		parts: [{ name: 'Sales tax', rate: 8.25, taxable_amount: 23, tax_amount: 1.9 }],
		total_rate: 8.25,
		shipping_net: 5,
		shipping_tax: 0.41,
		untaxed_reason: null,
		untaxed_note: null,
		seller_tax_id: null,
		changed_by_hand: false,
		...over
	};
}

/** What the server's preview says for a body: 8.25% on 23.00 with a rate. */
function preview(body: NewOrder, over: Partial<OrderTotals> = {}): OrderTotals {
	const mode = body.tax_details?.mode ?? 'manual';
	const typed = Number(body.tax) || 0;
	const tax = mode === 'rate' ? 1.9 : mode === 'manual' ? typed : 0;
	return {
		subtotal: 20,
		discount: 2,
		shipping: 5,
		tax,
		tax_included: 0,
		total: 23 + tax,
		before_tax: 23,
		tax_mode: mode,
		tax_details: mode === 'rate' ? copy() : null,
		items: [{ taxable: true, discount_share: null, tax_amount: null }],
		suggestion: {
			rate: rate(),
			ties: [],
			message: null,
			untaxed_reason: null,
			untaxed_note: null,
			warning: null
		},
		...over
	};
}

function order(over: Record<string, unknown> = {}) {
	return {
		id: 'o1',
		number: 1,
		customer_id: null,
		customer_name: null,
		address_id: null,
		address: null,
		customer_details: { name: null, email: null, phone: null, address: null, copied_at: null },
		status: 'quote',
		source: null,
		external_ref: null,
		currency: 'USD',
		discount: 2,
		shipping: 5,
		tax: 1.9,
		tax_included: 0,
		tax_mode: 'rate',
		tax_collected_by: 'seller',
		tax_details: copy(),
		before_tax: 23,
		ordered_on: '2026-12-01',
		due_date: null,
		delivery_method: 'ship',
		paid_at: null,
		shipped_at: null,
		archived_at: null,
		carrier: null,
		tracking: null,
		notes: null,
		invoice_note: null,
		created_at: '2026-12-01T12:00:00Z',
		updated_at: '2026-12-01T12:00:00Z',
		version: 3,
		items: [
			{
				id: 'i1',
				description: 'Sign',
				model_id: null,
				model_name: null,
				filament_id: null,
				filament_name: null,
				color_hex: null,
				quantity: 2,
				unit_price: 10,
				notes: null,
				plates: 1,
				plates_printed: 0,
				printed: 0,
				printed_by_hand: 0,
				prints: [],
				taxable: true,
				discount_share: 2,
				tax_amount: 1.49
			}
		],
		subtotal: 20,
		total: 24.9,
		pieces: 2,
		printed: 0,
		grams: 0,
		cost: null,
		profit: null,
		events: [],
		payments: [],
		amount_paid: 0,
		balance: 24.9,
		...over
	};
}

function open(
	id: string,
	{
		rates = [rate()],
		totals = (b: NewOrder) => preview(b) as unknown,
		saved = order()
	}: {
		rates?: TaxRate[];
		totals?: (b: NewOrder) => unknown;
		saved?: Record<string, unknown>;
	} = {}
): ReturnType<typeof fakeServer> {
	where.params.id = id;
	session.user = { id: 'u1', username: 'me', role: 'admin' } as never;
	const asked = fakeServer(({ method, path, body }) => {
		if (path === '/orders/tax')
			return { enabled: true, country: 'US', tax_id_label: null, tax_id: null };
		if (path === '/orders/tax-rates') return rates;
		if (path.startsWith('/orders/totals')) return totals(body as NewOrder);
		if (path === '/orders/o1' && method === 'GET') return { status: 200, body: saved };
		if (path === '/orders/o1' && method === 'PUT')
			return { status: 200, body: { ...saved, version: 4 } };
		if (path.startsWith('/settings')) return { default_currency: 'USD' };
		return [];
	});
	render(Page);
	return asked;
}

const totalsCard = () => screen.getByRole('region', { name: 'Totals' });

afterEach(() => {
	session.user = null;
	where.params.id = 'new';
	vi.unstubAllGlobals();
});

describe("an order's tax, worked out", () => {
	it('shows the rate it uses, and the totals the server works out', async () => {
		const asked = open('o1');
		const how = (await screen.findByLabelText('Tax')) as HTMLSelectElement;
		expect(how.selectedOptions[0].textContent).toMatch(/This order's rate: Austin, TX · 8\.25%/);
		await waitFor(() => expect(within(totalsCard()).getByText('Sales tax 8.25%')).toBeTruthy());
		expect(within(totalsCard()).getByText('$1.90')).toBeTruthy();
		expect(within(totalsCard()).getByText('$24.90')).toBeTruthy();
		// The preview goes from the order's own copy.
		const p = asked.find((a) => a.path.startsWith('/orders/totals'))!;
		expect(p.path).toBe('/orders/totals?order_id=o1');
		expect((p.body as NewOrder).tax_details).toEqual({ mode: 'rate' });
	});

	it('says while it works the tax out, and when it can’t', async () => {
		open('o1', {
			totals: () => refusal(400, 'bad_request', 'Choose a tax rate for the order, or type its tax.')
		});
		expect(
			await within(await screen.findByRole('region', { name: 'Totals' })).findByText(
				/Choose a tax rate for the order/
			)
		).toBeTruthy();
		// No total is shown as if it were right.
		expect(within(totalsCard()).queryByText('$24.90')).toBeNull();
	});

	it('types the tax over the worked-out one, and goes back to it', async () => {
		const asked = open('o1', {
			saved: order({ tax_mode: 'manual', tax: 3, tax_details: copy({ changed_by_hand: true }) })
		});
		const user = userEvent.setup();
		const how = (await screen.findByLabelText('Tax')) as HTMLSelectElement;
		expect(how.value).toBe('manual');
		const amount = screen.getByLabelText('Tax amount') as HTMLInputElement;
		expect(amount.value).toBe('3');
		await user.click(screen.getByRole('button', { name: 'Go back to the calculated tax' }));
		expect(how.value).toBe('copy');
		await user.click(screen.getByRole('button', { name: 'Save changes' }));
		await waitFor(() => expect(asked.some((a) => a.method === 'PUT')).toBe(true));
		expect((asked.find((a) => a.method === 'PUT')!.body as NewOrder).tax_details).toEqual({
			mode: 'rate'
		});
	});

	it('says when the saved rate has changed since, and uses the new one when asked', async () => {
		const asked = open('o1', {
			rates: [rate({ total: 8.5, parts: [{ name: 'Sales tax', rate: 8.5 }] })]
		});
		const user = userEvent.setup();
		expect(await screen.findByText('Austin, TX is now 8.5%. This order uses 8.25%.')).toBeTruthy();
		await user.click(screen.getByRole('button', { name: 'Use the new rate' }));
		await user.click(screen.getByRole('button', { name: 'Save changes' }));
		await waitFor(() => expect(asked.some((a) => a.method === 'PUT')).toBe(true));
		expect((asked.find((a) => a.method === 'PUT')!.body as NewOrder).tax_details).toEqual({
			mode: 'rate',
			rate_id: 'r1'
		});
	});

	it('leaves the tax off with a reason', async () => {
		const asked = open('o1');
		const user = userEvent.setup();
		await user.selectOptions(await screen.findByLabelText('Tax'), 'untaxed');
		await user.selectOptions(screen.getByLabelText('Why there is no tax'), 'resale');
		await user.type(screen.getByLabelText('Reason note'), 'Certificate on file');
		await user.click(screen.getByRole('button', { name: 'Save changes' }));
		await waitFor(() => expect(asked.some((a) => a.method === 'PUT')).toBe(true));
		expect((asked.find((a) => a.method === 'PUT')!.body as NewOrder).tax_details).toEqual({
			mode: 'untaxed',
			untaxed_reason: 'resale',
			untaxed_note: 'Certificate on file'
		});
	});

	it('leaves an item out of the tax', async () => {
		const asked = open('o1');
		const user = userEvent.setup();
		await user.click(await screen.findByRole('checkbox', { name: 'Taxed' }));
		await user.click(screen.getByRole('button', { name: 'Save changes' }));
		await waitFor(() => expect(asked.some((a) => a.method === 'PUT')).toBe(true));
		expect((asked.find((a) => a.method === 'PUT')!.body as NewOrder).items?.[0].taxable).toBe(
			false
		);
	});
});

describe("a new order's tax", () => {
	it('picks the rate the address suggests', async () => {
		const asked = open('new');
		const how = (await screen.findByLabelText('Tax')) as HTMLSelectElement;
		await waitFor(() => expect(how.value).toBe('rate:r1'));
		expect(screen.getByText(/Suggested for this order/)).toBeTruthy();
		await waitFor(() =>
			expect(
				asked.some(
					(a) => a.path === '/orders/totals' && (a.body as NewOrder).tax_details?.rate_id === 'r1'
				)
			).toBe(true)
		);
	});

	it('says when no saved rate covers the address, and picks none', async () => {
		open('new', {
			totals: (b) =>
				preview(b, {
					suggestion: {
						rate: null,
						ties: [],
						untaxed_reason: null,
						untaxed_note: null,
						warning: null,
						message: 'No saved rate covers OH. Add one, or choose why there is no tax.'
					}
				})
		});
		expect(await screen.findByText(/No saved rate covers OH/)).toBeTruthy();
		expect((screen.getByLabelText('Tax') as HTMLSelectElement).value).toBe('manual');
	});

	it("starts an exempt customer's order with no tax, and why", async () => {
		const asked = open('new', {
			totals: (b) =>
				preview(b, {
					suggestion: {
						rate: null,
						ties: [],
						message: null,
						untaxed_reason: 'resale',
						untaxed_note: 'Certificate 4471',
						warning: null
					}
				})
		});
		const how = (await screen.findByLabelText('Tax')) as HTMLSelectElement;
		await waitFor(() => expect(how.value).toBe('untaxed'));
		expect((screen.getByLabelText('Why there is no tax') as HTMLSelectElement).value).toBe(
			'resale'
		);
		expect(screen.getByText(/the customer is tax exempt/)).toBeTruthy();
		await waitFor(() =>
			expect(
				asked.some(
					(a) =>
						a.path === '/orders/totals' &&
						(a.body as NewOrder).tax_details?.untaxed_note === 'Certificate 4471'
				)
			).toBe(true)
		);
	});

	it('says when an exemption has ended', async () => {
		open('new', {
			totals: (b) =>
				preview(b, {
					suggestion: {
						rate: rate(),
						ties: [],
						message: null,
						untaxed_reason: null,
						untaxed_note: null,
						warning: "Dana's tax exemption ended on Jan 31, 2026."
					}
				})
		});
		expect(await screen.findByText("Dana's tax exemption ended on Jan 31, 2026.")).toBeTruthy();
	});
});
