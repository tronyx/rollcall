// @vitest-environment jsdom
import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { Equipment } from '#lib/api/types.ts';
import { fakeServer, refusal } from '#lib/testing/server.ts';
import EquipmentCard from './EquipmentCard.svelte';

function makeItem(over: Partial<Equipment> = {}): Equipment {
	return {
		id: 'e1',
		category: 'equipment',
		kind: 'Nozzle',
		name: 'Brass 0.4',
		brand_id: null,
		brand_name: null,
		printer_id: null,
		printer_name: null,
		model: null,
		quantity: 3,
		keep_at_least: null,
		running_low: false,
		retired: false,
		acquisition: 'bought',
		acquired_on: null,
		acquired_from: null,
		price: null,
		currency: 'USD',
		discounted: false,
		discount_note: null,
		notes: null,
		nozzle_diameter_mm: null,
		plate_surface: null,
		nozzle_hardened: null,
		installed: false,
		created_at: '2026-12-01T00:00:00Z',
		updated_at: '2026-12-01T00:00:00Z',
		photo_url: null,
		...over
	} as Equipment;
}

afterEach(() => vi.unstubAllGlobals());

describe('running low on an equipment card', () => {
	it('shows a badge and how many are left when it is under its minimum', () => {
		render(EquipmentCard, {
			item: makeItem({ quantity: 2, keep_at_least: 3, running_low: true }),
			onedit: () => {}
		});
		expect(screen.getByText('Running low')).toBeTruthy();
		expect(screen.getByText('2 left, keep 3')).toBeTruthy();
	});

	it('shows no badge at or over the minimum, or without one', () => {
		const { unmount } = render(EquipmentCard, {
			item: makeItem({ quantity: 3, keep_at_least: 3 }),
			onedit: () => {}
		});
		expect(screen.queryByText('Running low')).toBeNull();
		expect(screen.getByText('3 left, keep 3')).toBeTruthy();
		unmount();
		render(EquipmentCard, { item: makeItem(), onedit: () => {} });
		expect(screen.queryByText('Running low')).toBeNull();
		// Without a minimum there's no Used one either.
		expect(screen.queryByRole('button', { name: /Used one/ })).toBeNull();
	});
});

describe('Used one', () => {
	it('takes one off on the server and hands back the item', async () => {
		const item = makeItem({ quantity: 3, keep_at_least: 3 });
		const asked = fakeServer(() => ({ ...item, quantity: 2, running_low: true }));
		const onchanged = vi.fn();
		render(EquipmentCard, { item, onedit: () => {}, onchanged });

		const button = screen.getByRole('button', { name: 'Used one Brass 0.4' });
		// Hidden for a view-only account.
		expect(button.hasAttribute('data-write')).toBe(true);
		await fireEvent.click(button);
		await waitFor(() => expect(onchanged).toHaveBeenCalledOnce());
		expect(asked).toEqual([{ method: 'POST', path: '/equipment/e1/use', body: null }]);
		expect(onchanged.mock.calls[0][0].quantity).toBe(2);
	});

	it('is off at 0, and says why when the server refuses', async () => {
		const { unmount } = render(EquipmentCard, {
			item: makeItem({ quantity: 0, keep_at_least: 1, running_low: true }),
			onedit: () => {}
		});
		expect(
			(screen.getByRole('button', { name: 'Used one Brass 0.4' }) as HTMLButtonElement).disabled
		).toBe(true);
		unmount();

		fakeServer(() => refusal(403, 'view_only', 'This account is view only.'));
		const onchanged = vi.fn();
		render(EquipmentCard, {
			item: makeItem({ quantity: 2, keep_at_least: 1 }),
			onedit: () => {},
			onchanged
		});
		await fireEvent.click(screen.getByRole('button', { name: 'Used one Brass 0.4' }));
		expect(await screen.findByRole('alert')).toHaveProperty(
			'textContent',
			'This account is view only.'
		);
		expect(onchanged).not.toHaveBeenCalled();
	});

	it('has no Used one on a retired item', () => {
		render(EquipmentCard, {
			item: makeItem({ quantity: 0, keep_at_least: 1, retired: true }),
			onedit: () => {}
		});
		expect(screen.queryByRole('button', { name: /Used one/ })).toBeNull();
		expect(screen.queryByText('Running low')).toBeNull();
	});
});
