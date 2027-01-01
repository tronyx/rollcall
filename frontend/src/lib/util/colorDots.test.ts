import { describe, expect, it } from 'vitest';
import type { Spool } from '#lib/api/types.ts';
import { colorDots } from './colorDots.ts';

const spool = (hex: string | null, remaining = 500, more: Partial<Spool> = {}) =>
	({ color_hex: hex, remaining_weight_g: remaining, color_name: '', ...more }) as Spool;
const hexes = (spools: Spool[]) => spools.map((s) => s.color_hex);

describe('colorDots', () => {
	it('goes around the wheel, then white to black', () => {
		const stock = ['#000000', '#0000FF', '#FFFFFF', '#FF0000', '#808080', '#00AA00'];
		const { dots, more } = colorDots(
			stock.map((c) => spool(c)),
			48
		);
		expect(hexes(dots)).toEqual(['#FF0000', '#00AA00', '#0000FF', '#FFFFFF', '#808080', '#000000']);
		expect(more).toBe(0);
	});

	it('shows a color once, from the spool with the most left', () => {
		const full = spool('#ff0000', 900);
		const stock = [spool('#FF0000', 100), full, spool('#FE0101', 300), spool('#0000FF')];
		expect(colorDots(stock, 48)).toEqual({ dots: [full, stock[3]], more: 0 });
	});

	it('keeps every kind of color when there are too many', () => {
		// Far more reds and oranges than fit, and one of each of the others.
		const warm = Array.from({ length: 200 }, (_, i) => {
			const hex = (n: number) => Math.round(n).toString(16).padStart(2, '0');
			return spool(`#${hex(150 + (i % 10) * 11)}${hex(i % 150)}${hex((i * 7) % 60)}`, 1000);
		});
		const others = ['#0000FF', '#00AA00', '#7030A0', '#000000', '#FFFFFF', '#808080'];
		const { dots, more } = colorDots([...warm, ...others.map((c) => spool(c, 10))], 48);
		expect(dots).toHaveLength(48);
		expect(more).toBeGreaterThan(0);
		expect(hexes(dots)).toEqual(expect.arrayContaining(others));
	});

	it('tells filaments of several colors apart from plain ones', () => {
		const two = spool('#FF0000', 500, { color_hexes: ['#FF0000', '#0000FF'] });
		const stock = [spool('#FF0000'), two, spool('#0000FF')];
		expect(colorDots(stock, 48).dots).toHaveLength(3);
	});

	it('has one dot for all without a known color', () => {
		expect(colorDots([spool(null), spool('red')], 48).dots).toHaveLength(1);
		expect(colorDots([], 48)).toEqual({ dots: [], more: 0 });
	});
});
