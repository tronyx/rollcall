// @vitest-environment jsdom
import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { Location } from '#lib/api/types.ts';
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
});
