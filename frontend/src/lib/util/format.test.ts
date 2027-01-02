import { describe, expect, it } from 'vitest';
import {
	changesSpoolCount,
	duration,
	printedAt,
	storageSize,
	money,
	valueLeft,
	netWeight,
	spoolsLeft,
	acquiredLine,
	humidityLevel,
	storeName,
	contrastText,
	dateOnly,
	dayOf,
	eventLabel,
	fromLocalInput,
	grams,
	kwh,
	levelColor,
	range,
	signedGrams,
	toLocalInput
} from './format';
import { toQuery } from '../api/client';

describe('format', () => {
	it('colors how much filament is left', () => {
		const at = (pct: number) => levelColor(pct, false).match(/level-(\w+)/)?.[1];
		expect([100, 60].map(at)).toEqual(['green', 'green']);
		expect([59.9, 40].map(at)).toEqual(['yellow', 'yellow']);
		expect([39.9, 20].map(at)).toEqual(['orange', 'orange']);
		expect([19.9, 0].map(at)).toEqual(['red', 'red']);
		expect(levelColor(80, true)).toBe(levelColor(0, false));
	});

	it('formats grams', () => {
		expect(grams(1234.5)).toBe('1,235 g');
		expect(grams(12.3)).toBe('12.3 g');
		expect(grams(12.34)).toBe('12.34 g');
		expect(grams(12.345)).toBe('12.35 g');
		expect(grams(0)).toBe('0 g');
	});

	it('formats ranges', () => {
		expect(range(190, 230, '°C')).toBe('190–230°C');
		expect(range(null, 200, ' mm/s')).toBe('200 mm/s');
		expect(range(null, null, '°C')).toBeNull();
	});

	it('picks readable text on swatches', () => {
		expect(contrastText('#FFFFFF')).toBe('black');
		expect(contrastText('#000000')).toBe('white');
		expect(contrastText(null)).toBe('black');
	});

	it('drops empty query params', () => {
		expect(toQuery({ q: 'pla', low_stock: false, material: '', include_empty: true })).toBe(
			'?q=pla&include_empty=true'
		);
		expect(toQuery({})).toBe('');
		expect(toQuery({ fields: { abc: 'Sunlu S4', def: '' } })).toBe('?field.abc=Sunlu+S4');
	});

	it('formats signed grams for the weight history', () => {
		expect(signedGrams(-12.5)).toBe('−12.5 g');
		expect(signedGrams(40)).toBe('+40 g');
		expect(signedGrams(0)).toBe('0 g');
	});

	it('labels weight events', () => {
		expect(eventLabel('weigh_in')).toBe('Weigh-in');
		expect(eventLabel('something_new')).toBe('something_new');
	});

	it('keeps plain dates on the same day', () => {
		expect(dateOnly('2026-03-01')).toBe('Mar 1, 2026');
		expect(dateOnly(null)).toBe('');
	});

	it('round-trips datetime-local values', () => {
		const iso = fromLocalInput('2026-11-27T12:30');
		expect(iso).not.toBeNull();
		expect(toLocalInput(iso)).toBe('2026-11-27T12:30');
		expect(fromLocalInput('')).toBeNull();
	});

	it('shows the local day of a timestamp', () => {
		expect(dayOf('2026-11-27T15:00:00Z')).toMatch(/^Nov 2[67], 2026$/);
		expect(dayOf(null)).toBe('');
	});

	it('describes how something was acquired', () => {
		const base = { acquisition: 'bought' as const, purchase_date: null, vendor: null };
		expect(acquiredLine(base)).toBeNull();
		expect(acquiredLine({ ...base, purchase_date: '2026-11-27', vendor: 'Micro Center' })).toBe(
			'Bought Nov 27, 2026 from Micro Center'
		);
		expect(acquiredLine({ ...base, acquisition: 'gift', vendor: 'Sam' })).toBe('Gift from Sam');
		expect(acquiredLine({ ...base, acquisition: 'other' })).toBe('Acquired');
	});

	it('names the store a link points at', () => {
		expect(storeName('https://www.amazon.com/dp/B0')).toBe('amazon.com');
		expect(storeName('https://us.store.bambulab.com/products/pla')).toBe('us.store.bambulab.com');
		expect(storeName(null)).toBe('');
		expect(storeName('not a url')).toBe('');
	});

	it('bands humidity readings', () => {
		expect(humidityLevel(12)).toBe('dry');
		expect(humidityLevel(20)).toBe('ok');
		expect(humidityLevel(40)).toBe('ok');
		expect(humidityLevel(40.1)).toBe('humid');
	});
});

describe('several spools in one entry', () => {
	it('shows the count and one spool’s weight', () => {
		expect(netWeight({ spool_count: 2, spool_weight_g: 1000, initial_weight_g: 2000 })).toBe(
			'2 × 1,000 g'
		);
		expect(netWeight({ spool_count: 1, spool_weight_g: 750, initial_weight_g: 750 })).toBe('750 g');
	});

	it('says how many are left once some are used up', () => {
		expect(spoolsLeft({ spool_count: 3, spools_left: 2 })).toBe('2 of 3 spools left');
		expect(spoolsLeft({ spool_count: 3, spools_left: 3 })).toBeNull();
		expect(spoolsLeft({ spool_count: 1, spools_left: 1 })).toBeNull();
	});
});

describe('changesSpoolCount', () => {
	it('spots merges and spool count changes', () => {
		expect(changesSpoolCount({ kind: 'correction', note: 'Merged in 2 spools' })).toBe(true);
		expect(changesSpoolCount({ kind: 'correction', note: 'Spools: 2 → 3' })).toBe(true);
		expect(changesSpoolCount({ kind: 'correction', note: 'Set on the spool page' })).toBe(false);
		expect(changesSpoolCount({ kind: 'quick_adjust', note: null })).toBe(false);
	});
});

describe('money', () => {
	it('formats and values what is left', () => {
		expect(money(12.4, 'USD')).toMatch(/12\.40/);
		expect(money(3, 'ZZ')).toBe('3.00 ZZ');
		expect(valueLeft({ purchase_price: 20, initial_weight_g: 1000, remaining_weight_g: 250 })).toBe(
			5
		);
		expect(
			valueLeft({ purchase_price: null, initial_weight_g: 1000, remaining_weight_g: 250 })
		).toBeNull();
	});
});

describe('printedAt', () => {
	it('is when it finished, or when it was added', () => {
		const sliced = { created_at: '2026-11-01T10:00:00Z', finished_at: null };
		expect(printedAt(sliced)).toBe('2026-11-01T10:00:00Z');
		expect(printedAt({ ...sliced, finished_at: '2026-11-03T08:30:00Z' })).toBe(
			'2026-11-03T08:30:00Z'
		);
		expect(printedAt({ created_at: '2026-11-01T10:00:00Z' })).toBe('2026-11-01T10:00:00Z');
	});
});

describe('storageSize', () => {
	it('reads in megabytes and gigabytes', () => {
		expect(storageSize(0)).toBe('0.0 MB');
		expect(storageSize(13 * 1024 * 1024 + 419430)).toBe('13.4 MB');
		expect(storageSize(500 * 1024 * 1024)).toBe('500 MB');
		expect(storageSize(1536 * 1024 * 1024)).toBe('1.5 GB');
	});
});

describe('duration', () => {
	it('reads like a clock', () => {
		expect(duration(2700)).toBe('45 min');
		// Under a minute, in seconds: a 20 s print isn't "0 min".
		expect(duration(20)).toBe('20 s');
		expect(duration(59.6)).toBe('60 s');
		expect(duration(60)).toBe('1 min');
		expect(duration(7500)).toBe('2 h 5 min');
		expect(duration(7200)).toBe('2 h');
		expect(duration(97200)).toBe('1 d 3 h');
		expect(duration(86400)).toBe('1 d');
	});
});

describe('kwh', () => {
	it('keeps two decimals under 10 and one from 10', () => {
		expect(kwh(1.94)).toBe('1.94 kWh');
		expect(kwh(12.345)).toBe('12.3 kWh');
		expect(kwh(0.3)).toBe('0.3 kWh');
	});
});
