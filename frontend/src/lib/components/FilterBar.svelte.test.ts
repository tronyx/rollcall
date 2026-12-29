// @vitest-environment jsdom
import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { Location, Material, SpoolFilter } from '#lib/api/types.ts';
import { prefs } from '#lib/state/prefs.svelte.ts';
import { printerList } from '#lib/state/printers.svelte.ts';
import { fakeServer } from '#lib/testing/server.ts';
import FilterBar from './FilterBar.svelte';

const loc = (name: string): Location => ({
	id: name,
	name,
	kind: 'shelf',
	description: null,
	sort_order: 0,
	access: 'owner',
	owner_username: null,
	share_count: 0,
	parent_id: null,
	capacity: null,
	spools_here: 0,
	spools_in_printers: 0,
	is_shelf: false
});

afterEach(() => {
	vi.unstubAllGlobals();
	printerList.printers = [];
});

describe('FilterBar', () => {
	it('lists None first among the places, then your printers, then the locations', async () => {
		fakeServer(({ path }) =>
			path === '/printers' ? [{ id: 'p1', name: 'P3C-1' }] : path.startsWith('/printer') ? [] : {}
		);
		render(FilterBar, {
			filter: {},
			brands: [],
			materials: [],
			locations: [loc('Attic'), loc('Yoopai Dry Box 46')]
		});
		await waitFor(() => expect(printerList.printers).toHaveLength(1));
		await fireEvent.click(screen.getByRole('button', { name: 'Location: All locations' }));
		const places = screen
			.getAllByRole('checkbox')
			.map((c) => c.closest('label')?.textContent?.trim())
			// The places, not the bar's other ticks (starred, empty spools).
			.filter((t) => t && ['None', 'P3C-1 (printer)', 'Attic', 'Yoopai Dry Box 46'].includes(t));
		expect(places).toEqual(['None', 'P3C-1 (printer)', 'Attic', 'Yoopai Dry Box 46']);
	});

	it('marks the Shelf among the places once it has another name', async () => {
		fakeServer(({ path }) => (path.startsWith('/printer') ? [] : {}));
		render(FilterBar, {
			filter: {},
			brands: [],
			materials: [],
			locations: [{ ...loc('Garage rack'), is_shelf: true }, loc('Attic')]
		});
		await fireEvent.click(screen.getByRole('button', { name: 'Location: All locations' }));
		expect(screen.getByRole('checkbox', { name: 'Garage rack (the Shelf)' })).toBeTruthy();
		expect(screen.getByRole('checkbox', { name: 'Attic' })).toBeTruthy();
	});

	it('names the exact material picked above, until a family is ticked', async () => {
		fakeServer(() => []);
		const props = $state({
			filter: { material: 'PLA+' } as SpoolFilter,
			brands: [],
			materials: [{ code: 'PETG', family: 'PETG' }] as Material[],
			locations: []
		});
		render(FilterBar, props);
		await fireEvent.click(screen.getByRole('button', { name: 'Material: PLA+' }));
		await fireEvent.click(screen.getByRole('checkbox', { name: 'PETG' }));
		expect(screen.getByRole('button', { name: 'Material: PETG' })).toBeTruthy();
	});

	it('finds the spools not checked for a while, unless that is turned off', async () => {
		fakeServer(() => []);
		const filter: SpoolFilter = {};
		const { unmount } = render(FilterBar, { filter, brands: [], materials: [], locations: [] });
		const box = screen.getByRole('checkbox', { name: 'Not checked in 6 months' });
		await fireEvent.click(box);
		expect(filter.not_checked).toBe(true);
		unmount();

		prefs.stocktakeMonths = null;
		render(FilterBar, { filter: {}, brands: [], materials: [], locations: [] });
		expect(screen.queryByRole('checkbox', { name: /Not checked/ })).toBeNull();
		prefs.stocktakeMonths = 6;
	});
});
