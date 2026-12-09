import { describe, expect, it } from 'vitest';
import { DEFAULT_RATES, quote, readRates, type QuoteInput } from './priceCalc.ts';

const base: QuoteInput = {
	filaments: [{ label: 'PLA', grams: 100, perKg: 20 }],
	hours: 2,
	pieces: 1,
	plates: 1,
	watts: 150,
	ratePerKwh: 0.2,
	printerPrice: 0,
	lifespanHours: 5000,
	upkeepPerHour: 0,
	prepMinutes: 0,
	postMinutes: 0,
	laborPerHour: 0,
	failurePct: 0,
	extras: [],
	feePct: 0,
	marginPct: 0,
	taxPct: 0
};

describe('quote', () => {
	it('adds up filament and electricity', () => {
		const q = quote(base);
		// 100 g at 20 a kg; 2 h at 150 W is 0.3 kWh at 0.20.
		expect(q.filament).toBe(2);
		expect(q.kwh).toBe(0.3);
		expect(q.electricity).toBe(0.06);
		expect(q.cost).toBe(2.06);
		expect(q.price).toBe(2.06);
	});

	it("shares the printer's price over its life and counts your time", () => {
		const q = quote({
			...base,
			printerPrice: 1000,
			lifespanHours: 5000,
			upkeepPerHour: 0.05,
			prepMinutes: 15,
			postMinutes: 15,
			laborPerHour: 20
		});
		// 2 h at 0.20 + 0.05 an hour; half an hour at 20.
		expect(q.machine).toBe(0.5);
		expect(q.labor).toBe(10);
	});

	it('pays for failed prints with the ones that work', () => {
		const q = quote({ ...base, failurePct: 20 });
		// One in five fails: 2.06 more for every 4 that work, 0.515 each.
		expect(q.failures).toBe(0.52);
	});

	it('takes fees and profit out of the price, and adds tax on top', () => {
		const q = quote({
			...base,
			extras: [{ label: 'Box', amount: 2.94 }],
			feePct: 10,
			marginPct: 30,
			taxPct: 8
		});
		expect(q.cost).toBe(5);
		// 5 / (1 - 0.4) = 8.33; 10% of that is fees, 30% is profit.
		expect(q.price).toBe(8.33);
		expect(q.fees).toBe(0.83);
		expect(q.profit).toBe(2.5);
		expect(q.tax).toBe(0.67);
		expect(q.total).toBe(9);
	});

	it('shares the order out over its pieces and plates', () => {
		const q = quote({ ...base, pieces: 4, plates: 2 });
		expect(q.pieces).toBe(8);
		expect(q.filament).toBe(4);
		expect(q.costPerPiece).toBe(0.52);
	});

	it('says when fees and profit leave nothing for the costs', () => {
		const q = quote({ ...base, feePct: 50, marginPct: 50 });
		expect(q.problem).toMatch(/100%/);
		expect(q.price).toBe(q.cost);
	});

	it('leaves electricity out without watts', () => {
		const q = quote({ ...base, watts: null });
		expect(q.kwh).toBeNull();
		expect(q.electricity).toBe(0);
	});
});

describe('readRates', () => {
	it('keeps good numbers and fills the rest', () => {
		const r = readRates({ laborPerHour: 25, failurePct: -3, feePct: 'x' });
		expect(r.laborPerHour).toBe(25);
		expect(r.failurePct).toBe(DEFAULT_RATES.failurePct);
		expect(r.feePct).toBe(DEFAULT_RATES.feePct);
	});

	it('starts from the defaults with nothing saved', () => {
		expect(readRates(null)).toEqual(DEFAULT_RATES);
	});
});
