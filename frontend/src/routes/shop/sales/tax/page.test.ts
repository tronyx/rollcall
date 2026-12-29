// @vitest-environment jsdom
// The tax report page: a period's sales and tax by currency, its checks,
// and the CSV.
import { render, screen, waitFor, within } from '@testing-library/svelte';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { fakeServer } from '#lib/testing/server.ts';
import Page from './+page.svelte';

vi.mock('$app/paths', () => ({
	resolve: (p: string, v: Record<string, string> = {}) =>
		p.replace(/\[(\w+)\]/g, (_, k: string) => v[k] ?? k),
	asset: (p: string) => p
}));
vi.mock('$app/state', () => ({ page: { route: { id: '/shop/sales/tax' } } }));

const usd = {
	currency: 'USD',
	summary: {
		orders: 4,
		sales: 216.45,
		shipping: 13.5,
		marketplace_sales: 32,
		untaxed_sales: 100,
		taxed_sales: 84.45,
		tax_collected: 6.32,
		credited_sales: 0,
		tax_refunded: 0,
		tax_to_pay: 6.32
	},
	places: [
		{
			country: 'US',
			region: 'TX',
			name: 'Sales tax',
			rate: 8.25,
			orders: 1,
			taxed: 64.45,
			tax: 5.32,
			refunded: 0
		}
	],
	untaxed: [{ reason: 'resale', orders: 1, sales: 100, notes: ['Certificate 4471'] }],
	marketplaces: [{ source: 'Etsy', orders: 1, sales: 32, tax: 2.49 }],
	checks: [{ order_id: 'o9', number: 9, why: 'typed_tax' }],
	lines: []
};

beforeEach(() => {
	vi.useFakeTimers({ toFake: ['Date'] });
	vi.setSystemTime(new Date(2026, 10, 15, 12));
});
afterEach(() => vi.useRealTimers());

describe('the tax report page', () => {
	it("shows this month's report, by currency, with its notice", async () => {
		const asked = fakeServer(() => ({
			status: 200,
			body: { from: '2026-11-01', to: '2026-11-30', currencies: [usd] }
		}));
		render(Page);
		const s = await screen.findByRole('region', { name: 'USD' });
		expect(asked[0].path).toBe('/orders/tax-report?from=2026-11-01&to=2026-11-30');
		const text = s.textContent ?? '';
		expect(text).toContain('$216.45');
		expect(text).toContain('Tax you collected, to pay');
		expect(text).toContain('$6.32');
		expect(text).toContain('Sales tax (8.25%)');
		expect(text).toContain('Bought to resell');
		expect(text).toContain('Certificate 4471');
		expect(text).toContain('Etsy');
		expect(within(s).getByRole('link', { name: /#9/ }).getAttribute('href')).toBe(
			'/shop/orders/o9'
		);
		expect(document.body.textContent).toContain("isn't tax advice");
	});

	it('steps to the month before, and to a quarter', async () => {
		const asked = fakeServer(() => ({
			status: 200,
			body: { from: '', to: '', currencies: [] }
		}));
		render(Page);
		const user = userEvent.setup({ advanceTimers: () => {} });
		await waitFor(() => expect(asked.length).toBe(1));
		await user.click(screen.getByRole('button', { name: 'Before' }));
		await waitFor(() =>
			expect(asked.at(-1)?.path).toBe('/orders/tax-report?from=2026-10-01&to=2026-10-31')
		);
		await user.selectOptions(screen.getByLabelText('Period'), 'quarter');
		await waitFor(() =>
			expect(asked.at(-1)?.path).toBe('/orders/tax-report?from=2026-10-01&to=2026-12-31')
		);
		expect(await screen.findByText(/No sales or credit notes/)).toBeTruthy();
	});

	it('downloads the CSV', async () => {
		fakeServer(() => ({
			status: 200,
			body: { from: '2026-11-01', to: '2026-11-30', currencies: [usd] }
		}));
		const made: Blob[] = [];
		Object.assign(URL, {
			createObjectURL: (b: Blob) => (made.push(b), 'blob:x'),
			revokeObjectURL: () => {}
		});
		render(Page);
		const user = userEvent.setup({ advanceTimers: () => {} });
		await screen.findByRole('region', { name: 'USD' });
		await user.click(screen.getByRole('button', { name: 'Download CSV' }));
		expect(made.length).toBe(1);
		expect(await made[0].text()).toContain('Kind,Date,Currency');
	});
});
