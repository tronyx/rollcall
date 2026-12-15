// @vitest-environment jsdom
import { fireEvent, render, screen } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { fakeServer } from '#lib/testing/server.ts';
import SpoolImportModal from './SpoolImportModal.svelte';

HTMLDialogElement.prototype.showModal = function () {
	this.open = true;
};
HTMLDialogElement.prototype.close = function () {
	this.open = false;
	this.dispatchEvent(new Event('close'));
};

const SPOOLMAN_CSV = [
	'archived,filament.color_hex,filament.diameter,filament.material,filament.name,filament.vendor.name,filament.weight,id,initial_weight,used_weight',
	'False,1E1E1E,1.75,PLA,Matte Black,Elegoo,1000,1,1000.0,400.5',
	'False,FF0000,1.75,PETG,Red,Sunlu,1000,2,1000.0,0'
].join('\n');

afterEach(() => vi.unstubAllGlobals());

describe('importing spools from a file', () => {
	it('reads a Spoolman export, adds its spools and says how many', async () => {
		const asked = fakeServer((a) => (a.path === '/spools/import' ? { created: 2 } : []));
		const onImported = vi.fn();
		render(SpoolImportModal, { open: true, onImported });

		const input = screen.getByLabelText('CSV or JSON file') as HTMLInputElement;
		const file = new File([SPOOLMAN_CSV], 'spools.csv', { type: 'text/csv' });
		await fireEvent.change(input, { target: { files: [file] } });

		expect(await screen.findByText('A Spoolman export')).toBeTruthy();
		await fireEvent.click(screen.getByRole('button', { name: 'Add 2 spools' }));

		expect(await screen.findByText('Added 2 spools.')).toBeTruthy();
		expect(asked.some((a) => a.method === 'POST' && a.path === '/spools/import')).toBe(true);
		expect(onImported).toHaveBeenCalledWith(2);
		expect(screen.getByRole('button', { name: 'Done' })).toBeTruthy();
	});
});
