// @vitest-environment jsdom
import { fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { FilamentPrices, PricePoint } from '#lib/api/types.ts';
import { fakeServer, refusal } from '#lib/testing/server.ts';
import { money } from '#lib/util/format.ts';
import PricesPaid from './PricesPaid.svelte';

afterEach(() => vi.unstubAllGlobals());

function point(over: Partial<PricePoint> = {}): PricePoint {
	return {
		spool_id: 's1',
		spool_ids: ['s1'],
		date: '2026-03-01',
		undated: false,
		currency: 'USD',
		price_per_kg: 25,
		price_paid: 25,
		spool_count: 1,
		weight_g: 1000,
		discounted: false,
		discount_note: null,
		vendor: null,
		lowest: false,
		...over
	} as PricePoint;
}

const prices: FilamentPrices = {
	points: [
		point({
			spool_id: 's3',
			date: '2026-06-01',
			price_per_kg: 20,
			price_paid: 40,
			spool_count: 2,
			weight_g: 2000,
			discounted: true,
			discount_note: 'Black Friday',
			lowest: true
		}),
		point({ spool_id: 's2', date: '2026-05-01', price_per_kg: 30, price_paid: 15, weight_g: 500 }),
		point({ vendor: 'the shop' })
	],
	currencies: [{ currency: 'USD', lowest: 20, average: 22.86, latest: 20, count: 3 }]
};

describe('the Prices paid section', () => {
	it('draws the prices and lists each spool, the lowest marked', async () => {
		const asked = fakeServer(() => prices);
		render(PricesPaid, { filamentId: 'f1', card: 'card' });
		const table = await screen.findByRole('table');
		expect(asked[0].path).toBe('/filaments/f1/prices');
		expect(screen.getByRole('img', { name: /price per kg over time in USD/i })).toBeTruthy();
		const rows = within(table).getAllByRole('row').slice(1);
		expect(rows).toHaveLength(3);
		expect(rows[0].textContent).toContain(money(20, 'USD'));
		expect(rows[0].textContent).toContain(money(40, 'USD'));
		expect(rows[0].textContent).toContain('2 rolls');
		expect(rows[0].textContent).toContain('Black Friday');
		expect(within(rows[0]).getByText('Lowest')).toBeTruthy();
		expect(within(rows[1]).queryByText('Lowest')).toBeNull();
		expect(rows[2].textContent).toContain('the shop');
		expect(screen.getByText(/Average \(by weight\)/).textContent).toContain(money(22.86, 'USD'));
	});

	it('draws no line with one price', async () => {
		fakeServer(() => ({
			points: [point({ lowest: true })],
			currencies: [{ currency: 'USD', lowest: 25, average: 25, latest: 25, count: 1 }]
		}));
		render(PricesPaid, { filamentId: 'f1', card: 'card' });
		await screen.findByRole('table');
		expect(screen.queryByRole('img')).toBeNull();
	});

	it('keeps each currency on its own chart', async () => {
		fakeServer(() => ({
			points: [
				point({ spool_id: 'e1', currency: 'EUR', price_per_kg: 18, lowest: true }),
				point({ spool_id: 'e2', currency: 'EUR', date: '2026-01-01', price_per_kg: 19 }),
				...prices.points
			],
			currencies: [
				{ currency: 'EUR', lowest: 18, average: 18.5, latest: 18, count: 2 },
				...prices.currencies
			]
		}));
		render(PricesPaid, { filamentId: 'f1', card: 'card' });
		await screen.findByRole('table');
		expect(screen.getByRole('img', { name: /in EUR/ })).toBeTruthy();
		expect(screen.getByRole('img', { name: /in USD/ })).toBeTruthy();
	});

	it('draws the line oldest on the left, spaced by date, the lowest at the bottom', async () => {
		fakeServer(() => ({
			points: [
				point({ spool_id: 'c', date: '2026-01-31', price_per_kg: 30 }),
				point({ spool_id: 'b', date: '2026-01-21', price_per_kg: 20, lowest: true }),
				point({ spool_id: 'a', date: '2026-01-01', price_per_kg: 25 })
			],
			currencies: [{ currency: 'USD', lowest: 20, average: 25, latest: 30, count: 3 }]
		}));
		const { container } = render(PricesPaid, { filamentId: 'f1', card: 'card' });
		await screen.findByRole('table');
		const line = container.querySelector('polyline')?.getAttribute('points');
		expect(line).toBe('0.00,15.00 66.67,28.00 100.00,2.00');
	});

	it('draws equal prices across the middle', async () => {
		fakeServer(() => ({
			points: [
				point({ spool_id: 'b', date: '2026-02-01', lowest: true }),
				point({ spool_id: 'a', lowest: true })
			],
			currencies: [{ currency: 'USD', lowest: 25, average: 25, latest: 25, count: 2 }]
		}));
		const { container } = render(PricesPaid, { filamentId: 'f1', card: 'card' });
		await screen.findByRole('table');
		expect(container.querySelector('polyline')?.getAttribute('points')).toBe(
			'0.00,15.00 100.00,15.00'
		);
	});

	it('puts a dot at every purchase, the lowest marked, each named by its date and price', async () => {
		fakeServer(() => prices);
		render(PricesPaid, { filamentId: 'f1', card: 'card' });
		await screen.findByRole('table');
		const dots = screen.getAllByRole('button', { name: /per kg/ });
		// Oldest first, as the line goes.
		expect(dots.map((d) => d.getAttribute('aria-label'))).toEqual([
			`Mar 1, 2026: ${money(25, 'USD')} per kg`,
			`May 1, 2026: ${money(30, 'USD')} per kg`,
			`Jun 1, 2026: ${money(20, 'USD')} per kg (lowest)`
		]);
		expect(dots.filter((d) => d.dataset.lowest !== undefined)).toEqual([dots[2]]);
		// Where the line bends: the oldest at the left, the dearest at the top.
		expect(dots[0].style.left).toBe('0%');
		expect(parseFloat(dots[1].style.top)).toBeCloseTo((2 / 30) * 100, 3);
		expect(dots[2].style.left).toBe('100%');
	});

	/** The line under a chart: a dot's date and price, or the hint. */
	const readout = () =>
		screen.getByText(/Point at or tap a dot|per kg/, { selector: 'p, p *' }).closest('p')!;
	const HINT = /Point at or tap a dot for its date and price/;

	it("says a dot's date and price under the chart when it is pointed at or focused", async () => {
		fakeServer(() => prices);
		render(PricesPaid, { filamentId: 'f1', card: 'card' });
		await screen.findByRole('table');
		expect(readout().textContent).toMatch(HINT);
		const [first, second] = screen.getAllByRole('button', { name: /per kg/ });

		await fireEvent.pointerEnter(second);
		expect(readout().textContent?.trim()).toBe(`May 1, 2026: ${money(30, 'USD')} per kg`);
		await fireEvent.pointerLeave(second);
		expect(readout().textContent).toMatch(HINT);

		// Without a mouse: focus a dot.
		first.focus();
		await waitFor(() =>
			expect(readout().textContent?.trim()).toBe(`Mar 1, 2026: ${money(25, 'USD')} per kg`)
		);
		// The pointer passing over and away leaves the focused dot's price.
		await fireEvent.pointerEnter(second);
		await fireEvent.pointerLeave(second);
		expect(readout().textContent?.trim()).toBe(`Mar 1, 2026: ${money(25, 'USD')} per kg`);
		first.blur();
		await waitFor(() => expect(readout().textContent).toMatch(HINT));
	});

	it('is one Tab stop, the newest dot, and the arrow keys go from dot to dot', async () => {
		fakeServer(() => prices);
		render(PricesPaid, { filamentId: 'f1', card: 'card' });
		await screen.findByRole('table');
		const chart = screen.getByRole('group', { name: 'Purchases in USD, oldest first' });
		const dots = within(chart).getAllByRole('button');
		expect(dots.map((d) => d.tabIndex)).toEqual([-1, -1, 0]);

		dots[2].focus();
		await fireEvent.keyDown(dots[2], { key: 'ArrowLeft' });
		expect(document.activeElement).toBe(dots[1]);
		expect(readout().textContent?.trim()).toBe(`May 1, 2026: ${money(30, 'USD')} per kg`);
		expect(dots.map((d) => d.tabIndex)).toEqual([-1, 0, -1]);
		await fireEvent.keyDown(dots[1], { key: 'Home' });
		expect(document.activeElement).toBe(dots[0]);
		// At the start it stays there.
		await fireEvent.keyDown(dots[0], { key: 'ArrowLeft' });
		expect(document.activeElement).toBe(dots[0]);
		await fireEvent.keyDown(dots[0], { key: 'End' });
		expect(document.activeElement).toBe(dots[2]);
		await fireEvent.keyDown(dots[2], { key: 'ArrowRight' });
		expect(document.activeElement).toBe(dots[2]);
		expect(readout().textContent?.trim()).toBe(`Jun 1, 2026: ${money(20, 'USD')} per kg (lowest)`);
	});

	it('gives each dot a tap target bigger than the dot', async () => {
		fakeServer(() => prices);
		render(PricesPaid, { filamentId: 'f1', card: 'card' });
		await screen.findByRole('table');
		const dot = screen.getAllByRole('button', { name: /per kg/ })[0];
		// jsdom has no layout: the classes say it. 24 px around a 12 px dot.
		expect(dot.classList).toContain('size-6');
		expect(dot.firstElementChild?.classList).toContain('size-3');
	});

	it('shows the price as it is now after the prices are read again', async () => {
		let paid = 30;
		fakeServer(() => ({
			...prices,
			points: prices.points.map((p) => (p.spool_id === 's2' ? { ...p, price_per_kg: paid } : p))
		}));
		const { rerender } = render(PricesPaid, { filamentId: 'f1', card: 'card', stamp: 'a' });
		await screen.findByRole('table');
		screen.getByRole('button', { name: `May 1, 2026: ${money(30, 'USD')} per kg` }).focus();
		await waitFor(() => expect(readout().textContent).toContain(money(30, 'USD')));
		paid = 28;
		await rerender({ filamentId: 'f1', card: 'card', stamp: 'b' });
		await waitFor(() =>
			expect(readout().textContent?.trim()).toBe(`May 1, 2026: ${money(28, 'USD')} per kg`)
		);
	});

	it("shows a dot's price only under its own currency's chart", async () => {
		fakeServer(() => ({
			points: [
				point({ spool_id: 'e1', currency: 'EUR', price_per_kg: 18, lowest: true }),
				point({ spool_id: 'e2', currency: 'EUR', date: '2026-01-01', price_per_kg: 19 }),
				...prices.points
			],
			currencies: [
				{ currency: 'EUR', lowest: 18, average: 18.5, latest: 18, count: 2 },
				...prices.currencies
			]
		}));
		render(PricesPaid, { filamentId: 'f1', card: 'card' });
		await screen.findByRole('table');
		const euro = screen.getByRole('button', { name: new RegExp(`${money(19, 'EUR')} per kg`) });
		await fireEvent.click(euro);
		expect(screen.getAllByText(new RegExp(`${money(19, 'EUR')} per kg`))).toHaveLength(1);
		expect(screen.getAllByText(HINT)).toHaveLength(1);
	});

	it('marks this spool, and says when a spool had no purchase date', async () => {
		fakeServer(() => ({
			points: [
				point({ spool_id: 's2', spool_ids: ['s2', 's9'], undated: true, lowest: true }),
				point()
			],
			currencies: [{ currency: 'USD', lowest: 25, average: 25, latest: 25, count: 2 }]
		}));
		render(PricesPaid, { filamentId: 'f1', card: 'card', spoolId: 's9' });
		const rows = within(await screen.findByRole('table'))
			.getAllByRole('row')
			.slice(1);
		expect(within(rows[0]).getByText('This spool')).toBeTruthy();
		expect(within(rows[0]).queryByRole('link')).toBeNull();
		expect(rows[0].textContent).toContain('Added (no purchase date)');
		expect(within(rows[1]).getByRole('link')).toBeTruthy();
	});

	it('shows the newest 10, and the rest on asking', async () => {
		const many = Array.from({ length: 12 }, (_, i) =>
			point({
				spool_id: `s${i}`,
				spool_ids: [`s${i}`],
				date: `2026-01-${String(28 - i).padStart(2, '0')}`
			})
		);
		fakeServer(() => ({
			points: many,
			currencies: [{ currency: 'USD', lowest: 25, average: 25, latest: 25, count: 12 }]
		}));
		render(PricesPaid, { filamentId: 'f1', card: 'card' });
		const table = await screen.findByRole('table');
		expect(within(table).getAllByRole('row')).toHaveLength(11);
		await fireEvent.click(screen.getByRole('button', { name: 'Show all 12' }));
		expect(within(table).getAllByRole('row')).toHaveLength(13);
	});

	it('says when the prices could not be read', async () => {
		fakeServer(() => refusal(403, 'forbidden', 'Something went wrong.'));
		render(PricesPaid, { filamentId: 'f1', card: 'card' });
		await waitFor(() => expect(screen.getByText('Something went wrong.')).toBeTruthy());
	});

	it('says so when no spool has a price', async () => {
		fakeServer(() => ({ points: [], currencies: [] }));
		render(PricesPaid, { filamentId: 'f1', card: 'card' });
		await waitFor(() => expect(screen.getByText('No prices yet.')).toBeTruthy());
		expect(screen.queryByRole('table')).toBeNull();
	});
});
