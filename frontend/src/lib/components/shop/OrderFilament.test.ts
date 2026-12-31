// @vitest-environment jsdom
// The order page's Filament card: what the order still needs, what's on
// hand, and what can't be worked out.
import { render, screen, waitFor } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { Order, OrderFilament as Needs } from '#lib/api/types.ts';
import { fakeServer, refusal } from '#lib/testing/server.ts';
import OrderFilament from './OrderFilament.svelte';

const order = (version = 1) => ({ id: 'o1', version }) as unknown as Order;
const needs = (over: Partial<Needs> = {}): Needs => ({
	filaments: [],
	uncounted: [],
	more_colors: false,
	...over
});
const black = {
	filament_id: 'f1',
	name: 'Prusament PLA Black',
	color_hex: '#101010',
	needed_g: 354,
	on_hand_g: 820,
	other_orders_g: 590,
	short_g: 124
};
const words = () =>
	screen.getByRole('region', { name: 'Filament' }).textContent!.replace(/\s+/g, ' ');

afterEach(() => vi.unstubAllGlobals());

describe('the Filament card', () => {
	it('says what is needed, on hand, promised and short', async () => {
		fakeServer(() => needs({ filaments: [black] }));
		render(OrderFilament, { order: order() });
		await screen.findByRole('region', { name: 'Filament' });
		expect(words()).toContain('Prusament PLA Black needs 354 g');
		expect(words()).toContain('820 g on hand, 590 g promised to other orders');
		expect(words()).toContain('124 g short');
		expect(words()).not.toContain('Not counted');
		expect(words()).not.toContain('several filaments');
	});

	it('leaves out what is nothing', async () => {
		fakeServer(() => needs({ filaments: [{ ...black, other_orders_g: 0, short_g: 0 }] }));
		render(OrderFilament, { order: order() });
		await screen.findByRole('region', { name: 'Filament' });
		expect(words()).not.toContain('promised');
		expect(words()).not.toContain('short');
	});

	it('names the items it cannot work out, and why', async () => {
		fakeServer(() =>
			needs({
				uncounted: [
					{ order_item_id: 'a', description: 'Sign', reason: 'not_sliced' },
					{ order_item_id: 'b', description: 'Hook', reason: 'no_filament' }
				],
				more_colors: true
			})
		);
		render(OrderFilament, { order: order() });
		await screen.findByRole('region', { name: 'Filament' });
		expect(screen.getByText('Sign: its model has no sliced 3MF')).toBeTruthy();
		expect(screen.getByText('Hook: no filament chosen')).toBeTruthy();
		expect(words()).toContain('several filaments');
	});

	it('reads again when the order changes, and goes when nothing is left to print', async () => {
		let answer = needs({ filaments: [black] });
		const asked = fakeServer(() => answer);
		const { rerender } = render(OrderFilament, { order: order() });
		await screen.findByRole('region', { name: 'Filament' });
		answer = needs();
		await rerender({ order: order(2) });
		await waitFor(() => expect(screen.queryByRole('region')).toBeNull());
		expect(asked).toHaveLength(2);
	});

	it('shows nothing when it cannot be read', async () => {
		const asked = fakeServer(() => refusal(500, 'internal', 'No.'));
		render(OrderFilament, { order: order() });
		await waitFor(() => expect(asked).toHaveLength(1));
		expect(screen.queryByRole('region')).toBeNull();
	});
});
