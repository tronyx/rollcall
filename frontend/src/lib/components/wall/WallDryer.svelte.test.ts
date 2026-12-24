// @vitest-environment jsdom
import { render, screen, within } from '@testing-library/svelte';
import { describe, expect, it } from 'vitest';
import type { Dryer } from '#lib/api/types.ts';
import { makeSpool } from '#lib/testing/fixtures.ts';
import WallDryer from './WallDryer.svelte';

type Run = Dryer['drying'][number];

const now = new Date('2026-12-17T12:00:00Z');
const at = (min: number) => new Date(now.getTime() + min * 60_000).toISOString();

const run = (over: Partial<Run> = {}): Run =>
	({
		id: 'run-1',
		spool_id: 'spool-a',
		spool_name: 'Prusament PETG Black (A-12)',
		batch_id: 'batch-1',
		slot: 1,
		temperature_c: 65,
		planned_min: 240,
		started_at: at(-80),
		ends_at: at(160),
		ended_at: null,
		color_hex: '#111111',
		color_hex_secondary: null,
		color_hexes: ['#111111'],
		color_name: 'Black',
		multi_color: null,
		finish: null,
		...over
	}) as Run;

const dryer = (over: Partial<Dryer> = {}): Dryer =>
	({
		id: 'd1',
		name: 'Box dryer',
		model: 'Sunlu S4',
		slots: 2,
		notes: null,
		photo_url: null,
		drying: [],
		...over
	}) as Dryer;

describe('WallDryer', () => {
	it('shows its name and model, and says when nothing is drying', () => {
		render(WallDryer, { props: { dryer: dryer(), spools: [], now } });
		expect(screen.getByRole('heading', { name: 'Box dryer' })).toBeTruthy();
		expect(screen.getByText('Sunlu S4')).toBeTruthy();
		expect(screen.getByText('Nothing drying.')).toBeTruthy();
		expect(screen.queryByRole('progressbar')).toBeNull();
	});

	it('leaves out a model that only repeats the name', () => {
		render(WallDryer, {
			props: {
				dryer: dryer({ name: 'Eibos Polyphemus', model: 'Eibos Polyphemus' }),
				spools: [],
				now
			}
		});
		expect(screen.getAllByText('Eibos Polyphemus')).toHaveLength(1);
	});

	it('shows each slot: the spool in it, with grams left and a link, or Empty', () => {
		const spool = makeSpool({ id: 'spool-a', remaining_weight_g: 640 });
		render(WallDryer, {
			props: { dryer: dryer({ drying: [run()] }), spools: [spool], now }
		});
		const slots = screen.getAllByRole('listitem');
		expect(slots).toHaveLength(2);
		const link = within(slots[0]).getByRole('link');
		expect(link.getAttribute('href')).toContain('/spools/spool-a');
		expect(within(slots[0]).getByText('640 g')).toBeTruthy();
		expect(within(slots[0]).getByText('Slot 1')).toBeTruthy();
		expect(within(slots[1]).getByText('Empty')).toBeTruthy();
		expect(screen.getByText('1 of 2 slots drying')).toBeTruthy();
	});

	it('names a spool it can not read from the run, without grams or a link', () => {
		render(WallDryer, { props: { dryer: dryer({ drying: [run()] }), spools: [], now } });
		expect(screen.getByText('Prusament PETG Black (A-12)')).toBeTruthy();
		expect(screen.queryByRole('link')).toBeNull();
		expect(screen.queryByText(/ g$/)).toBeNull();
	});

	it("shows a low spool's grams in red", () => {
		const spool = makeSpool({ id: 'spool-a', remaining_weight_g: 80, is_low_stock: true });
		render(WallDryer, { props: { dryer: dryer({ drying: [run()] }), spools: [spool], now } });
		expect(screen.getByText('80 g').className).toContain('text-red-400');
	});

	it('shows a run without a slot in a tile of its own', () => {
		render(WallDryer, {
			props: { dryer: dryer({ slots: 1, drying: [run({ slot: null })] }), spools: [], now }
		});
		const tiles = screen.getAllByRole('listitem');
		expect(tiles).toHaveLength(2);
		expect(within(tiles[0]).getByText('Empty')).toBeTruthy();
		expect(within(tiles[1]).getByText('In the dryer')).toBeTruthy();
		expect(within(tiles[1]).getByText('Prusament PETG Black (A-12)')).toBeTruthy();
	});

	it('shows one run for the dryer: temperature, how long, time left and progress', () => {
		render(WallDryer, {
			props: {
				dryer: dryer({ drying: [run(), run({ id: 'run-2', spool_id: 'spool-b', slot: 2 })] }),
				spools: [],
				now
			}
		});
		const line = screen.getByTestId('dryer-run');
		expect(line.textContent?.replace(/\s+/g, ' ').trim()).toBe(
			'65°C · drying for 1 h 20 min · 2 h 40 min left'
		);
		const bars = screen.getAllByRole('progressbar');
		expect(bars).toHaveLength(1);
		expect(bars[0].getAttribute('aria-valuenow')).toBe('33');
		expect(bars[0].getAttribute('aria-label')).toBe('Drying progress, Box dryer');
		expect(bars[0].getAttribute('aria-valuetext')).toBe('2 h 40 min left');
	});

	it('shows each run in its slot when spools went in at different times', () => {
		render(WallDryer, {
			props: {
				dryer: dryer({
					drying: [
						run(),
						run({
							id: 'run-2',
							spool_id: 'spool-b',
							batch_id: 'batch-2',
							slot: 2,
							planned_min: null,
							ends_at: null,
							temperature_c: null,
							started_at: at(-10)
						})
					]
				}),
				spools: [],
				now
			}
		});
		const lines = screen.getAllByTestId('dryer-run');
		expect(lines).toHaveLength(2);
		expect(lines[0].textContent).toContain('2 h 40 min left');
		expect(lines[1].textContent).toContain('Until stopped');
		expect(lines[1].textContent).toContain('drying for 10 min');
		// Only the planned run has a bar, named for its slot.
		const bars = screen.getAllByRole('progressbar');
		expect(bars).toHaveLength(1);
		expect(bars[0].getAttribute('aria-label')).toBe('Drying progress, Box dryer, Slot 1');
	});

	it('shows each spool its own settings when one batch went in with different ones', () => {
		render(WallDryer, {
			props: {
				dryer: dryer({
					drying: [
						run({ temperature_c: 45, planned_min: 240, ends_at: at(160) }),
						run({
							id: 'run-2',
							spool_id: 'spool-b',
							slot: 2,
							temperature_c: 80,
							planned_min: 720,
							ends_at: at(640)
						})
					]
				}),
				spools: [],
				now
			}
		});
		const lines = screen.getAllByTestId('dryer-run').map((l) => l.textContent ?? '');
		expect(lines).toHaveLength(2);
		expect(lines[0]).toContain('45°C');
		expect(lines[0]).toContain('2 h 40 min left');
		expect(lines[1]).toContain('80°C');
		expect(lines[1]).toContain('10 h 40 min left');
		expect(screen.getAllByRole('progressbar')).toHaveLength(2);
	});

	it('says Until stopped without a planned time, and has no bar', () => {
		render(WallDryer, {
			props: {
				dryer: dryer({ drying: [run({ planned_min: null, ends_at: null })] }),
				spools: [],
				now
			}
		});
		expect(screen.getByTestId('dryer-run').textContent).toContain('Until stopped');
		expect(screen.queryByRole('progressbar')).toBeNull();
		expect(screen.queryByText('Done')).toBeNull();
	});

	it('stands out as Done once the planned time is up but it has not been ended', () => {
		const { container } = render(WallDryer, {
			props: {
				dryer: dryer({ drying: [run({ started_at: at(-250), ends_at: at(-10) })] }),
				spools: [],
				now
			}
		});
		// In the header's pill and in the run's line.
		expect(screen.getAllByText('Done')).toHaveLength(2);
		expect(screen.getByTestId('dryer-run').textContent).toContain('Done');
		expect(screen.getByRole('progressbar').getAttribute('aria-valuenow')).toBe('100');
		expect(container.querySelector('section')?.className).toContain('ring-emerald');
	});
});
