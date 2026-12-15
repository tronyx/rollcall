// @vitest-environment jsdom
import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { tick } from 'svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { CatalogEntry, CatalogMatch, ScanResult } from '#lib/api/types.ts';
import { makeSpool, makeUser } from '#lib/testing/fixtures.ts';
import { fakeServer } from '#lib/testing/server.ts';
import { session } from '#lib/state/session.svelte.ts';
import { addingFor, scanned } from '#lib/state/scan.svelte.ts';
import ScanDialog from './ScanDialog.svelte';

vi.mock('$app/navigation', () => ({ goto: vi.fn() }));

// jsdom has no modal dialogs: opening one just sets `open`.
HTMLDialogElement.prototype.showModal = function () {
	this.open = true;
};
HTMLDialogElement.prototype.close = function () {
	this.open = false;
	this.dispatchEvent(new Event('close'));
};

const result = (over: Partial<ScanResult> = {}): ScanResult => ({
	code: '0012345678905',
	spool_id: null,
	filament: null,
	spools: [],
	restock_from: null,
	catalog: [],
	...over
});
const filament = {
	id: 'fil-1',
	brand_name: 'Polymaker',
	material_code: 'PLA',
	product_name: 'PolyTerra',
	color_name: 'Teal',
	color_hex: '#008080'
};

async function scan(answer: (path: string) => unknown) {
	fakeServer((a) => answer(a.path));
	render(ScanDialog);
	scanned.text = '012345678905';
	await tick();
}

afterEach(() => {
	vi.unstubAllGlobals();
	session.user = null;
	addingFor.code = null;
	addingFor.match = null;
});

describe('the scan dialog', () => {
	it('offers to add a new spool for a code it does not know', async () => {
		session.user = makeUser('member');
		await scan((path) => (path.startsWith('/barcodes/') ? result() : []));
		await fireEvent.click(await screen.findByRole('button', { name: 'Add a new spool' }));
		// The Spools page opens "Add spool" and links the code on save.
		expect(addingFor.code).toBe('0012345678905');
	});

	it('adds another spool of a linked filament, even with none left', async () => {
		session.user = makeUser('member');
		const spool = makeSpool({ id: 'spool-9', color_name: 'Teal', spool_weight_g: 1000 });
		await scan((path) =>
			path.startsWith('/barcodes/')
				? result({ filament, restock_from: 'spool-9' })
				: path === '/spools/spool-9'
					? { body: spool }
					: []
		);
		expect(await screen.findByText('You have none of it left.')).toBeTruthy();
		await fireEvent.click(screen.getByRole('button', { name: 'Add another' }));
		// "Add spool(s)" opens for the newest spool of that filament.
		await waitFor(() => expect(screen.queryByRole('button', { name: 'Add another' })).toBeNull());
		// "Add spool(s)" asks only what changes from one purchase to the next.
		expect(await screen.findByLabelText('How many')).toBeTruthy();
	});

	const match = (color: string, weight_g = 1000): CatalogMatch => ({
		entry: {
			id: `ofd-${color}`,
			source: 'ofd',
			brand_name: 'Prusament',
			material_code: 'PLA',
			product_name: 'PLA',
			color_name: color,
			color_hex: '#3D3E3D',
			color_hexes: [],
			finish: null,
			multi_color: null,
			td_value: null,
			density_g_cm3: null,
			nozzle_temp_min_c: null,
			nozzle_temp_max_c: null,
			bed_temp_min_c: null,
			bed_temp_max_c: null,
			print_speed_min_mm_s: null,
			print_speed_max_mm_s: null,
			drying_temp_c: null,
			drying_time_min: null,
			discontinued: false,
			sizes: []
		} as CatalogEntry,
		size: {
			weight_g,
			diameter_mm: 1.75,
			tare_g: 193,
			discontinued: false,
			from_id: null,
			barcodes: ['8594173675339']
		}
	});

	it('a box in the catalog offers Add spool', async () => {
		session.user = makeUser('member');
		const galaxy = match('Galaxy Black');
		await scan((path) => (path.startsWith('/barcodes/') ? result({ catalog: [galaxy] }) : []));
		expect(await screen.findByText('In the catalog')).toBeTruthy();
		expect(screen.getByText('Prusament PLA Galaxy Black')).toBeTruthy();
		expect(screen.getByText('1 kg · 1.75 mm')).toBeTruthy();
		expect(screen.getByRole('list', { name: 'In the catalog' })).toBeTruthy();
		await fireEvent.click(
			screen.getByRole('button', { name: 'Add spool: Prusament PLA Galaxy Black, 1 kg · 1.75 mm' })
		);
		// The Spools page opens "Add spool" filled in from it, and links the code on save.
		expect(addingFor.code).toBe('0012345678905');
		expect(addingFor.match).toEqual(galaxy);
	});

	it('offers each catalog filament a code is on', async () => {
		session.user = makeUser('member');
		await scan((path) =>
			path.startsWith('/barcodes/')
				? result({ catalog: [match('Galaxy Black'), match('Jet Black', 250)] })
				: []
		);
		expect(await screen.findByText('250 g · 1.75 mm')).toBeTruthy();
		expect(screen.getAllByRole('button', { name: /^Add spool:/ })).toHaveLength(2);
		expect(screen.getByRole('button', { name: /Jet Black, 250 g/ })).toBeTruthy();
	});

	it('shows a view-only account the catalog filament, without Add spool', async () => {
		session.user = makeUser('viewer');
		await scan((path) =>
			path.startsWith('/barcodes/') ? result({ catalog: [match('Galaxy Black')] }) : []
		);
		expect(await screen.findByText('Prusament PLA Galaxy Black')).toBeTruthy();
		expect(screen.queryByRole('button', { name: /^Add spool/ })).toBeNull();
	});

	it('offers a view-only account neither', async () => {
		session.user = makeUser('viewer');
		await scan((path) =>
			path.startsWith('/barcodes/') ? result({ filament, restock_from: 'spool-9' }) : []
		);
		expect(await screen.findByText('None of it is left.')).toBeTruthy();
		expect(screen.queryByRole('button', { name: 'Add another' })).toBeNull();
		expect(screen.queryByRole('button', { name: 'Add a new spool' })).toBeNull();
	});
});
