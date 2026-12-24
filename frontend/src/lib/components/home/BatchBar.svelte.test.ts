// @vitest-environment jsdom
import { fireEvent, render, screen } from '@testing-library/svelte';
import { flushSync } from 'svelte';
import { SvelteSet } from 'svelte/reactivity';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { api } from '#lib/api/client.ts';
import type { Spool } from '#lib/api/types.ts';
import BatchBar from './BatchBar.svelte';

function spool(id: string, over: Partial<Spool> = {}): Spool {
	return {
		id,
		access: 'owner',
		status: 'sealed',
		filament_id: 'f1',
		is_refill: false,
		spool_count: 1,
		spool_weight_g: 1000,
		initial_weight_g: 1000,
		remaining_weight_g: 1000,
		spools_left: 1,
		purchase_price: 20,
		currency: 'USD',
		created_at: '2026-12-05T00:00:00Z',
		brand_name: 'Elegoo',
		material_code: 'PLA',
		color_name: 'Red',
		label_code: null,
		favorite: false,
		in_printers: [],
		...over
	} as Spool;
}

function show(shown: Spool[]) {
	const onchanged = vi.fn();
	render(BatchBar, {
		shown,
		more: false,
		picked: new SvelteSet(shown.map((s) => s.id)),
		locations: [],
		ondone: () => {},
		onchanged
	});
	return onchanged;
}

afterEach(() => vi.restoreAllMocks());

describe('BatchBar merge', () => {
	it('merges the picked entries into the oldest, saying what spools with no price count at', async () => {
		const merge = vi.spyOn(api, 'mergeSpools').mockResolvedValue(spool('b'));
		const onchanged = show([
			spool('a'),
			spool('b', { created_at: '2026-12-01T00:00:00Z', label_code: 'R-1' }),
			spool('c', { purchase_price: null })
		]);
		await fireEvent.click(screen.getByRole('button', { name: 'Merge…' }));
		expect(screen.getByText(/into one of 3 spools/).textContent).toMatch(/\(R-1\)/);
		expect(screen.getByText(/1 spool has no price/).textContent).toMatch(/\$20\.00 each/);
		await fireEvent.click(screen.getByRole('button', { name: 'Merge' }));
		expect(merge).toHaveBeenCalledWith('b', ['a', 'c']);
		expect(onchanged).toHaveBeenCalled();
		expect(await screen.findByText('Merged 3 entries into one of 3 spools.')).toBeTruthy();
	});

	it('says prices in other currencies are converted to the oldest entry’s', async () => {
		show([
			spool('a', { currency: 'EUR' }),
			spool('b', { created_at: '2026-12-01T00:00:00Z' }),
			spool('c', { purchase_price: null })
		]);
		await fireEvent.click(screen.getByRole('button', { name: 'Merge…' }));
		const ask = screen.getByText(/into one of 3 spools/).textContent ?? '';
		expect(ask).toMatch(/Prices in EUR are converted to USD at the latest exchange rates/);
		// No average to show across two currencies.
		expect(ask).toMatch(/so it counts at\s+the average of the others/);
	});

	it('takes back the question when a picked spool changes under it', async () => {
		const merge = vi.spyOn(api, 'mergeSpools');
		// The list reloads under it; the picks stay as they were.
		let shown = $state([spool('a'), spool('b')]);
		render(BatchBar, {
			get shown() {
				return shown;
			},
			more: false,
			picked: new SvelteSet(['a', 'b']),
			locations: [],
			ondone: () => {},
			onchanged: () => {}
		});
		await fireEvent.click(screen.getByRole('button', { name: 'Merge…' }));
		expect(screen.getByText(/into one of 2 spools/)).toBeTruthy();
		// The same spools again, as a reload brings them: still asked.
		shown = [spool('a'), spool('b')];
		flushSync();
		expect(screen.getByText(/into one of 2 spools/)).toBeTruthy();
		// One opened elsewhere: what was asked no longer holds.
		shown = [spool('a'), spool('b', { status: 'active' })];
		flushSync();
		expect(screen.queryByText(/into one of 2 spools/)).toBeNull();
		expect(screen.queryByRole('button', { name: 'Merge' })).toBeNull();
		expect(merge).not.toHaveBeenCalled();
	});

	it("says why, and merges nothing, when they can't be merged", async () => {
		const merge = vi.spyOn(api, 'mergeSpools');
		show([spool('a'), spool('b', { status: 'active' })]);
		await fireEvent.click(screen.getByRole('button', { name: 'Merge…' }));
		expect(screen.getByRole('alert').textContent).toMatch(/Only sealed spools/);
		expect(screen.queryByRole('button', { name: 'Merge' })).toBeNull();
		expect(merge).not.toHaveBeenCalled();
	});
});
