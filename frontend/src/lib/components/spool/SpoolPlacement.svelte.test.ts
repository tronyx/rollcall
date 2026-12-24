// @vitest-environment jsdom
import { render, screen } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { Location, Printer } from '#lib/api/types.ts';
import { lookups } from '#lib/state/lookups.svelte.ts';
import { printerList } from '#lib/state/printers.svelte.ts';
import { SpoolView } from '#lib/state/spoolView.svelte.ts';
import { makeSpool } from '#lib/testing/fixtures.ts';
import { fakeServer } from '#lib/testing/server.ts';
import SpoolPlacement from './SpoolPlacement.svelte';

const printer = { id: 'p1', name: 'P3C-1' } as Printer;

function place(over: Partial<Location>): Location {
	return {
		description: null,
		sort_order: 0,
		access: 'owner',
		owner_username: null,
		share_count: 0,
		parent_id: null,
		capacity: null,
		spools_here: 0,
		spools_in_printers: 0,
		is_shelf: false,
		...over
	} as Location;
}

const shelf = place({ id: 'l1', name: 'Shelf', kind: 'shelf', is_shelf: true });
const box = place({ id: 'l2', name: 'Dry box', kind: 'dry_box' });

function show(inPrinter: boolean, locationId: string | null = null) {
	fakeServer(({ path }) =>
		path === '/printers' ? [printer] : path === '/locations' ? [shelf, box] : []
	);
	printerList.printers = [printer];
	lookups.locations.set([shelf, box]);
	const spool = makeSpool({
		location_id: locationId,
		location_name: null,
		in_printers: inPrinter ? [{ printer_id: 'p1', printer_name: 'P3C-1', slot: 0 }] : []
	});
	const view = new SpoolView();
	view.spool = spool;
	render(SpoolPlacement, { view, spool });
}

function options(select: HTMLSelectElement): string[] {
	return [...select.options].map((o) => o.textContent?.trim() ?? '');
}

afterEach(() => {
	vi.unstubAllGlobals();
	printerList.printers = [];
	lookups.locations.set([]);
});

describe('where the spool page says a spool is', () => {
	it('in a printer: the printer is its location, and its home is where it goes back to', () => {
		show(true);
		expect(screen.getByText('Location')).toBeTruthy();
		expect(screen.getByText(/In P3C-1 · slot 1/)).toBeTruthy();
		const home = screen.getByRole('combobox', { name: 'Goes back to' }) as HTMLSelectElement;
		// With no home it goes back to the Shelf, which is in the list once.
		expect(home.value).toBe('l1');
		expect(home.selectedOptions[0].textContent?.trim()).toBe('Shelf');
		expect(options(home)).toEqual(['Shelf', 'Dry box']);
		expect(screen.queryByText('Printer')).toBeNull();
	});

	it('in a printer with a home: the home is picked, and the Shelf is offered', () => {
		show(true, 'l2');
		const home = screen.getByRole('combobox', { name: 'Goes back to' }) as HTMLSelectElement;
		expect(home.value).toBe('l2');
		expect(options(home)).toEqual(['Shelf', 'Dry box']);
	});

	it('on the shelf: its location, and a printer to load it into', () => {
		show(false);
		const where = screen.getByRole('combobox', { name: 'Location' }) as HTMLSelectElement;
		expect(where.selectedOptions[0].textContent?.trim()).toBe('None');
		expect(options(where)).toEqual(['None', 'Shelf', 'Dry box']);
		expect(screen.getByText('Printer')).toBeTruthy();
		expect(screen.queryByText('Goes back to')).toBeNull();
	});
});
