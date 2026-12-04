import { describe, expect, it } from 'vitest';
import type { Spool } from '#lib/api/types.ts';
import {
	easter,
	family,
	hueGap,
	inSeason,
	printsWith,
	seasonal,
	suggestions,
	toHsl
} from './colorAdvice.ts';

let n = 0;
function spool(color_hex: string, material_code = 'PLA', status: Spool['status'] = 'sealed') {
	return { id: `s${n++}`, color_hex, material_code, status, color_name: color_hex } as Spool;
}

describe('color math', () => {
	it('reads hues', () => {
		expect(toHsl('#FF0000')?.[0]).toBe(0);
		expect(Math.round(toHsl('#00FF00')![0])).toBe(120);
		expect(toHsl('nope')).toBeNull();
	});
	it('measures around the wheel', () => {
		expect(hueGap(350, 10)).toBe(20);
		expect(hueGap(0, 180)).toBe(180);
	});
	it('groups materials', () => {
		expect(family('PLA-SILK')).toBe('PLA');
		expect(family('PLA+')).toBe('PLA');
		expect(printsWith('ABS', 'ASA')).toBe(true);
		expect(printsWith('PLA', 'PETG')).toBe(false);
		expect(printsWith('PVA', 'PVA')).toBe(false);
	});
});

describe('suggestions', () => {
	const red = spool('#E01010');
	const cyan = spool('#10D0E0');
	const cyan2 = spool('#12CCDD');
	const orange = spool('#E07010');
	const petgCyan = spool('#10D0E0', 'PETG');
	const usedUp = spool('#10D0E0', 'PLA', 'empty');
	const grey = spool('#808080');
	const all = [red, cyan, cyan2, orange, petgCyan, usedUp, grey];

	it('pairs the opposite color, once per look, of the same material in stock', () => {
		const s = suggestions(red, all);
		const opposite = s.find((x) => x.id === 'complementary');
		expect(opposite?.spools.map((x) => x.id)).toEqual([cyan.id]);
		expect(s.find((x) => x.id === 'analogous')?.spools.map((x) => x.id)).toEqual([orange.id]);
	});
	it('has nothing for greys', () => {
		expect(suggestions(grey, all)).toEqual([]);
	});
});

describe('holidays', () => {
	it('finds Easter', () => {
		expect(easter(2027).toDateString()).toBe(new Date(2027, 2, 28).toDateString());
	});
	it('shows two weeks ahead, and month-long ones all month', () => {
		const names = (d: Date) => inSeason(d).map((h) => h.id);
		expect(names(new Date(2026, 11, 12))).toContain('christmas');
		expect(names(new Date(2026, 11, 26))).not.toContain('christmas');
		expect(names(new Date(2026, 10, 30))).not.toContain('christmas');
		expect(names(new Date(2027, 5, 20))).toContain('pride');
		expect(names(new Date(2026, 11, 20))).toContain('new-year');
	});
	it('offers your spools of the other colors when the spool fits', () => {
		const red = spool('#C8102E');
		const green = spool('#1E7B34');
		const blue = spool('#1030C0');
		const s = seasonal(red, [red, green, blue], new Date(2026, 11, 15));
		const xmas = s.find((x) => x.holiday.id === 'christmas');
		expect(xmas?.colors.find((c) => c.hex === '#1E7B34')?.spool?.id).toBe(green.id);
		expect(seasonal(blue, [red, green, blue], new Date(2026, 11, 15))).toEqual([]);
	});
});
