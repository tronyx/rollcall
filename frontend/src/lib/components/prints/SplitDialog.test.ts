// @vitest-environment jsdom
import { fireEvent, render, screen } from '@testing-library/svelte';
import { afterEach, beforeAll, describe, expect, it, vi } from 'vitest';
import type { Print, PrintSlot, Spool } from '#lib/api/types.ts';
import { makeSpool } from '#lib/testing/fixtures.ts';
import { fakeServer, refusal } from '#lib/testing/server.ts';
import SplitDialog from './SplitDialog.svelte';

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

const oak = {
	brand_name: 'SUNLU',
	material_code: 'PETG',
	product_name: null,
	color_name: 'Oak',
	filament_id: 'oak'
};
const old = makeSpool({ ...oak, id: 'old', label_code: '12', remaining_weight_g: 20 });
const fresh = makeSpool({ ...oak, id: 'new', label_code: '15', remaining_weight_g: 1000 });
const used = makeSpool({
	...oak,
	id: 'used',
	label_code: '9',
	status: 'empty',
	remaining_weight_g: 0
});
const all = [old, fresh, used];

function slot(n: number, over: Partial<PrintSlot> = {}): PrintSlot {
	return {
		slot: n,
		grams: 49.52,
		status: 'logged',
		spool_id: 'old',
		filament_id: 'oak',
		profile_filament_id: null,
		profile_name: null,
		filament_type: 'PETG',
		color_hex: '#aa8866',
		split_from: null,
		estimated_grams: null,
		...over
	} as PrintSlot;
}

function show(slots: PrintSlot[], n = slots[0].slot, spools: Spool[] = all) {
	const onsplit = vi.fn();
	const print = { id: 'p1', name: 'Caddy', slots } as Print;
	render(SplitDialog, {
		open: true,
		print,
		slot: slots.find((s) => s.slot === n)!,
		spools,
		grams: slots.find((s) => s.slot === n)!.grams,
		spoolId: 'old',
		remember: true,
		onsplit
	});
	return onsplit;
}

const field = (name: RegExp | string) => screen.getByLabelText(name) as HTMLInputElement;
const percent = () => field('Percent of the print done when it ran out');
const oldGrams = () => field('Grams from the spool that ran out');
const newGrams = () => field('Grams from the spool that finished it');
const type = (el: HTMLElement, value: string) => fireEvent.input(el, { target: { value } });
const button = () => screen.getByRole('button', { name: 'Split it' }) as HTMLButtonElement;

async function pick(label: string, code: string) {
	await fireEvent.focus(screen.getByRole('combobox', { name: label }));
	const option = screen.getAllByRole('option').find((o) => o.textContent?.includes(`#${code}`))!;
	await fireEvent.pointerDown(option);
}

describe('splitting a filament', () => {
	it('keeps the percent and the grams of both spools together', async () => {
		show([slot(1)]);
		expect(button().disabled).toBe(true);
		await type(percent(), '82');
		expect(oldGrams().value).toBe('40.61');
		expect(newGrams().value).toBe('8.91');
		await type(newGrams(), '24.76');
		expect(oldGrams().value).toBe('24.76');
		expect(percent().value).toBe('50');
		await type(oldGrams(), '49.51');
		expect(newGrams().value).toBe('0.01');
		expect(button().disabled).toBe(false);
	});

	it.each(['0', '100', '120', '-3', ''])("doesn't take %s%%", async (v) => {
		show([slot(1)]);
		await type(percent(), v);
		expect(button().disabled).toBe(true);
	});

	it('sends the split, and the spool that ran out is empty unless told otherwise', async () => {
		const asked = fakeServer(() => ({ id: 'p1', slots: [] }));
		const onsplit = show([slot(1)]);
		await type(percent(), '82');
		expect((screen.getByRole('checkbox') as HTMLInputElement).checked).toBe(true);
		await fireEvent.click(button());
		await vi.waitFor(() => expect(onsplit).toHaveBeenCalledOnce());
		expect(asked).toEqual([
			{
				method: 'POST',
				path: '/prints/p1/slots/1/split',
				body: {
					ran_out_spool_id: 'old',
					finished_spool_id: 'new',
					finished_grams: 8.91,
					emptied: true,
					remember: true
				}
			}
		]);
	});

	it('asks which spool ran out when the print was logged on a nearly full one', async () => {
		const asked = fakeServer(() => ({ id: 'p1', slots: [] }));
		show([slot(1, { spool_id: 'new' })]);
		await type(percent(), '82');
		// Never guessed: the one that ran out is marked empty.
		expect(button().disabled).toBe(true);
		// A spool already marked empty can be the one.
		await pick('Spool that ran out', '9');
		await fireEvent.click(button());
		await vi.waitFor(() => expect(asked).toHaveLength(1));
		expect(asked[0].body).toMatchObject({ ran_out_spool_id: 'used', finished_spool_id: 'new' });
	});

	it('swaps the spools when one is picked on the other side', async () => {
		const asked = fakeServer(() => ({ id: 'p1', slots: [] }));
		show([slot(1)]);
		await pick('Spool that ran out', '15');
		await type(percent(), '82');
		await fireEvent.click(button());
		await vi.waitFor(() => expect(asked).toHaveLength(1));
		expect(asked[0].body).toMatchObject({ ran_out_spool_id: 'new', finished_spool_id: 'old' });
	});

	it('asks for the grams first when the filament has none', async () => {
		const asked = fakeServer(() => ({ id: 'p1', slots: [] }));
		show([slot(1, { grams: null, status: 'pending', spool_id: null })]);
		expect(percent().disabled).toBe(true);
		await type(field('Grams this filament used in all'), '50');
		await type(percent(), '80');
		expect(newGrams().value).toBe('10');
		await fireEvent.click(button());
		await vi.waitFor(() => expect(asked).toHaveLength(1));
		expect(asked[0].body).toMatchObject({ grams: 50, finished_grams: 10 });
	});

	it('counts a second split from the start of the print', async () => {
		show(
			[
				slot(1, { grams: 40.61, spool_id: 'used' }),
				slot(2, { grams: 8.91, split_from: 1, spool_id: 'old' })
			],
			2
		);
		// This spool only started at 82%.
		await type(percent(), '80');
		expect(button().disabled).toBe(true);
		await type(percent(), '95');
		expect(newGrams().value).toBe('2.48');
		expect(oldGrams().value).toBe('6.43');
	});

	it('says the percent is rougher with several filaments, but not for parts of one', () => {
		show([slot(1), slot(2)]);
		expect(screen.getByText(/more than one filament/)).toBeTruthy();
	});

	it("says nothing of it for one filament's parts", () => {
		show([slot(1), slot(2, { split_from: 1 })], 2);
		expect(screen.queryByText(/more than one filament/)).toBeNull();
	});

	it('says when the new spool has less than its part', async () => {
		show([slot(1, { spool_id: 'new' })]);
		await pick('Spool that finished it', '12');
		await pick('Spool that ran out', '15');
		await type(percent(), '10');
		expect(screen.getByText(/Only 20 g is left on/)).toBeTruthy();
	});

	it('shows what the server refused and stays open', async () => {
		fakeServer(() => refusal(409, 'conflict', 'This filament changed.'));
		const onsplit = show([slot(1)]);
		await type(percent(), '82');
		await fireEvent.click(button());
		expect(await screen.findByText('This filament changed.')).toBeTruthy();
		expect(onsplit).not.toHaveBeenCalled();
	});

	it('is filled in from what the printer showed', async () => {
		const spools = [old, { ...fresh, filament_id: 'other' }, makeSpool({ ...oak, id: 'third' })];
		const offer = { status: 'pending', ran_out_at: 82, ran_out_spool_id: 'old' } as const;
		show([slot(1, { ...offer, spool_id: 'new' })], 1, spools);
		expect(percent().value).toBe('82');
		expect(oldGrams().value).toBe('40.61');
		expect(newGrams().value).toBe('8.91');
		expect(screen.getByText(/estimate from what the printer showed/)).toBeTruthy();
		expect(button().disabled).toBe(false);
	});

	it('asks for a spool the printer could not tell, and guesses none', async () => {
		const offer = { status: 'pending', ran_out_at: 82, spool_id: null } as const;
		show([slot(1, { ...offer, ran_out_spool_id: 'old' })]);
		expect(percent().value).toBe('82');
		expect(button().disabled).toBe(true);
		await pick('Spool that finished it', '15');
		expect(button().disabled).toBe(false);
	});

	it('splits the second part where its spool ran out too', async () => {
		show(
			[
				slot(1, { grams: 24.76 }),
				slot(2, { grams: 24.76, split_from: 1, spool_id: 'new', ran_out_again_at: 75 })
			],
			2
		);
		expect(percent().value).toBe('75');
		expect(newGrams().value).toBe('12.38');
		// The spool it was taken from is the one that ran out; the other is asked for.
		expect(button().disabled).toBe(true);
	});
});
