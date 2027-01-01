// @vitest-environment jsdom
import { fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import { beforeAll, describe, expect, it, vi } from 'vitest';
import type { Print, PrintSlot, Spool } from '#lib/api/types.ts';
import { PrintsView } from '#lib/state/printsView.svelte.ts';
import { makeSpool } from '#lib/testing/fixtures.ts';
import { fakeServer } from '#lib/testing/server.ts';
import PrintCard from './PrintCard.svelte';

beforeAll(() => {
	// jsdom has no layout, so nothing to scroll.
	Element.prototype.scrollIntoView = () => {};
});

const black = { brand_name: 'Bambu Lab', material_code: 'PLA', product_name: 'PLA Basic' };
const lotA = makeSpool({ ...black, id: 'a', filament_id: 'f1', lot_number: 'A123' });
const lotB = makeSpool({ ...black, id: 'b', filament_id: 'f1', lot_number: 'B456' });
const lotA2 = makeSpool({ ...black, id: 'a2', filament_id: 'f1', lot_number: ' a123' });

function slot(n: number, over: Partial<PrintSlot>): PrintSlot {
	return {
		slot: n,
		grams: 100,
		profile_name: null,
		filament_type: 'PLA',
		color_hex: '#111111',
		status: 'pending',
		spool_id: null,
		weight_event_id: null,
		printer_slot: null,
		printer_slot_label: null,
		estimated_grams: null,
		profile_filament_id: null,
		spool: null,
		filament_id: null,
		used: null,
		cost: null,
		currency: null,
		...over
	} as PrintSlot;
}

function print(over: Partial<Print>): Print {
	return {
		id: 'p1',
		name: 'Big vase',
		slicer: null,
		printer_preset: null,
		created_at: '2026-12-01T00:00:00Z',
		started_at: null,
		finished_at: '2026-12-01T02:00:00Z',
		awaiting_print: false,
		printer_id: null,
		printer_name: null,
		project_id: null,
		project_name: null,
		model_id: null,
		model_name: null,
		outcome: 'success',
		failure_reason: null,
		failure_note: null,
		duration_s: null,
		power_cost: null,
		power_currency: null,
		power_wh: null,
		photo_count: 0,
		pieces: null,
		objects: null,
		objects_skipped: 0,
		skipped_grams: null,
		skipped_at: null,
		slots: [],
		mixed_lots: false,
		mixed_lot_filaments: [],
		orders: [],
		...over
	} as Print;
}

/** What the card asks of the page, with `picked` the spool each waiting slot takes. */
function fakeView(open: boolean, choices: Spool[], picked: Record<number, string> = {}) {
	return {
		isOpen: () => open,
		toggle: vi.fn(),
		orderOf: () => null,
		openOrders: [],
		projects: [],
		models: [],
		busy: null,
		typed: {},
		picked: {},
		ready: () => [],
		choicesFor: () => choices,
		gramsOf: (_p: Print, s: PrintSlot) => s.grams,
		spoolFor: (_p: Print, s: PrintSlot) => picked[s.slot] ?? choices[0]?.id,
		short: () => null,
		remember: {},
		spools: choices,
		act: vi.fn(async (_k: string, fn: () => unknown) => {
			await fn();
			return true;
		})
	} as unknown as PrintsView;
}

const taken = (s: Spool) =>
	slot(1, {
		status: 'logged',
		spool_id: s.id,
		spool: { ...s, cost: null, currency: 'EUR' }
	});

describe('a print from more than one lot', () => {
	it('has a badge on the folded card', () => {
		render(PrintCard, {
			view: fakeView(false, []),
			print: print({
				slots: [taken(lotA), { ...taken(lotB), slot: 2 }],
				mixed_lots: true,
				mixed_lot_filaments: [
					{ filament_id: 'f1', name: 'Bambu Lab PLA Basic · Black', lots: ['A123', 'B456'] }
				]
			})
		});
		const badge = screen.getByText('Mixed lots');
		expect(badge.getAttribute('title')).toBe(
			'Spools from different lots: Bambu Lab PLA Basic · Black (lots A123, B456). Color may differ.'
		);
	});

	it('says which lots without hovering: to screen readers, and by opening the card', async () => {
		const view = fakeView(false, []);
		const p = print({
			slots: [taken(lotA), { ...taken(lotB), slot: 2 }],
			mixed_lots: true,
			mixed_lot_filaments: [
				{ filament_id: 'f1', name: 'Bambu Lab PLA Basic · Black', lots: ['A123', 'B456'] }
			]
		});
		render(PrintCard, { view, print: p });
		const badge = screen.getByRole('button', {
			name: 'Mixed lots',
			description:
				'Spools from different lots: Bambu Lab PLA Basic · Black (lots A123, B456). Color may differ.'
		});
		expect(badge.getAttribute('aria-expanded')).toBe('false');
		badge.focus();
		await fireEvent.click(badge);
		expect(view.toggle).toHaveBeenCalledWith(p);
		// The badge goes once the card opens: focus stays on the card.
		await waitFor(() =>
			expect(document.activeElement).toBe(screen.getByRole('button', { name: 'Big vase' }))
		);
	});

	it('shows the lots as text once a sliced print waiting for its printer is opened', () => {
		render(PrintCard, {
			view: fakeView(true, []),
			print: print({
				awaiting_print: true,
				slots: [
					slot(1, { spool_id: 'a', spool: { ...lotA, cost: null, currency: 'EUR' } }),
					slot(2, { spool_id: 'b', spool: { ...lotB, cost: null, currency: 'EUR' } })
				],
				mixed_lots: true,
				mixed_lot_filaments: [
					{ filament_id: 'f1', name: 'Bambu Lab PLA Basic · Black', lots: ['A123', 'B456'] }
				]
			})
		});
		expect(screen.getByText(/different lots/).textContent).toContain('(lots A123, B456)');
	});

	it('has no badge when its lots match', () => {
		render(PrintCard, {
			view: fakeView(false, []),
			print: print({ slots: [taken(lotA), { ...taken(lotA2), slot: 2 }] })
		});
		expect(screen.queryByText('Mixed lots')).toBeNull();
	});

	it('warns while a spool of another lot is picked for a waiting slot', () => {
		render(PrintCard, {
			view: fakeView(true, [lotA2, lotB], { 2: 'b' }),
			print: print({ slots: [taken(lotA), slot(2, {})] })
		});
		const warning = screen.getByText(/different lots/);
		expect(warning.textContent?.trim()).toBe(
			'Spools from different lots: Bambu Lab PLA Basic · Black (lots A123, B456). Color may differ.'
		);
		expect(warning.closest('[role="status"]')).not.toBeNull();
	});

	it("doesn't warn when the picked spool is from the same lot", () => {
		render(PrintCard, {
			view: fakeView(true, [lotA2, lotB], { 2: 'a2' }),
			print: print({ slots: [taken(lotA), slot(2, {})] })
		});
		expect(screen.queryByText(/different lots/)).toBeNull();
	});
});

describe('a filament whose spool ran out partway', () => {
	/** The nth filament's row: the innermost list items (the card is one too). */
	const row = (n: number) =>
		screen.getAllByRole('listitem').filter((li) => !li.querySelector('li'))[n];

	it('offers the split on a logged filament, and not on a skipped one or a slice', () => {
		const { unmount } = render(PrintCard, {
			view: fakeView(true, [lotA, lotB]),
			print: print({ slots: [taken(lotA), slot(2, { status: 'skipped' })] })
		});
		expect(screen.getAllByRole('button', { name: 'Ran out partway' })).toHaveLength(1);
		unmount();
		render(PrintCard, {
			view: fakeView(true, [lotA, lotB]),
			print: print({ awaiting_print: true, slots: [slot(1, {})] })
		});
		expect(screen.queryByRole('button', { name: 'Ran out partway' })).toBeNull();
	});

	it('undoes the split from its last part, and splits only that one again', async () => {
		const asked = fakeServer(() => ({}));
		const first = { ...taken(lotA), grams: 80 };
		const last = { ...taken(lotB), slot: 2, grams: 20, split_from: 1 };
		const view = fakeView(true, [lotA, lotB]);
		view.notice = 'Split it.';
		render(PrintCard, {
			view,
			print: print({ slots: [first, last] })
		});
		expect(within(row(0)).queryByRole('button', { name: 'Undo split' })).toBeNull();
		expect(within(row(0)).queryByRole('button', { name: 'Ran out partway' })).toBeNull();
		expect(within(row(1)).getByRole('button', { name: 'Ran out partway' })).toBeTruthy();
		// Both rows are the same slot of the printer.
		expect(row(1).textContent).toContain('Filament 1');
		await fireEvent.click(within(row(1)).getByRole('button', { name: 'Undo split' }));
		expect(asked).toEqual([{ method: 'DELETE', path: '/prints/p1/slots/2/split', body: null }]);
		expect(view.notice).toBeNull();
		vi.unstubAllGlobals();
	});

	it("doesn't offer to remove a part that waits", () => {
		render(PrintCard, {
			view: fakeView(true, [lotA, lotB]),
			print: print({ slots: [taken(lotA), slot(2, { split_from: 1 })] })
		});
		expect(screen.queryByRole('button', { name: 'Remove' })).toBeNull();
		expect(screen.getByRole('button', { name: 'Undo split' })).toBeTruthy();
	});
});

describe('a filament whose spool the printer showed running out', () => {
	const old = makeSpool({ ...black, id: 'old', filament_id: 'f1', label_code: '12' });
	const fresh = makeSpool({ ...black, id: 'new', filament_id: 'f1', label_code: '15' });
	const offer = {
		grams: 49.52,
		ran_out_at: 82,
		ran_out_spool_id: 'old',
		spool_id: 'new'
	} satisfies Partial<PrintSlot>;

	it('says where and how much, and takes nothing by itself', async () => {
		const asked = fakeServer(() => print({}));
		render(PrintCard, {
			view: fakeView(true, [old, fresh]),
			print: print({ slots: [slot(1, offer)] })
		});
		expect(screen.getByText('estimate')).toBeTruthy();
		expect(screen.getByText('Ran out at 82%, about 40.61 g')).toBeTruthy();
		expect(screen.getByText(/#12 ran out and .*#15 finished it/)).toBeTruthy();
		expect(screen.getByRole('button', { name: 'Check and split' })).toBeTruthy();
		// Not taken whole from one spool before this is answered.
		expect(screen.queryByRole('button', { name: /^Take/ })).toBeNull();
		await fireEvent.click(screen.getByRole('button', { name: "It didn't run out" }));
		expect(asked).toEqual([{ method: 'DELETE', path: '/prints/p1/slots/1/ran-out', body: null }]);
	});

	it('tells two spools with the same name apart by what is left', () => {
		const same = { ...black, filament_id: 'f1', label_code: null };
		render(PrintCard, {
			view: fakeView(true, [
				makeSpool({ ...same, id: 'old', remaining_weight_g: 52 }),
				makeSpool({ ...same, id: 'new', remaining_weight_g: 1000 })
			]),
			print: print({ slots: [slot(1, offer)] })
		});
		expect(
			screen.getByText(/\(52 g left\) ran out and .*\(1,?000 g left\) finished it/)
		).toBeTruthy();
	});

	it('asks for the spool that is not known', () => {
		const show = (over: Partial<PrintSlot>) =>
			render(PrintCard, {
				view: fakeView(true, [old, fresh]),
				print: print({ slots: [slot(1, { ...offer, ...over })] })
			});
		show({ spool_id: null, ran_out_again_at: 90 });
		expect(screen.getByText(/Say which spool you put in/)).toBeTruthy();
		expect(screen.getByText(/It ran out again at 90%/)).toBeTruthy();
		show({ ran_out_spool_id: null });
		expect(screen.getByText(/Say which spool ran out\./)).toBeTruthy();
	});

	it('waits for its grams without saying how much', () => {
		render(PrintCard, {
			view: fakeView(true, [old, fresh]),
			print: print({ slots: [slot(1, { ...offer, grams: null })] })
		});
		expect(screen.getByText('Ran out at 82%')).toBeTruthy();
		expect(screen.getByLabelText('Grams used from slot 1')).toBeTruthy();
	});

	it('is said on the second part when that ran out too', () => {
		render(PrintCard, {
			view: fakeView(true, [old, fresh]),
			print: print({
				slots: [taken(old), { ...taken(fresh), slot: 2, split_from: 1, ran_out_again_at: 90 }]
			})
		});
		expect(screen.getByText('Ran out again at 90%')).toBeTruthy();
		expect(screen.getByRole('button', { name: 'Split this part' })).toBeTruthy();
	});

	it('is not among what Take all takes', () => {
		const view = new PrintsView({ onlyPending: false, projectId: '' });
		view.spools = [old, fresh];
		const p = print({ slots: [slot(1, offer), slot(2, {}), slot(3, {})] });
		view.prints = [p];
		expect(view.ready(p).map((s) => s.slot)).toEqual([2, 3]);
		// A second spool that ran out keeps the card open, though all is logged.
		const again = { ...taken(fresh), ran_out_again_at: 90 };
		expect(view.isOpen(print({ slots: [taken(old)] }))).toBe(false);
		expect(view.isOpen(print({ slots: [taken(old), { ...again, slot: 2 }] }))).toBe(true);
	});
});
