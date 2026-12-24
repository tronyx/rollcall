// @vitest-environment jsdom
import { render, screen } from '@testing-library/svelte';
import { describe, expect, it } from 'vitest';
import type { Spool } from '#lib/api/types.ts';
import DuplicateMerge from './DuplicateMerge.svelte';

let n = 0;
function spool(over: Partial<Spool> = {}): Spool {
	n += 1;
	return {
		id: `s${n}`,
		access: 'owner',
		status: 'sealed',
		filament_id: 'f1',
		is_refill: false,
		spool_count: 1,
		spool_weight_g: 1000,
		initial_weight_g: 1000,
		remaining_weight_g: 1000,
		purchase_price: 20,
		currency: 'USD',
		color_name: 'Red',
		color_hex: '#ff0000',
		label_code: null,
		created_at: '2026-12-01T00:00:00Z',
		...over
	} as Spool;
}

const CONVERTED = /converted to (\w+) at the latest exchange rates/;

describe('merging duplicates', () => {
	it('says prices in other currencies are converted to the kept entry’s', () => {
		render(DuplicateMerge, {
			spool: spool({ currency: 'GBP' }),
			candidates: [spool(), spool({ currency: 'EUR' })],
			onMerged: () => {}
		});
		expect(screen.getByText(CONVERTED).textContent).toMatch(/converted to GBP/);
	});

	it('looks only at the entry a new spool goes into', () => {
		// The new USD spool goes into the first entry, in USD: nothing to convert.
		render(DuplicateMerge, {
			spool: spool(),
			candidates: [spool(), spool({ currency: 'EUR' })],
			fresh: true,
			onMerged: () => {}
		});
		expect(screen.queryByText(CONVERTED)).toBeNull();
	});
});
