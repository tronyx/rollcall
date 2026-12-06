import { describe, expect, it } from 'vitest';
import type { Wear } from '../api/types.ts';
import {
	daysWords,
	dryingLeft,
	dryingPlan,
	dryingRan,
	forecastWords,
	hasTuned,
	isDryer,
	minutesWords,
	nozzleLabel,
	onlyByPace,
	sparkPoints,
	wearLine,
	wearNearest,
	wearPct
} from './care.ts';

const wear = (over: Partial<Wear> = {}): Wear => ({
	equipment_id: 'e',
	installed_since: null,
	reset_at: null,
	prints: 3,
	hours: 212,
	grams: 3400,
	abrasive_grams: 600,
	replace_after_hours: null,
	replace_after_g: null,
	replace_after_abrasive_g: null,
	due: false,
	due_reason: null,
	periods: [],
	...over
});

describe('stock that runs out', () => {
	it('says the days in words', () => {
		expect(daysWords(0)).toBe('less than a day');
		expect(daysWords(1)).toBe('about 1 day');
		expect(daysWords(9)).toBe('about 9 days');
	});

	it('says how long a filament lasts, or that it is gone', () => {
		expect(forecastWords({ grams_left: 290, grams_per_day: 32, days_left: 9 })).toBe(
			'about 9 days left at 32 g a day'
		);
		expect(forecastWords({ grams_left: 0, grams_per_day: 12.5, days_left: 0 })).toBe(
			'used up, at 12.5 g a day'
		);
	});

	it('offers "Not this one" only for a line that is there by its pace alone', () => {
		expect(onlyByPace({ reasons: ['days'] })).toBe(true);
		expect(onlyByPace({ reasons: ['count', 'days'] })).toBe(false);
		expect(onlyByPace({ reasons: ['count'] })).toBe(false);
		expect(onlyByPace({ reasons: [] })).toBe(false);
	});
});

describe('trend lines', () => {
	it('needs two readings', () => {
		expect(sparkPoints([])).toBe('');
		expect(sparkPoints([40])).toBe('');
	});

	it('spreads the readings over the box, highest at the top', () => {
		expect(sparkPoints([20, 40, 30])).toBe('0,28 50,2 100,15');
		// All the same: a flat line, not a division by zero.
		expect(sparkPoints([33, 33])).toBe('0,28 100,28');
	});
});

describe('drying', () => {
	it('reads minutes as hours and minutes', () => {
		expect(minutesWords(45)).toBe('45 min');
		expect(minutesWords(240)).toBe('4 h');
		expect(minutesWords(270)).toBe('4 h 30 min');
	});

	it('sums a session up', () => {
		expect(dryingPlan({ planned_min: 240, temperature_c: 55 })).toBe('4 h at 55°C');
		expect(dryingPlan({ planned_min: 45, temperature_c: null })).toBe('45 min');
		expect(dryingPlan({ planned_min: null, temperature_c: 50 })).toBe('at 50°C');
		expect(dryingPlan({ planned_min: null, temperature_c: null })).toBe('');
	});

	it('counts down to the end', () => {
		const now = new Date('2026-12-05T10:00:00Z');
		expect(dryingLeft({ ends_at: '2026-12-05T11:20:00Z' }, now)).toBe('1 h 20 min left');
		expect(dryingLeft({ ends_at: '2026-12-05T10:00:30Z' }, now)).toBe('1 min left');
		expect(dryingLeft({ ends_at: '2026-12-05T09:59:00Z' }, now)).toBe('time is up');
		expect(dryingLeft({ ends_at: null }, now)).toBe('until you end it');
	});

	it('says how long a finished session ran', () => {
		expect(
			dryingRan({ started_at: '2026-12-05T10:00:00Z', ended_at: '2026-12-05T13:30:00Z' })
		).toBe(210);
		expect(dryingRan({ started_at: '2026-12-05T10:00:00Z', ended_at: null })).toBeNull();
	});

	it('finds the dryers among the equipment', () => {
		expect(isDryer({ kind: 'Filament dryer', name: 'Sunlu S4' })).toBe(true);
		expect(isDryer({ kind: 'FILAMENT_DRYER', name: 'S2' })).toBe(true);
		expect(isDryer({ kind: null, name: 'Food dehydrator' })).toBe(true);
		expect(isDryer({ kind: 'Dry box', name: 'Polybox' })).toBe(true);
		expect(isDryer({ kind: 'Nozzle', name: 'Hardened 0.4' })).toBe(false);
		expect(isDryer({ kind: 'Tool', name: 'Hairdryer mount' })).toBe(false);
	});
});

describe('wear', () => {
	it('sums the counters up', () => {
		expect(wearLine(wear())).toBe('212 h · 3,400 g · 600 g abrasive');
		expect(wearLine(wear({ abrasive_grams: 0 }))).toBe('212 h · 3,400 g');
		expect(wearLine(wear({ prints: 0, hours: 0, grams: 0, abrasive_grams: 0 }))).toBe(
			'No prints yet'
		);
	});

	it('says how far towards a limit', () => {
		expect(wearPct(50, 200)).toBe(25);
		expect(wearPct(250, 200)).toBe(100);
		expect(wearPct(50, null)).toBeNull();
		expect(wearNearest(wear())).toBeNull();
		expect(wearNearest(wear({ replace_after_hours: 400, replace_after_abrasive_g: 800 }))).toBe(75);
	});
});

describe('tuned settings by nozzle', () => {
	it('names the size', () => {
		expect(nozzleLabel(0.6)).toBe('0.6 mm nozzle');
		expect(nozzleLabel(null)).toBe('Any nozzle');
	});

	it('knows a printer and size that is taken', () => {
		const rows = [
			{ printer_id: 'p1', nozzle_diameter_mm: null },
			{ printer_id: 'p1', nozzle_diameter_mm: 0.6 },
			{ printer_id: null, nozzle_diameter_mm: null }
		];
		expect(hasTuned(rows, 'p1', 0.6)).toBe(true);
		expect(hasTuned(rows, 'p1', null)).toBe(true);
		expect(hasTuned(rows, 'p1', 0.4)).toBe(false);
		expect(hasTuned(rows, null, null)).toBe(true);
		expect(hasTuned(rows, null, 0.6)).toBe(false);
		expect(hasTuned(rows, 'p2', null)).toBe(false);
	});
});
