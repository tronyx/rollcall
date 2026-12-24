// @vitest-environment jsdom
import { fireEvent, render, screen } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { ExchangeRates } from '#lib/api/types.ts';
import { fakeServer, refusal } from '#lib/testing/server.ts';
import ExchangeRatesSettings from './ExchangeRatesSettings.svelte';

afterEach(() => {
	vi.unstubAllGlobals();
});

const RATES: ExchangeRates = {
	fetch: true,
	fetched_at: '2026-12-23T16:05:00Z',
	home: 'USD',
	in_use: ['EUR', 'GBP', 'USD'],
	rates: [
		{
			currency: 'JPY',
			rate: 160,
			source: 'manual',
			date: '2026-12-20',
			fetched: null,
			fetched_date: null,
			manual: 160
		},
		{
			currency: 'USD',
			rate: 1.04,
			source: 'ecb',
			date: '2026-12-23',
			fetched: 1.04,
			fetched_date: '2026-12-23',
			manual: null
		}
	]
};

describe('Settings › Exchange rates', () => {
	it('lists the currencies in use with their rates, and saves a typed one', async () => {
		let saved: ExchangeRates = structuredClone(RATES);
		const asked = fakeServer((a) => {
			if (a.method === 'PUT') {
				const body = a.body as { manual: Record<string, number | null> };
				saved = {
					...saved,
					rates: [
						...saved.rates,
						{
							currency: 'GBP',
							rate: body.manual.GBP ?? 0,
							source: 'manual',
							date: '2026-12-24',
							fetched: null,
							fetched_date: null,
							manual: body.manual.GBP
						}
					]
				};
			}
			return saved;
		});
		render(ExchangeRatesSettings);
		const fetch = (await screen.findByLabelText('Fetch rates once a day')) as HTMLInputElement;
		expect(fetch.checked).toBe(true);
		expect(screen.getByText(/api\.frankfurter\.dev/)).toBeTruthy();
		expect(screen.getByText('Exchange rates: Frankfurter (frankfurter.dev)')).toBeTruthy();
		// How old the bank's rates are is plain to see.
		expect(screen.getByText(/Bank rates from Dec 23, 2026/)).toBeTruthy();
		// EUR is what the rates are against, so it has no row; JPY has a typed rate,
		// so it does, though nothing uses it.
		expect(screen.queryByLabelText('Your rate for EUR')).toBeNull();
		expect(screen.getByLabelText('Your rate for JPY')).toBeTruthy();
		expect(screen.getByText('1.04')).toBeTruthy();
		// Neither GBP nor JPY has a bank's rate.
		expect(screen.getAllByText('None')).toHaveLength(2);

		const save = screen.getByRole('button', { name: 'Save' }) as HTMLButtonElement;
		expect(save.disabled).toBe(true);
		await fireEvent.input(screen.getByLabelText('Your rate for GBP'), {
			target: { value: '0.85' }
		});
		expect(save.disabled).toBe(false);
		await fireEvent.click(save);
		expect(await screen.findByText('Saved.')).toBeTruthy();
		const put = asked.find((a) => a.method === 'PUT');
		expect(put?.path).toBe('/exchange-rates');
		expect(put?.body).toEqual({ fetch: true, manual: { GBP: 0.85 } });
	});

	it('turns the fetch off, and a cleared rate goes back to the bank', async () => {
		const asked = fakeServer((a) => (a.method === 'PUT' ? { ...RATES, fetch: false } : RATES));
		render(ExchangeRatesSettings);
		const fetch = (await screen.findByLabelText('Fetch rates once a day')) as HTMLInputElement;
		await fireEvent.click(fetch);
		await fireEvent.input(screen.getByLabelText('Your rate for JPY'), { target: { value: '' } });
		await fireEvent.click(screen.getByRole('button', { name: 'Save' }));
		await screen.findByText('Saved.');
		const put = asked.find((a) => a.method === 'PUT');
		expect(put?.body).toEqual({ fetch: false, manual: { JPY: null } });
	});

	it('refuses a rate that is not a number above 0', async () => {
		const asked = fakeServer(() => RATES);
		render(ExchangeRatesSettings);
		const gbp = await screen.findByLabelText('Your rate for GBP');
		await fireEvent.input(gbp, { target: { value: '-1' } });
		await fireEvent.click(screen.getByRole('button', { name: 'Save' }));
		expect(await screen.findByText(/more than 0/)).toBeTruthy();
		expect(asked.some((a) => a.method === 'PUT')).toBe(false);
	});
});

describe('Settings › Exchange rates, fetching', () => {
	afterEach(() => vi.unstubAllGlobals());

	it('fetches now, and says how it went', async () => {
		let fail = false;
		const asked = fakeServer((a) => {
			if (a.method === 'POST')
				return fail ? refusal(503, 'unavailable', "The rates couldn't be fetched.") : RATES;
			return RATES;
		});
		render(ExchangeRatesSettings);
		const now = await screen.findByRole('button', { name: 'Fetch now' });
		await fireEvent.click(now);
		expect(await screen.findByText('Fetched.')).toBeTruthy();
		expect(asked.find((a) => a.method === 'POST')?.path).toBe('/admin/exchange-rates/fetch');
		fail = true;
		await fireEvent.click(now);
		expect(await screen.findByText("The rates couldn't be fetched.")).toBeTruthy();
	});

	it('with the fetch off, says the last bank rates stay in use', async () => {
		fakeServer(() => ({ ...RATES, fetch: false }));
		render(ExchangeRatesSettings);
		const now = (await screen.findByRole('button', { name: 'Fetch now' })) as HTMLButtonElement;
		expect(now.disabled).toBe(true);
		expect(screen.getByText(/bank rates fetched so far stay in use/)).toBeTruthy();
	});
});
