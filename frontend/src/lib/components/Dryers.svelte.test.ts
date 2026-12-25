// @vitest-environment jsdom
import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { Dryer } from '#lib/api/types.ts';
import { fakeServer } from '#lib/testing/server.ts';
import { resetServerClock } from '#lib/state/serverClock.ts';
import Dryers from './Dryers.svelte';

const dryer = {
	id: 'd1',
	name: 'Dry',
	model: 'Sunlu S1 Plus',
	slots: 1,
	drying: []
} as unknown as Dryer;

describe('Dryers selection', () => {
	it('clears when you click off the cards in the Dryers box', async () => {
		const page = document.createElement('div');
		const box = document.createElement('section');
		page.append(box);
		document.body.append(page);
		const props = $state({ dryers: [dryer], selected: 'd1', spools: [] });
		const { container } = render(Dryers, { target: box, props });
		const card = container.querySelector('ul > li') as HTMLElement;
		const panel = screen.getByRole('heading', { name: /What's drying/ });

		// A click on the card itself, in the slots panel, or outside the box keeps it.
		await fireEvent.click(card.querySelector('div') as HTMLElement);
		await fireEvent.click(panel);
		await fireEvent.click(page);
		expect(props.selected).toBe('d1');

		// A click on the empty space beside the cards clears it.
		await fireEvent.click(container.querySelector('ul') as HTMLElement);
		expect(props.selected).toBe('');
		page.remove();
	});

	// Picking a spool happens on the press, which takes the list away and
	// opens the drying dialog: the click that follows lands on what holds
	// the cards and the panel, and must not put the dryer away.
	it('stays when a press in the slots panel ends as a click beside the cards', async () => {
		const box = document.createElement('section');
		document.body.append(box);
		const props = $state({ dryers: [dryer], selected: 'd1', spools: [] });
		render(Dryers, { target: box, props });
		const panel = screen.getByRole('heading', { name: /What's drying/ });

		await fireEvent.pointerDown(panel);
		await fireEvent.click(box);
		expect(props.selected).toBe('d1');

		// A later press and click beside the cards still clears it.
		await fireEvent.pointerDown(box);
		await fireEvent.click(box);
		expect(props.selected).toBe('');
		box.remove();
	});
});

afterEach(() => {
	vi.unstubAllGlobals();
	resetServerClock();
});

describe('Dryers countdown', () => {
	it("counts down by the server's clock when the device's is an hour behind", async () => {
		const ahead = 60 * 60_000;
		const startedAt = new Date(Date.now() - 29.5 * 60_000).toISOString();
		const timed = {
			...dryer,
			drying: [
				{
					id: 'run',
					spool_id: 's1',
					spool_name: 'Black PLA',
					slot: 1,
					temperature_c: 50,
					planned_min: 120,
					started_at: startedAt,
					ends_at: new Date(Date.parse(startedAt) + 120 * 60_000).toISOString(),
					ended_at: null,
					color_hexes: []
				}
			]
		} as unknown as Dryer;
		fakeServer(({ path }) =>
			path === '/time' ? { now: new Date(Date.now() + ahead).toISOString() } : []
		);
		const props = $state({ dryers: [timed], selected: 'd1', spools: [] });
		render(Dryers, { props });
		// By the device it would be 1 h 30 min left; by the server, 30 min.
		expect(await screen.findByText(/50°C · 30 min left/)).toBeTruthy();
	});

	it('asks the server for its clock only while something is drying', async () => {
		const asked = fakeServer(({ path }) =>
			path === '/time' ? { now: new Date().toISOString() } : []
		);
		const count = () => asked.filter((a) => a.path === '/time').length;
		const props = $state({ dryers: [dryer], selected: '', spools: [] });
		render(Dryers, { props });
		await new Promise((r) => setTimeout(r, 50));
		expect(count()).toBe(0);
		props.dryers = [
			{
				...dryer,
				drying: [{ id: 'run', spool_id: 's1', slot: 1, started_at: new Date().toISOString() }]
			} as unknown as Dryer
		];
		await waitFor(() => expect(count()).toBe(3));
	});
});
