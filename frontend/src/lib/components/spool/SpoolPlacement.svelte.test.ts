// @vitest-environment jsdom
import { render, screen } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { Printer } from '#lib/api/types.ts';
import { printerList } from '#lib/state/printers.svelte.ts';
import { SpoolView } from '#lib/state/spoolView.svelte.ts';
import { makeSpool } from '#lib/testing/fixtures.ts';
import { fakeServer } from '#lib/testing/server.ts';
import SpoolPlacement from './SpoolPlacement.svelte';

const printer = { id: 'p1', name: 'P3C-1' } as Printer;

function show(inPrinter: boolean) {
	fakeServer(({ path }) => (path === '/printers' ? [printer] : []));
	printerList.printers = [printer];
	const spool = makeSpool({
		location_id: null,
		location_name: null,
		in_printers: inPrinter ? [{ printer_id: 'p1', printer_name: 'P3C-1', slot: 0 }] : []
	});
	const view = new SpoolView();
	view.spool = spool;
	render(SpoolPlacement, { view, spool });
}

afterEach(() => {
	vi.unstubAllGlobals();
	printerList.printers = [];
});

describe('where the spool page says a spool is', () => {
	it('in a printer: the printer is its location, and its home is where it goes back to', () => {
		show(true);
		expect(screen.getByText('Location')).toBeTruthy();
		expect(screen.getByText(/In P3C-1 · slot 1/)).toBeTruthy();
		const home = screen.getByRole('combobox', { name: 'Goes back to' }) as HTMLSelectElement;
		expect(home.selectedOptions[0].textContent?.trim()).toBe('The Shelf');
		expect(screen.queryByText('Printer')).toBeNull();
	});

	it('on the shelf: its location, and a printer to load it into', () => {
		show(false);
		const where = screen.getByRole('combobox', { name: 'Location' }) as HTMLSelectElement;
		expect(where.selectedOptions[0].textContent?.trim()).toBe('None');
		expect(screen.getByText('Printer')).toBeTruthy();
		expect(screen.queryByText('Goes back to')).toBeNull();
	});
});
