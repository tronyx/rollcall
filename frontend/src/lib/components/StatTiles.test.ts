// @vitest-environment jsdom
import { render, screen } from '@testing-library/svelte';
import { describe, expect, it } from 'vitest';
import type { InventoryStats } from '#lib/api/types.ts';
import StatTiles from './StatTiles.svelte';

function stats(over: Partial<InventoryStats> = {}): InventoryStats {
	return {
		spools_in_stock: 3,
		spools_sealed: 1,
		spools_active: 2,
		spools_drying: 0,
		spools_empty: 0,
		remaining_kg: 2.5,
		low_stock_count: 0,
		low_stock_threshold_g: 200,
		shared_spools_in_stock: 0,
		shared_remaining_kg: 0,
		value_left: [],
		unpriced_spools: 0,
		...over
	};
}

describe('the value panel', () => {
	it('shows what the filament left is worth, other currencies under it', () => {
		render(StatTiles, {
			stats: stats({
				value_left: [
					{ currency: 'USD', amount: 25.5 },
					{ currency: 'EUR', amount: 7.5 }
				]
			}),
			lowStockActive: false,
			onLowStock: () => {}
		});
		expect(screen.getByText('Value')).toBeTruthy();
		expect(screen.getByText(/25\.50/)).toBeTruthy();
		expect(screen.getByText(/\+ .*7\.50/)).toBeTruthy();
	});

	it('says how many spools have no price', () => {
		render(StatTiles, {
			stats: stats({ value_left: [{ currency: 'USD', amount: 10 }], unpriced_spools: 2 }),
			lowStockActive: false,
			onLowStock: () => {}
		});
		expect(screen.getByText(/2\s+spools without a price/)).toBeTruthy();
	});
});

describe('the look', () => {
	it('tiles use the shared stat-tile look', () => {
		const { container } = render(StatTiles, {
			stats: stats(),
			lowStockActive: false,
			onLowStock: () => {}
		});
		expect(container.querySelectorAll('.stat-tile')).toHaveLength(4);
	});
});
