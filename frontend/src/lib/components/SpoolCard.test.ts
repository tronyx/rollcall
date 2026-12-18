// @vitest-environment jsdom
import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { Spool, WeightEvent } from '#lib/api/types.ts';
import { session } from '#lib/state/session.svelte.ts';
import { makeSpool, makeUser } from '#lib/testing/fixtures.ts';
import { fakeServer, refusal, type Asked } from '#lib/testing/server.ts';
import SpoolCard from './SpoolCard.svelte';
import { printerList } from '#lib/state/printers.svelte.ts';

/** The server taking the weight off: the spool after it, and the event. */
function taking(spool: Spool) {
	return (a: Asked) => {
		const body = a.body as { delta_g: number; kind: WeightEvent['kind'] };
		const left = Math.max(0, spool.remaining_weight_g + body.delta_g);
		return {
			spool: { ...spool, remaining_weight_g: left, status: left ? spool.status : 'empty' },
			event: {
				id: 7,
				spool_id: spool.id,
				kind: body.kind,
				delta_g: left - spool.remaining_weight_g,
				weight_after_g: left,
				gross_reading_g: null,
				print_name: null,
				note: null,
				created_at: '2026-02-01T00:00:00Z'
			}
		};
	};
}

beforeEach(() => {
	session.user = makeUser();
});
afterEach(() => {
	session.user = null;
	vi.unstubAllGlobals();
});

describe('quick deduct on a spool card', () => {
	it('takes the amount on the button, and never empties the spool without asking', async () => {
		const spool = makeSpool({ remaining_weight_g: 600 });
		const asked = fakeServer(taking(spool));
		const onChanged = vi.fn();
		render(SpoolCard, { spool, onChanged });

		await fireEvent.click(screen.getByRole('button', { name: 'Take 10 g from Black' }));
		await waitFor(() => expect(onChanged).toHaveBeenCalledOnce());
		// (The card also reads your printers, once for the page.)
		expect(asked.filter((a) => a.method !== 'GET')).toEqual([
			{
				method: 'POST',
				path: `/spools/${spool.id}/weight`,
				body: { kind: 'quick_adjust', delta_g: -10, allow_empty: false }
			}
		]);
		expect(onChanged.mock.calls[0][0].remaining_weight_g).toBe(590);
		expect(screen.getByRole('status').textContent).toContain('10 g deducted');
	});

	it('undoes the deduction with a correction that names it', async () => {
		const spool = makeSpool({ remaining_weight_g: 600 });
		const asked = fakeServer(taking(spool));
		render(SpoolCard, { spool, onChanged: () => {} });

		await fireEvent.click(screen.getByRole('button', { name: 'Take 50 g from Black' }));
		await fireEvent.click(await screen.findByRole('button', { name: 'Undo' }));
		await waitFor(() => expect(asked).toHaveLength(2));
		expect(asked[1].body).toEqual({
			kind: 'correction',
			delta_g: 50,
			note: 'Undo event 7',
			undoes: 7
		});
		// Nothing left to undo.
		await waitFor(() => expect(screen.queryByRole('button', { name: 'Undo' })).toBeNull());
	});

	it('warns before taking more than is left, and takes the rest only when told to', async () => {
		const spool = makeSpool({ remaining_weight_g: 30, remaining_pct: 3 });
		const asked = fakeServer(taking(spool));
		const onChanged = vi.fn();
		render(SpoolCard, { spool, onChanged });

		await fireEvent.click(screen.getByRole('button', { name: 'Take 50 g from Black' }));
		expect(
			screen.getByText('Only 30 g is left, less than 50 g. Take the rest and mark it used up?')
		).toBeTruthy();
		// Asking is all it did.
		expect(asked).toEqual([]);

		await fireEvent.click(screen.getByRole('button', { name: 'Take the rest' }));
		await waitFor(() => expect(onChanged).toHaveBeenCalledOnce());
		expect(asked[0].body).toEqual({ kind: 'quick_adjust', delta_g: -50, allow_empty: true });
		expect(onChanged.mock.calls[0][0].status).toBe('empty');
		expect(screen.queryByText(/Take the rest and mark it used up/)).toBeNull();
	});

	it('takes nothing when the warning is cancelled', async () => {
		const spool = makeSpool({ remaining_weight_g: 30, remaining_pct: 3 });
		const asked = fakeServer(taking(spool));
		render(SpoolCard, { spool, onChanged: () => {} });

		await fireEvent.click(screen.getByRole('button', { name: 'Take 50 g from Black' }));
		await fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
		expect(screen.queryByText(/Take the rest/)).toBeNull();
		expect(asked).toEqual([]);
		// The buttons are back.
		expect(screen.getByRole('button', { name: 'Take 50 g from Black' })).toBeTruthy();
	});

	it("asks with the server's count when the spool holds less than the card knew", async () => {
		const spool = makeSpool({ remaining_weight_g: 600 });
		let first = true;
		const asked = fakeServer((a) => {
			if (first) {
				first = false;
				return refusal(409, 'would_empty', 'Only 4 g is left, less than the 10 g to take.');
			}
			return taking({ ...spool, remaining_weight_g: 4 })(a);
		});
		const onChanged = vi.fn();
		render(SpoolCard, { spool, onChanged });

		await fireEvent.click(screen.getByRole('button', { name: 'Take 10 g from Black' }));
		expect(
			await screen.findByText(
				"Only 4 g is left, less than the 10 g to take. Take what's there and mark it used up?"
			)
		).toBeTruthy();
		expect(onChanged).not.toHaveBeenCalled();

		await fireEvent.click(screen.getByRole('button', { name: 'Take the rest' }));
		await waitFor(() => expect(onChanged).toHaveBeenCalledOnce());
		expect(asked[1].body).toMatchObject({ delta_g: -10, allow_empty: true });
	});

	it('calls more than the spool ever held a typo, and takes nothing', async () => {
		const spool = makeSpool({ remaining_weight_g: 600, initial_weight_g: 1000 });
		const asked = fakeServer(taking(spool));
		render(SpoolCard, { spool, onChanged: () => {} });

		await fireEvent.click(screen.getByRole('button', { name: 'Take another amount from Black' }));
		const field = screen.getByRole('spinbutton');
		await fireEvent.input(field, { target: { value: '5000' } });
		await fireEvent.submit(field.closest('form')!);
		expect((await screen.findByRole('alert')).textContent).toContain(
			"That's more than this spool ever held (1,000 g)"
		);
		expect(asked).toEqual([]);
	});

	it('shows another failure as it is, with the buttons still there', async () => {
		const spool = makeSpool();
		fakeServer(() => refusal(409, 'conflict', 'This spool was archived.'));
		render(SpoolCard, { spool, onChanged: () => {} });

		await fireEvent.click(screen.getByRole('button', { name: 'Take 10 g from Black' }));
		expect((await screen.findByRole('alert')).textContent).toBe('This spool was archived.');
		expect(screen.getByRole('button', { name: 'Take 10 g from Black' })).toHaveProperty(
			'disabled',
			false
		);
	});

	it('offers no deduction to a view-only account, or on a spool shared to look at', () => {
		session.user = makeUser('viewer');
		const { unmount } = render(SpoolCard, { spool: makeSpool(), onChanged: () => {} });
		expect(screen.queryByRole('button', { name: /^Take/ })).toBeNull();
		unmount();

		session.user = makeUser();
		render(SpoolCard, {
			spool: makeSpool({ access: 'view', owner_username: 'kim' }),
			onChanged: () => {}
		});
		expect(screen.queryByRole('button', { name: /^Take/ })).toBeNull();
		expect(screen.getByText(/kim shared this spool with you to look at/)).toBeTruthy();
	});
});

describe('where a spool card says the spool is', () => {
	it('names the printer for a spool in a printer slot, not its location', () => {
		const spool = makeSpool({
			location_name: 'Shelf',
			in_printers: [{ printer_id: 'p1', printer_name: 'P1S', slot: 0 }]
		});
		render(SpoolCard, { spool, onChanged: () => {} });
		expect(screen.getByText('P1S')).toBeTruthy();
		expect(screen.queryByText('Shelf')).toBeNull();
	});

	it('names the location for a spool on the shelf', () => {
		render(SpoolCard, {
			spool: makeSpool({ location_name: 'Dry box 1', in_printers: [] }),
			onChanged: () => {}
		});
		expect(screen.getByText('Dry box 1')).toBeTruthy();
	});
});

describe('a spool that is not in a printer', () => {
	afterEach(() => {
		printerList.printers = [];
	});

	it('offers to load it instead of buttons that would fail', async () => {
		fakeServer(() => []);
		const printer = {
			id: 'p1',
			name: 'P1S',
			model: null,
			nozzle_diameter_mm: 0.4,
			is_default: true,
			notes: null,
			hardened_nozzle: false,
			power_w: null,
			extra_nozzles: [],
			filament_slots: 4,
			build_x_mm: null,
			build_y_mm: null,
			build_z_mm: null,
			photo_url: null,
			loaded: [{ slot: 0, spool_id: 'other', name: 'Bambu Lab PLA Jade White', color_hex: null }]
		};
		render(SpoolCard, { spool: makeSpool({ in_printers: [] }), onChanged: () => {} });
		printerList.printers = [printer];
		const load = await screen.findByRole('button', { name: 'Load Black into a printer' });
		expect(screen.queryByRole('button', { name: 'Take 10 g from Black' })).toBeNull();
		expect(screen.getByRole('link', { name: 'Weigh Black' })).toBeTruthy();

		await fireEvent.click(load);
		// It starts on the first empty slot, and warns when a taken one is picked.
		const slot = screen.getByLabelText('Slot on P1S') as HTMLSelectElement;
		expect(slot.value).toBe('1');
		await fireEvent.change(slot, { target: { value: '0' } });
		expect(screen.getByRole('status').textContent).toContain('Replaces Bambu Lab PLA Jade White');
		expect(screen.getByRole('button', { name: 'Swap it in' })).toBeTruthy();
	});
});
