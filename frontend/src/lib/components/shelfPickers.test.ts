// @vitest-environment jsdom
// Every picker that moves a spool offers the Shelf, by whatever name it has:
// renamed, it's marked as the Shelf.
import { fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import { SvelteSet } from 'svelte/reactivity';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { Location } from '#lib/api/types.ts';
import { lookups } from '#lib/state/lookups.svelte.ts';
import { printerList } from '#lib/state/printers.svelte.ts';
import { SpoolView } from '#lib/state/spoolView.svelte.ts';
import { makeSpool } from '#lib/testing/fixtures.ts';
import { fakeServer } from '#lib/testing/server.ts';
import AddSpoolPlacement from './AddSpoolPlacement.svelte';
import BatchBar from './home/BatchBar.svelte';
import MoveDialog from './MoveDialog.svelte';
import OrderImportModal from './OrderImportModal.svelte';
import SpoolEditForm from './SpoolEditForm.svelte';
import SpoolPlacement from './spool/SpoolPlacement.svelte';

// jsdom has no modal dialogs: opening one just sets `open`.
HTMLDialogElement.prototype.showModal = function () {
	this.open = true;
};
HTMLDialogElement.prototype.close = function () {
	this.open = false;
};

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
		kind: 'shelf',
		...over
	} as Location;
}

const shelf = place({ id: 'l1', name: 'Shelf', is_shelf: true });
const renamed = place({ id: 'l1', name: 'Garage rack', is_shelf: true });
const box = place({ id: 'l2', name: 'Dry box', kind: 'dry_box' });
/** An AMS slot that holds one spool, and has one. */
const slot = place({ id: 'l3', name: 'AMS slot 1', kind: 'ams_slot', capacity: 1, spools_here: 1 });

const options = (select: HTMLElement) =>
	[...(select as HTMLSelectElement).options].map((o) => o.textContent?.trim() ?? '');

afterEach(() => {
	vi.unstubAllGlobals();
	printerList.printers = [];
	lookups.locations.set([]);
});

describe.each([
	['called Shelf', shelf, 'Shelf'],
	['renamed', renamed, 'Garage rack (the Shelf)']
])('the Shelf %s', (_, theShelf, label) => {
	it('is offered by the move to of picked spools', () => {
		fakeServer(() => []);
		render(BatchBar, {
			shown: [makeSpool({ id: 'a' })],
			more: false,
			picked: new SvelteSet(['a']),
			locations: [theShelf, box],
			ondone: () => {},
			onchanged: () => {}
		});
		const to = screen.getByRole('combobox', { name: 'Move the selected spools to' });
		expect(options(to)).toContain(label);
	});

	it("is offered on a spool's page", () => {
		fakeServer(({ path }) => (path === '/locations' ? [theShelf, box] : []));
		lookups.locations.set([theShelf, box]);
		const spool = makeSpool({ location_id: 'l2', location_name: 'Dry box' });
		const view = new SpoolView();
		view.spool = spool;
		render(SpoolPlacement, { view, spool });
		expect(options(screen.getByRole('combobox', { name: 'Location' }))).toContain(label);
	});

	it("is offered by a spool's edit form", () => {
		fakeServer(() => []);
		render(SpoolEditForm, {
			spool: makeSpool({ location_id: 'l2', location_name: 'Dry box' }),
			locations: [theShelf, box],
			onSaved: () => {},
			onCancel: () => {}
		});
		const where = screen.getByText('Location').closest('label') as HTMLElement;
		expect(options(within(where).getByRole('combobox'))).toContain(label);
	});

	it('is offered for moving out a spool in the way', async () => {
		const occupant = makeSpool({ id: 'in-the-way', location_id: 'l3', color_name: 'Blue' });
		fakeServer(({ path }) => (path.startsWith('/spools?') ? [occupant] : []));
		render(MoveDialog, {
			open: true,
			spool: makeSpool({ id: 'mover', location_id: 'l2' }),
			to: slot,
			locations: [theShelf, box, slot],
			onMoved: () => {}
		});
		const out = await screen.findByRole('combobox', { name: /move Blue out to/ });
		expect(options(out)).toContain(label);
	});

	it('is offered for the spools of an order', async () => {
		fakeServer(({ path }) =>
			path === '/orders/parse'
				? {
						items: [
							{
								line: 'Bambu PLA Basic Black 1kg x1',
								brand_name: 'Bambu Lab',
								material_code: 'PLA',
								color_name: 'Black',
								color_hex: '#000000',
								finish: null,
								weight_g: 1000,
								diameter_mm: 1.75,
								quantity: 1,
								unit_price: null,
								currency: null
							}
						]
					}
				: []
		);
		render(OrderImportModal, {
			open: true,
			materials: [],
			locations: [theShelf, box],
			onCreated: () => {}
		});
		await fireEvent.input(screen.getByRole('textbox'), {
			target: { value: 'Bambu PLA Basic Black 1kg x1' }
		});
		await fireEvent.click(screen.getByRole('button', { name: 'Read the order' }));
		const into = await screen.findByRole('combobox', { name: 'Put them in' });
		expect(options(into)).toContain(label);
	});

	it('is offered for a new spool, before the list of locations has it', async () => {
		fakeServer(() => []);
		render(AddSpoolPlacement, {
			status: 'sealed',
			locationId: 'l1',
			dryerId: '',
			dryerSlot: null,
			full: false,
			printerSlot: '',
			several: false,
			shelf: theShelf,
			locations: [],
			ownDrying: false
		});
		const where = screen.getByText('Location').closest('label') as HTMLElement;
		await waitFor(() => expect(options(within(where).getByRole('combobox'))).toContain(label));
	});
});

describe('a renamed Shelf', () => {
	it('goes by its name alone in a sentence', async () => {
		const occupant = makeSpool({ id: 'in-the-way', location_id: 'l1', color_name: 'Blue' });
		fakeServer(({ path }) => (path.startsWith('/spools?') ? [occupant] : []));
		const full = { ...renamed, capacity: 1, spools_here: 1 };
		render(MoveDialog, {
			open: true,
			spool: makeSpool({ id: 'mover', location_id: 'l2' }),
			to: full,
			locations: [full, box],
			onMoved: () => {}
		});
		const said = await screen.findByText(/holds one spool/);
		expect(said.textContent).toMatch(/^Garage rack holds one spool/);
	});

	it('is marked once, not on the locations inside it', () => {
		fakeServer(() => []);
		const inside = { ...box, parent_id: 'l1' };
		render(BatchBar, {
			shown: [makeSpool({ id: 'a' })],
			more: false,
			picked: new SvelteSet(['a']),
			locations: [renamed, inside],
			ondone: () => {},
			onchanged: () => {}
		});
		const to = screen.getByRole('combobox', { name: 'Move the selected spools to' });
		expect(options(to)).toEqual([
			'Move to…',
			'Garage rack (the Shelf)',
			'Garage rack › Dry box',
			'No location'
		]);
	});
});
