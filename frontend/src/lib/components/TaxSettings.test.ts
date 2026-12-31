// @vitest-environment jsdom
import { fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { TaxRate, TaxSettings as Settings } from '#lib/api/types.ts';
import { fakeServer } from '#lib/testing/server.ts';
import { localToday } from '#lib/util/format.ts';
import TaxSettings from './TaxSettings.svelte';

const off: Settings = { enabled: false, country: null, tax_id_label: null, tax_id: null };
const on: Settings = { ...off, enabled: true, country: 'US' };

function rate(over: Partial<TaxRate> = {}): TaxRate {
	return {
		id: 'r1',
		name: 'Austin, TX',
		label: 'Sales tax',
		country: 'US',
		region: 'TX',
		postal_prefixes: ['787'],
		is_home: true,
		prices_include: false,
		shipping_taxed: true,
		round_each: false,
		checked_on: '2026-12-20',
		archived_at: null,
		parts: [
			{ name: 'Texas', rate: 6.25 },
			{ name: 'City', rate: 1 },
			{ name: 'Transit', rate: 1 }
		],
		total: 8.25,
		...over
	};
}

afterEach(() => vi.unstubAllGlobals());

describe('Settings › Shop › Tax', () => {
	it('is off until turned on, and keeps the tax ID', async () => {
		let saved = off;
		const asked = fakeServer(({ method, path, body }) => {
			if (path === '/orders/tax' && method === 'PUT') saved = body as Settings;
			if (path === '/orders/tax') return saved;
			return [];
		});
		render(TaxSettings);
		const turn = await screen.findByRole('checkbox', { name: 'Work out tax from saved rates' });
		expect((turn as HTMLInputElement).checked).toBe(false);
		// Never tax advice.
		expect(screen.getByText(/isn't tax advice/)).toBeTruthy();
		expect(screen.queryByRole('button', { name: '+ Add tax rate' })).toBeNull();

		await fireEvent.click(turn);
		await fireEvent.input(screen.getByLabelText('Tax ID is called'), {
			target: { value: 'VAT number' }
		});
		await fireEvent.input(screen.getByLabelText('Tax ID'), { target: { value: 'GB123' } });
		await fireEvent.click(screen.getByRole('button', { name: 'Save tax settings' }));
		await waitFor(() => expect(asked.some((a) => a.method === 'PUT')).toBe(true));
		expect(asked.find((a) => a.method === 'PUT')!.body).toEqual({
			enabled: true,
			country: null,
			tax_id_label: 'VAT number',
			tax_id: 'GB123'
		});
		expect(await screen.findByRole('button', { name: '+ Add tax rate' })).toBeTruthy();
	});

	it('adds a rate in parts, showing what they come to', async () => {
		const asked = fakeServer(({ method, path, body }) => {
			if (path === '/orders/tax') return on;
			if (path === '/orders/tax-rates' && method === 'POST')
				return { status: 201, body: rate({ ...(body as object), id: 'r2', total: 7.25 }) };
			return [];
		});
		render(TaxSettings);
		await fireEvent.click(await screen.findByRole('button', { name: '+ Add tax rate' }));
		const form = screen.getByRole('form', { name: 'Tax rate' });
		await fireEvent.input(within(form).getByLabelText('Name *'), {
			target: { value: 'Austin, TX' }
		});
		await fireEvent.input(within(form).getByLabelText('Shown on invoices as *'), {
			target: { value: 'Sales tax' }
		});
		await fireEvent.input(within(form).getByLabelText('Part 1 name'), {
			target: { value: 'Texas' }
		});
		await fireEvent.input(within(form).getByLabelText('Part 1 percent'), {
			target: { value: '6.25' }
		});
		await fireEvent.click(within(form).getByRole('button', { name: '+ Add part' }));
		await fireEvent.input(within(form).getByLabelText('Part 2 name'), {
			target: { value: 'City' }
		});
		await fireEvent.input(within(form).getByLabelText('Part 2 percent'), {
			target: { value: '1' }
		});
		expect(within(form).getByText('Total 7.25%')).toBeTruthy();
		await fireEvent.input(within(form).getByLabelText('Postcode beginnings'), {
			target: { value: '787, 78701' }
		});
		await fireEvent.click(within(form).getByLabelText('Tax on shipping'));
		await fireEvent.click(within(form).getByRole('button', { name: 'Add rate' }));

		await waitFor(() => expect(asked.some((a) => a.method === 'POST')).toBe(true));
		expect(asked.find((a) => a.method === 'POST')!.body).toEqual({
			name: 'Austin, TX',
			label: 'Sales tax',
			// The shop's own country, to start with.
			country: 'US',
			region: null,
			postal_prefixes: ['787', '78701'],
			is_home: false,
			prices_include: false,
			shipping_taxed: true,
			round_each: false,
			checked_on: localToday(),
			parts: [
				{ name: 'Texas', rate: 6.25 },
				{ name: 'City', rate: 1 }
			]
		});
		const list = await screen.findByRole('list', { name: 'Tax rates' });
		expect(within(list).getByText('Austin, TX')).toBeTruthy();
		expect(within(list).getByText('7.25%')).toBeTruthy();
	});

	it('lists a rate with its parts and where it applies', async () => {
		fakeServer(({ path }) => (path === '/orders/tax' ? on : [rate()]));
		render(TaxSettings);
		const list = await screen.findByRole('list', { name: 'Tax rates' });
		expect(within(list).getByText('8.25%')).toBeTruthy();
		expect(within(list).getByText(/Texas 6\.25% \+ City 1% \+ Transit 1%/)).toBeTruthy();
		expect(within(list).getByText(/TX, United States · postcodes 787/)).toBeTruthy();
		expect(within(list).getByText('Pickup')).toBeTruthy();
		expect(within(list).getByText(/Shipping taxed/)).toBeTruthy();
		expect(within(list).getByText(/Checked Dec 20, 2026/)).toBeTruthy();
	});

	it("archives a rate an order has used, which it can't delete", async () => {
		let rates = [rate()];
		const asked = fakeServer(({ method, path }) => {
			if (path === '/orders/tax') return on;
			if (method === 'DELETE')
				return {
					status: 409,
					body: {
						error: {
							code: 'conflict',
							message: "Orders have used this tax rate, so it can't be deleted. Archive it instead."
						}
					}
				};
			if (path.endsWith('/archive')) {
				rates = [rate({ archived_at: '2026-12-28T10:00:00Z', is_home: false })];
				return rates[0];
			}
			if (path.endsWith('/unarchive')) {
				rates = [rate({ is_home: false })];
				return rates[0];
			}
			return rates;
		});
		render(TaxSettings);
		const list = await screen.findByRole('list', { name: 'Tax rates' });
		await fireEvent.click(within(list).getByRole('button', { name: 'Delete' }));
		await fireEvent.click(screen.getByRole('button', { name: 'Delete' }));
		expect((await screen.findByRole('alert')).textContent).toMatch(/Archive it instead/);

		await fireEvent.click(within(list).getByRole('button', { name: 'Archive' }));
		const archived = await screen.findByRole('list', { name: 'Archived tax rates' });
		expect(within(archived).getByText('Austin, TX')).toBeTruthy();
		expect(screen.queryByRole('list', { name: 'Tax rates' })).toBeNull();
		await fireEvent.click(within(archived).getByRole('button', { name: 'Unarchive' }));
		expect(await screen.findByRole('list', { name: 'Tax rates' })).toBeTruthy();
		expect(asked.filter((a) => a.method === 'POST').map((a) => a.path)).toEqual([
			'/orders/tax-rates/r1/archive',
			'/orders/tax-rates/r1/unarchive'
		]);
	});
});
