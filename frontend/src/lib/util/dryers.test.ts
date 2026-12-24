import { describe, expect, it } from 'vitest';
import type { Dryer } from '../api/types.ts';
import {
	dryingFor,
	dryingPct,
	dryingRuns,
	endedText,
	freeSlots,
	inUseLine,
	isDone,
	prefillSlots,
	slotRows,
	timeLeft,
	wallLeft
} from './dryers.ts';

// A dryer with `slots` slots and a running session in each of `taken`.
const dryer = (slots: number, taken: number[]): Pick<Dryer, 'slots' | 'drying'> => ({
	slots,
	drying: taken.map((slot) => ({ slot }) as Dryer['drying'][number])
});

describe('freeSlots', () => {
	it('lists the slots with nothing drying, in order', () => {
		expect(freeSlots(dryer(4, [2, 4]))).toEqual([1, 3]);
		expect(freeSlots(dryer(2, []))).toEqual([1, 2]);
		expect(freeSlots(dryer(1, [1]))).toEqual([]);
	});
});

describe('prefillSlots', () => {
	it('puts each spool in the next free slot', () => {
		expect(prefillSlots(['a', 'b'], dryer(3, [1]))).toEqual({ a: 2, b: 3 });
	});

	it('leaves a spool without a slot when none are left', () => {
		expect(prefillSlots(['a', 'b', 'c'], dryer(3, [1]))).toEqual({ a: 2, b: 3, c: null });
	});
});

describe('timeLeft', () => {
	const now = new Date('2026-12-17T12:00:00Z');
	const later = (sec: number) => new Date(now.getTime() + sec * 1000).toISOString();

	it('counts down hours and minutes', () => {
		expect(timeLeft(later(80 * 60), now)).toBe('1 h 20 min left');
		expect(timeLeft(later(45 * 60 + 30), now)).toBe('45 min left');
	});

	it('says when less than a minute is left', () => {
		expect(timeLeft(later(30), now)).toBe('less than a minute left');
	});

	it('runs until ended without an end time', () => {
		expect(timeLeft(null, now)).toBe('until you end it');
	});

	it('is done once the time is past', () => {
		expect(timeLeft(later(0), now)).toBe('done');
		expect(timeLeft(later(-90), now)).toBe('done');
	});
});

describe('inUseLine', () => {
	it('says how many slots are drying', () => {
		expect(inUseLine(dryer(4, [1, 3]))).toBe('2 of 4 slots drying');
		expect(inUseLine(dryer(1, [1]))).toBe('1 of 1 slot drying');
	});

	it('says Empty with nothing in it', () => {
		expect(inUseLine(dryer(4, []))).toBe('Empty');
	});
});

describe('endedText', () => {
	const started_at = '2026-12-17T08:00:00Z';
	const after = (min: number) => new Date(Date.parse(started_at) + min * 60_000).toISOString();

	it('says how far a run ended by hand got before its time', () => {
		expect(
			endedText({ ended_by: 'hand', started_at, ended_at: after(130), planned_min: 240 })
		).toBe('ended early, 2 h 10 min of 4 h');
	});

	it('says nothing for a run ended by hand once its time was up, or with no time set', () => {
		expect(
			endedText({ ended_by: 'hand', started_at, ended_at: after(245), planned_min: 240 })
		).toBeNull();
		expect(
			endedText({ ended_by: 'hand', started_at, ended_at: after(130), planned_min: null })
		).toBeNull();
	});

	it('says a run stopped because the status changed', () => {
		expect(
			endedText({ ended_by: 'other', started_at, ended_at: after(30), planned_min: 240 })
		).toBe('stopped when its status changed');
	});

	it('says nothing for a run the timer ended', () => {
		expect(
			endedText({ ended_by: 'timer', started_at, ended_at: after(240), planned_min: 240 })
		).toBeNull();
	});
});

describe('on the wall', () => {
	const now = new Date('2026-12-17T12:00:00Z');
	const at = (min: number) => new Date(now.getTime() + min * 60_000).toISOString();
	type Run = Dryer['drying'][number];
	const run = (over: Partial<Run>): Run =>
		({
			id: 's',
			batch_id: 'b',
			slot: 1,
			started_at: at(-30),
			planned_min: 120,
			ends_at: at(90),
			temperature_c: 55,
			...over
		}) as Run;

	it('says how long it has been drying', () => {
		expect(dryingFor(at(-80), now)).toBe('drying for 1 h 20 min');
		expect(dryingFor(at(-0.5), now)).toBe('just started');
		// A clock a little behind the server's doesn't make it negative.
		expect(dryingFor(at(2), now)).toBe('just started');
	});

	it('says the time left, Until stopped, or Done', () => {
		expect(wallLeft(at(40), now)).toBe('40 min left');
		expect(wallLeft(at(0.5), now)).toBe('less than a minute left');
		expect(wallLeft(null, now)).toBe('Until stopped');
		expect(wallLeft(at(0), now)).toBe('Done');
		expect(wallLeft(at(-5), now)).toBe('Done');
	});

	it('is done once a planned time is up, never without one', () => {
		expect(isDone(run({ ends_at: at(-1) }), now)).toBe(true);
		expect(isDone(run({ ends_at: at(1) }), now)).toBe(false);
		expect(isDone(run({ ends_at: null, planned_min: null }), now)).toBe(false);
	});

	it('gives how far along a planned dry is, kept between 0 and 100', () => {
		expect(dryingPct(run({ started_at: at(-30), planned_min: 120 }), now)).toBe(25);
		expect(dryingPct(run({ started_at: at(-200), planned_min: 120 }), now)).toBe(100);
		expect(dryingPct(run({ started_at: at(5), planned_min: 120 }), now)).toBe(0);
		expect(dryingPct(run({ planned_min: null, ends_at: null }), now)).toBeNull();
	});

	it('lists every slot with what is in it, then any run without a slot', () => {
		const a = run({ id: 'a', slot: 2 });
		const b = run({ id: 'b', slot: null });
		expect(slotRows({ slots: 3, drying: [b, a] })).toEqual([
			{ slot: 1, session: null },
			{ slot: 2, session: a },
			{ slot: 3, session: null },
			{ slot: null, session: b }
		]);
	});

	it('groups the runs with the same start, plan and temperature', () => {
		const a = run({ id: 'a', batch_id: 'x', slot: 1 });
		const b = run({ id: 'b', batch_id: 'x', slot: 2 });
		const c = run({ id: 'c', batch_id: 'y', slot: 3, started_at: at(-10) });
		expect(dryingRuns([a, b])).toEqual([a]);
		expect(dryingRuns([a, c, b])).toEqual([a, c]);
		expect(dryingRuns([])).toEqual([]);
	});

	// Spools that go in together each get their own filament's settings
	// when the Dry dialog's are left empty.
	it('keeps apart the runs of one batch with different plans or temperatures', () => {
		const pla = run({ id: 'pla', batch_id: 'x', slot: 1, temperature_c: 45, planned_min: 240 });
		const pa = run({ id: 'pa', batch_id: 'x', slot: 2, temperature_c: 80, planned_min: 720 });
		const hot = run({ id: 'hot', batch_id: 'x', slot: 3, temperature_c: 50, planned_min: 240 });
		const open = run({ id: 'open', batch_id: 'x', slot: 4, planned_min: null, ends_at: null });
		expect(dryingRuns([pla, pa])).toEqual([pla, pa]);
		expect(dryingRuns([pla, hot])).toEqual([pla, hot]);
		expect(dryingRuns([pla, open])).toEqual([pla, open]);
	});
});
