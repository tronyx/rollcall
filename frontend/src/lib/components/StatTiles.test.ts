// @vitest-environment jsdom
import { fireEvent, render, screen } from '@testing-library/svelte';
import { describe, expect, it, vi } from 'vitest';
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
		by_material: [],
		value_left: [],
		value_converted: 0,
		value_rates_date: null,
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

	it('says how many spools were converted, with the rates’ date', () => {
		render(StatTiles, {
			stats: stats({
				value_left: [
					{ currency: 'USD', amount: 34.88 },
					{ currency: 'JPY', amount: 1000 }
				],
				value_converted: 2,
				value_rates_date: '2026-12-23'
			}),
			lowStockActive: false,
			onLowStock: () => {}
		});
		expect(screen.getByText(/34\.88/)).toBeTruthy();
		const line = screen.getByText('Includes 2 converted');
		expect(line.getAttribute('title')).toBe(
			'2 spools priced in other currencies, converted at the exchange rates of Dec 23, 2026'
		);
		// A currency with no rate is still listed apart.
		expect(screen.getByText(/\+ .*1,000/)).toBeTruthy();
	});

	it('says how many spools have no price', () => {
		render(StatTiles, {
			stats: stats({ value_left: [{ currency: 'USD', amount: 10 }], unpriced_spools: 2 }),
			lowStockActive: false,
			onLowStock: () => {}
		});
		expect(screen.getByText(/2\s+spools without a price/)).toBeTruthy();
	});

	it('shows the spools without a price when their line is pressed', async () => {
		const onNoPrice = vi.fn();
		const { rerender } = render(StatTiles, {
			stats: stats({ value_left: [{ currency: 'USD', amount: 10 }], unpriced_spools: 1 }),
			lowStockActive: false,
			onLowStock: () => {},
			onNoPrice
		});
		const line = screen.getByRole('button', { name: '1 spool without a price' });
		expect(line.getAttribute('aria-pressed')).toBe('false');
		await fireEvent.click(line);
		expect(onNoPrice).toHaveBeenCalledOnce();
		await rerender({ noPriceActive: true });
		const on = screen.getByRole('button', { name: 'Show all spools' });
		expect(on.getAttribute('aria-pressed')).toBe('true');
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
