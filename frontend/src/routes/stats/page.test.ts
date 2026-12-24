// @vitest-environment jsdom
import { render, screen } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { UsageGroup, UsageStats } from '#lib/api/types.ts';
import { fakeServer, refusal } from '#lib/testing/server.ts';
import Page from './+page.svelte';

vi.mock('$app/paths', () => ({ resolve: (p: string) => p, asset: (p: string) => p }));

/** A ranking row that used electricity and had a failed print. */
function group(id: string, name: string): UsageGroup {
	return {
		id,
		name,
		prints: 4,
		failed_prints: 1,
		grams: 100,
		costs: {},
		other_grams: 0,
		other_costs: {},
		power_kwh: 1.5,
		power_cost: 0.45,
		power_currency: 'USD'
	};
}

const usage: UsageStats = {
	totals: {
		prints: 4,
		failed_prints: 1,
		pending_prints: 0,
		grams: 100,
		failed_grams: 10,
		costs: {},
		failed_costs: {},
		other_grams: 0,
		other_costs: {},
		hours: 2,
		power_cost: null,
		power_currency: null,
		home: null
	},
	months: [],
	by_material: [group('m', 'PLA')],
	by_brand: [group('b', 'Bambu')],
	by_printer: [group('p', 'X1C')],
	top_projects: [group('proj', 'Workshop')],
	failure_reasons: [],
	records: {
		most_printed_model: null,
		favorite_filament: null,
		longest_print: null,
		shortest_print: null,
		most_filament: null,
		least_filament: null
	}
};

/** The ranking card titled `title`. */
async function card(title: string): Promise<HTMLElement> {
	const heading = await screen.findByRole('heading', { name: title });
	return heading.closest('section') as HTMLElement;
}

describe('the ranking cards', () => {
	afterEach(() => vi.unstubAllGlobals());

	it('show electricity and the success rate only by printer, and link only projects', async () => {
		fakeServer(({ path }) => (path.startsWith('/stats/usage') ? usage : []));
		render(Page);

		const printers = await card('By printer');
		expect(printers.textContent).toContain('electricity');
		expect(printers.textContent).toContain('% succeeded');
		expect(printers.querySelector('a')).toBeNull();

		const projects = await card('Projects');
		expect(projects.querySelector('a')?.getAttribute('href')).toBe('/prints?project=proj');
		expect(projects.textContent).not.toContain('electricity');
		expect(projects.textContent).not.toContain('% succeeded');

		for (const title of ['By material', 'By brand']) {
			const c = await card(title);
			expect(c.textContent).not.toContain('electricity');
			expect(c.textContent).not.toContain('% succeeded');
			expect(c.querySelector('a')).toBeNull();
		}
	});

	it('show the slicer accuracy card', async () => {
		fakeServer(({ path }) => {
			if (path.startsWith('/stats/usage')) return usage;
			if (path.startsWith('/stats/slicer-accuracy'))
				return {
					rows: [],
					total: { pairs: 0, weigh_ins: 0, slicer_g: 0, scale_g: 0, percent: null },
					skipped: 0
				};
			return [];
		});
		render(Page);
		const accuracy = await card('Slicer accuracy');
		expect(accuracy.textContent).toContain('Weigh a spool before and after a few prints.');
	});

	it('still show when the slicer accuracy fails to load', async () => {
		fakeServer(({ path }) => {
			if (path.startsWith('/stats/usage')) return usage;
			if (path.startsWith('/stats/slicer-accuracy')) return refusal(500, 'internal', 'Down.');
			return [];
		});
		render(Page);
		await card('By printer');
		expect(screen.queryByRole('heading', { name: 'Slicer accuracy' })).toBeNull();
	});
});

describe('the cost totals', () => {
	afterEach(() => vi.unstubAllGlobals());

	it('add up in your currency, saying what was converted', async () => {
		const mixed: UsageStats = {
			...usage,
			totals: {
				...usage.totals,
				costs: { EUR: 3, GBP: 1, USD: 2 },
				home: {
					currency: 'USD',
					filament: { GBP: 1, USD: 5.75 },
					failed: {},
					other: {},
					total: { GBP: 1, USD: 5.75 },
					converted: ['EUR'],
					rates_date: '2026-12-23'
				}
			}
		};
		fakeServer(({ path }) => (path.startsWith('/stats/usage') ? mixed : []));
		render(Page);
		const filament = (await screen.findByText('Filament cost')).closest('div.stat-tile');
		// Yours first, then a currency with no rate.
		expect(filament?.textContent).toMatch(/\$5\.75 \+ £1\.00/);
		expect(filament?.textContent).not.toContain('€');
		const note = screen.getByText('Includes EUR converted');
		expect(note.getAttribute('title')).toBe('At the exchange rates of Dec 23, 2026');
	});
});
