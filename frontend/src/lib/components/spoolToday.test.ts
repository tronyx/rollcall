// @vitest-environment jsdom
// The screens that start a spool's purchase date on today start it on your
// own day, not the UTC one: late in the evening west of Greenwich, UTC is
// already tomorrow.
import { fireEvent, render, screen } from '@testing-library/svelte';
import { afterAll, beforeAll, describe, expect, it, vi } from 'vitest';
import { makeSpool } from '#lib/testing/fixtures.ts';
import { fakeServer } from '#lib/testing/server.ts';
import { emptyForm } from '#lib/util/addSpoolForm.ts';
import OrderImportModal from './OrderImportModal.svelte';
import RefillDialog from './RefillDialog.svelte';

// jsdom has no modal dialogs: opening one just sets `open`.
HTMLDialogElement.prototype.showModal = function () {
	this.open = true;
};
HTMLDialogElement.prototype.close = function () {
	this.open = false;
};

const zone = process.env.TZ;
beforeAll(() => {
	process.env.TZ = 'America/Los_Angeles';
	// 9 pm on the 27th in Los Angeles: 5 am on the 28th in UTC.
	vi.useFakeTimers({ toFake: ['Date'] });
	vi.setSystemTime(new Date('2026-12-28T05:00:00Z'));
});
afterAll(() => {
	vi.useRealTimers();
	if (zone === undefined) delete process.env.TZ;
	else process.env.TZ = zone;
});

describe("a new spool's purchase date", () => {
	it('starts on your day when you add a spool', () => {
		expect(emptyForm('').purchase_date).toBe('2026-12-27');
	});

	it('starts on your day when you buy one again', () => {
		render(RefillDialog, {
			open: true,
			spool: makeSpool({}),
			onCreated: () => {},
			onMerged: () => {}
		});
		expect((screen.getByLabelText('Bought on') as HTMLInputElement).value).toBe('2026-12-27');
	});

	it('starts on your day when you import an order', async () => {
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
			locations: [],
			onCreated: () => {}
		});
		await fireEvent.input(screen.getByRole('textbox'), {
			target: { value: 'Bambu PLA Basic Black 1kg x1' }
		});
		await fireEvent.click(screen.getByRole('button', { name: 'Read the order' }));
		const on = (await screen.findByLabelText('Bought on')) as HTMLInputElement;
		expect(on.value).toBe('2026-12-27');
	});
});
