import { describe, expect, it } from 'vitest';
import { WedgeDetector, classify } from './scan.ts';

const ID = '0192f0a4-7b1c-7d2e-9f00-123456789abc';

describe('barcode scanners', () => {
	it('tells a scanner from typing', () => {
		const d = new WedgeDetector();
		let t = 1000;
		const type = (s: string, gap: number) => {
			let out: string | null = null;
			for (const k of [...s, 'Enter']) {
				t += gap;
				out = d.feed(k, t) ?? out;
			}
			return out;
		};
		expect(type('4006381333931', 10)).toBe('4006381333931');
		// A person types slower.
		expect(type('4006381333931', 150)).toBeNull();
		// Too short to be a barcode.
		expect(type('12', 5)).toBeNull();
		// Shift for capitals doesn't break a scan.
		t += 1000;
		expect([...'RC'].flatMap((k) => ['Shift', k])).toHaveLength(4);
		for (const k of ['Shift', 'R', 'Shift', 'C', '-', '0', '0', '4', '2']) d.feed(k, (t += 5));
		expect(d.feed('Enter', (t += 5))).toBe('RC-0042');
	});

	it('knows Rollcall labels and tags', () => {
		const o = 'https://rollcall.example';
		expect(classify(`${o}/spools/${ID}`, o, '')).toEqual({ kind: 'spool', id: ID });
		expect(classify(`${o}/?location_id=${ID}`, o, '')).toEqual({ kind: 'location', id: ID });
		expect(classify(' 4006381333931 ', o, '')).toEqual({ kind: 'code', code: '4006381333931' });
	});
});
