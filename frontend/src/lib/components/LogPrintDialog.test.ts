// @vitest-environment jsdom
import { fireEvent, render, screen } from '@testing-library/svelte';
import { afterEach, beforeAll, describe, expect, it, vi } from 'vitest';
import { makeSpool } from '#lib/testing/fixtures.ts';
import { fakeServer } from '#lib/testing/server.ts';
import LogPrintDialog from './LogPrintDialog.svelte';

beforeAll(() => {
	HTMLDialogElement.prototype.showModal = function () {
		this.open = true;
	};
	HTMLDialogElement.prototype.close = function () {
		this.open = false;
		this.dispatchEvent(new Event('close'));
	};
	// jsdom has no layout, so nothing to scroll.
	Element.prototype.scrollIntoView = () => {};
});

afterEach(() => vi.unstubAllGlobals());

const black = { brand_name: 'Bambu Lab', material_code: 'PLA', product_name: 'PLA Basic' };
const lotA = makeSpool({
	...black,
	id: 'a',
	label_code: 'A',
	filament_id: 'f1',
	lot_number: 'A123'
});
const lotB = makeSpool({
	...black,
	id: 'b',
	label_code: 'B',
	filament_id: 'f1',
	lot_number: 'B456'
});
const sameLot = makeSpool({
	...black,
	id: 'c',
	label_code: 'C',
	filament_id: 'f1',
	lot_number: 'a123 '
});

/** Opens the dialog from spool A, then picks `code` for the second filament. */
async function pickSecond(code: string) {
	fakeServer((a) => (a.path.startsWith('/spools') ? [lotA, lotB, sameLot] : null));
	render(LogPrintDialog, { open: true, spoolId: 'a', onLogged: () => {} });
	const field = await screen.findByRole('combobox', { name: 'Spool for filament 2' });
	await fireEvent.focus(field);
	const option = screen
		.getAllByRole('option')
		.find((o) => o.textContent?.includes(`#${code}`)) as HTMLElement;
	await fireEvent.pointerDown(option);
}

describe('logging a print by hand', () => {
	it('warns when two spools of one filament are from different lots', async () => {
		await pickSecond('B');
		const warning = await screen.findByText(/different lots/);
		expect(warning.textContent?.trim()).toBe(
			'Spools from different lots: Bambu Lab PLA Basic · Black (lots A123, B456). Color may differ.'
		);
		// It warns only: the print can still be logged.
		expect(screen.getByRole('button', { name: 'Log print' })).toBeTruthy();
	});

	it("doesn't warn for the same lot", async () => {
		await pickSecond('C');
		expect(screen.queryByText(/different lots/)).toBeNull();
	});
});
