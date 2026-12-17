import { describe, expect, it } from 'vitest';
import type { Dryer } from '../api/types.ts';
import { freeSlots, inUseLine, prefillSlots, timeLeft } from './dryers.ts';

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
