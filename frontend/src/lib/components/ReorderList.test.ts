// @vitest-environment jsdom
import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { MaterialForecast } from '#lib/api/types.ts';
import { makeReorder } from '#lib/testing/fixtures.ts';
import { fakeServer, refusal } from '#lib/testing/server.ts';
import ReorderList from './ReorderList.svelte';

const outlook = (materials: MaterialForecast[] = []) => ({
	days_ahead: 14,
	filaments: [],
	materials
});

afterEach(() => vi.unstubAllGlobals());

describe('the reorder list', () => {
	it('shows nothing, and asks for nothing, when there is nothing to reorder', () => {
		const asked = fakeServer(() => outlook());
		const { container } = render(ReorderList, {
			reorders: [],
			onbuy: () => {},
			onchanged: () => {}
		});
		expect(container.querySelector('details')).toBeNull();
		expect(asked).toEqual([]);
	});

	it('counts the filaments and links each to one of its spools, with why it is listed', () => {
		fakeServer(() => outlook());
		render(ReorderList, {
			reorders: [
				makeReorder({ name: 'Prusament PLA Black', spool_id: 'abc', reason: '1 of 2 spools left' }),
				makeReorder({ name: 'Polymaker PETG Teal', spool_id: null, reason: 'none left' })
			],
			onbuy: () => {},
			onchanged: () => {}
		});
		expect(screen.getByText('Time to reorder 2 filaments')).toBeTruthy();
		const link = screen.getByRole('link', { name: 'Prusament PLA Black' });
		expect(link.getAttribute('href')).toBe('/spools/abc');
		// No spool left to open: the name is plain text.
		expect(screen.queryByRole('link', { name: 'Polymaker PETG Teal' })).toBeNull();
		expect(screen.getByText('Polymaker PETG Teal')).toBeTruthy();
		expect(screen.getByText('1 of 2 spools left')).toBeTruthy();
	});

	it('hands the filament to "Add spool(s)"', async () => {
		fakeServer(() => outlook());
		const onbuy = vi.fn();
		const r = makeReorder();
		render(ReorderList, { reorders: [r], onbuy, onchanged: () => {} });
		await fireEvent.click(screen.getByRole('button', { name: 'Add spool(s)' }));
		expect(onbuy).toHaveBeenCalledWith(r);
	});

	it('offers "Not this one" only for a filament listed for running out, and skips it', async () => {
		const asked = fakeServer((a) => (a.method === 'PUT' ? { status: 204 } : outlook()));
		const onchanged = vi.fn();
		const byCount = makeReorder({ name: 'Kept two', reasons: ['count'] });
		const byPace = makeReorder({ name: 'Runs out', reasons: ['days'], reorder_below: null });
		render(ReorderList, { reorders: [byCount, byPace], onbuy: () => {}, onchanged });

		const skip = screen.getAllByRole('button', { name: 'Not this one' });
		expect(skip).toHaveLength(1);
		await fireEvent.click(skip[0]);
		await waitFor(() => expect(onchanged).toHaveBeenCalledOnce());
		expect(asked.find((a) => a.method === 'PUT')).toEqual({
			method: 'PUT',
			path: `/reorder/skip/${byPace.filament_id}`,
			body: { skip: true }
		});
	});

	it("says why in the server's words when skipping fails, and leaves the list alone", async () => {
		fakeServer((a) =>
			a.method === 'PUT' ? refusal(409, 'conflict', 'That filament is gone.') : outlook()
		);
		const onchanged = vi.fn();
		render(ReorderList, {
			reorders: [makeReorder({ reasons: ['days'] })],
			onbuy: () => {},
			onchanged
		});
		await fireEvent.click(screen.getByRole('button', { name: 'Not this one' }));
		expect((await screen.findByRole('alert')).textContent).toBe('That filament is gone.');
		expect(onchanged).not.toHaveBeenCalled();
		// The button works again.
		expect(screen.getByRole('button', { name: 'Not this one' })).toHaveProperty('disabled', false);
	});

	it('adds the materials that run low as a whole, and only those', async () => {
		const material = (code: string, due: boolean, grams_left = 500): MaterialForecast => ({
			material_code: code,
			filaments: 2,
			grams_left,
			grams_per_day: 50,
			days_left: 10,
			due
		});
		fakeServer(() =>
			outlook([material('PLA', true), material('PETG', false), material('ASA', true, 0)])
		);
		render(ReorderList, { reorders: [makeReorder()], onbuy: () => {}, onchanged: () => {} });
		const line = await screen.findByText(/All colors together/);
		const text = line.textContent?.replace(/\s+/g, ' ') ?? '';
		expect(text).toContain('PLA lasts');
		expect(text).toContain('ASA is used up');
		expect(text).not.toContain('PETG');
	});
});
