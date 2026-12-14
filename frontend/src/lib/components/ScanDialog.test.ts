// @vitest-environment jsdom
import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { tick } from 'svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { ScanResult } from '#lib/api/types.ts';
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
