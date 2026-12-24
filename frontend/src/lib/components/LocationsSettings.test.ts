// @vitest-environment jsdom
import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { Location } from '#lib/api/types.ts';
import { fakeServer } from '#lib/testing/server.ts';
import LocationsSettings from './LocationsSettings.svelte';

function loc(
	id: string,
	name: string,
	sort_order: number,
	parent_id: string | null = null
): Location {
	return {
		id,
		name,
		sort_order,
		parent_id,
		access: 'owner',
		capacity: null,
		description: null,
		kind: 'shelf',
		owner_username: null,
		share_count: 0,
		spools_here: 0,
		spools_in_printers: 0,
		is_shelf: false
	} as Location;
}

const start = [loc('a', 'Shelf', 1), loc('b', 'Garage', 2), loc('c', 'Closet', 3)];

afterEach(() => vi.unstubAllGlobals());

describe('LocationsSettings', () => {
	it('moves a location down with the arrow key and saves the new order', async () => {
		const asked = fakeServer((a) => {
			if (a.method === 'PUT' && a.path === '/locations/order') {
				const ids = (a.body as { ids: string[] }).ids;
				return ids.map((id, i) => ({ ...start.find((l) => l.id === id)!, sort_order: i + 1 }));
			}
			return [];
		});
		render(LocationsSettings, { locations: start });
		await fireEvent.keyDown(screen.getByRole('button', { name: /^Move Shelf/ }), {
			key: 'ArrowDown'
		});
		await waitFor(() => expect(asked.some((a) => a.path === '/locations/order')).toBe(true));
		const put = asked.find((a) => a.path === '/locations/order')!;
		expect(put.method).toBe('PUT');
		expect(put.body).toEqual({ ids: ['b', 'a', 'c'] });
	});

	it('does nothing when the first one is moved up', async () => {
		const asked = fakeServer(() => []);
		render(LocationsSettings, { locations: start });
		await fireEvent.keyDown(screen.getByRole('button', { name: /^Move Shelf/ }), {
			key: 'ArrowUp'
		});
		expect(asked.some((a) => a.path === '/locations/order')).toBe(false);
	});

	it("doesn't offer to delete the Shelf, or put it inside another", async () => {
		fakeServer(() => []);
		const shelf = { ...loc('a', 'Shelf', 1), is_shelf: true };
		render(LocationsSettings, { locations: [shelf, ...start.slice(1)] });
		const del = screen.getByRole('button', { name: 'Delete Shelf' }) as HTMLButtonElement;
		expect(del.disabled).toBe(true);
		expect(del.title).toMatch(/can't be deleted/);
		expect(
			(screen.getByRole('button', { name: 'Delete Garage' }) as HTMLButtonElement).disabled
		).toBe(false);
		await fireEvent.click(screen.getAllByRole('button', { name: 'Edit' })[0]);
		expect((screen.getByRole('combobox', { name: 'Inside' }) as HTMLSelectElement).disabled).toBe(
			true
		);
		expect((screen.getByRole('combobox', { name: /Kind/ }) as HTMLSelectElement).disabled).toBe(
			true
		);
	});

	it('marks the Shelf once it has another name, in the list and as a place to put one in', async () => {
		fakeServer(() => []);
		const rack = { ...loc('a', 'Garage rack', 1), is_shelf: true };
		render(LocationsSettings, { locations: [rack, ...start.slice(1)] });
		expect(screen.getByText('the Shelf')).toBeTruthy();
		await fireEvent.click(screen.getAllByRole('button', { name: 'Edit' })[1]);
		const inside = screen.getByRole('combobox', { name: 'Inside' });
		expect([...(inside as HTMLSelectElement).options].map((o) => o.textContent?.trim())).toContain(
			'Garage rack (the Shelf)'
		);
	});

	it('has no mark for a Shelf still called that', () => {
		fakeServer(() => []);
		render(LocationsSettings, { locations: [{ ...loc('a', 'Shelf', 1), is_shelf: true }] });
		expect(screen.queryByText('the Shelf')).toBeNull();
	});

	it('has no box for the order when adding one', async () => {
		fakeServer(() => []);
		render(LocationsSettings, { locations: start });
		await fireEvent.click(screen.getByRole('button', { name: '+ Add location' }));
		expect(screen.getAllByLabelText(/name/i)[0]).toBeTruthy();
		expect(screen.queryByLabelText(/order/i)).toBeNull();
	});
});
