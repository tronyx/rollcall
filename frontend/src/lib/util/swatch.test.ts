import { describe, expect, it } from 'vitest';
import {
	CLEAR_COLOR,
	colorList,
	NATURAL_COLOR,
	normalizeHex,
	parseHexList,
	swatchColor,
	swatchFill,
	swatchLook,
	swatchOpacity
} from './swatch.ts';

describe('swatchColor', () => {
	it('keeps hex colors, short, long and with alpha', () => {
		expect(swatchColor('#FFFFFF')).toBe('#FFFFFF');
		expect(swatchColor(' #0b1437 ')).toBe('#0b1437');
		expect(swatchColor('#fff')).toBe('#fff');
		expect(swatchColor('#11223380')).toBe('#11223380');
	});

	it('treats a missing or unusable value as no color', () => {
		expect(swatchColor(null)).toBeNull();
		expect(swatchColor(undefined)).toBeNull();
		expect(swatchColor('')).toBeNull();
		expect(swatchColor('FFFFFF')).toBeNull();
		expect(swatchColor('#12345')).toBeNull();
		expect(swatchColor('red; background: url(x)')).toBeNull();
	});
});

describe('swatchLook', () => {
	it('draws one color as a solid and two side by side', () => {
		expect(swatchLook({ color_hex: '#FF0000' })).toEqual({
			colors: ['#FF0000'],
			kind: 'solid',
			finish: null,
			opacity: null
		});
		const two = swatchLook({ color_hex: '#FF0000', color_hex_secondary: '#0000FF' });
		expect([two.colors, two.kind]).toEqual([['#FF0000', '#0000FF'], 'split']);
	});

	it('prefers the color list, drops unusable entries and stops at eight', () => {
		const look = swatchLook({
			color_hex: '#000000',
			color_hexes: ['#FF0000', 'nope', '#00FF00', '#0000FF'],
			multi_color: 'gradient',
			finish: 'silk'
		});
		expect(look).toEqual({
			colors: ['#FF0000', '#00FF00', '#0000FF'],
			kind: 'gradient',
			finish: 'silk',
			opacity: null
		});
		const many = swatchLook({ color_hexes: Array.from({ length: 12 }, () => '#123456') });
		expect(many.colors).toHaveLength(8);
	});

	it('ignores a second color without a first, and a blend of one color', () => {
		expect(swatchLook({ color_hex: null, color_hex_secondary: '#0000FF' }).kind).toBe('none');
		expect(swatchLook({ color_hex: '#FF0000', multi_color: 'gradient' }).kind).toBe('solid');
	});

	it('thins a translucent color by its TD value', () => {
		expect(swatchLook({ color_hex: '#FF0000', finish: 'translucent' }).opacity).toBe(55);
		expect(swatchLook({ color_hex: '#FF0000', finish: 'translucent', td_value: 6 }).opacity).toBe(
			58
		);
		expect(swatchLook({ color_hex: '#FF0000', finish: 'matte', td_value: 6 }).opacity).toBeNull();
		expect([swatchOpacity(0.5), swatchOpacity(40), swatchOpacity(null)]).toEqual([85, 30, 55]);
	});

	it('gives natural and clear filament a look of their own instead of "no color"', () => {
		expect(swatchLook({ color_name: 'Natural' })).toEqual({
			colors: [NATURAL_COLOR],
			kind: 'solid',
			finish: null,
			opacity: null
		});
		const clear = swatchLook({ color_name: 'Crystal Clear' });
		expect([clear.colors, clear.finish, clear.opacity]).toEqual([[CLEAR_COLOR], 'translucent', 40]);
		// A translucent filament without a color is clear, whatever it is called.
		expect(swatchLook({ color_name: 'Ice', finish: 'translucent' }).colors).toEqual([CLEAR_COLOR]);
		// A color that is known wins over the name.
		expect(swatchLook({ color_name: 'Natural', color_hex: '#F5F0E1' }).colors).toEqual(['#F5F0E1']);
		// Nothing to go by: no color.
		expect(swatchLook({ color_name: 'Jade White' }).kind).toBe('none');
		expect(swatchLook(null).kind).toBe('none');
	});
});

describe('swatchFill', () => {
	it('splits two colors on the diagonal and more into equal parts', () => {
		expect(swatchFill(['#111', '#222'], 'split')).toBe(
			'linear-gradient(135deg, #111 50%, #222 50%)'
		);
		expect(swatchFill(['#111', '#222', '#333'], 'split')).toBe(
			'conic-gradient(from 45deg, #111 0 33.33%, #222 0 66.67%, #333 0)'
		);
	});

	it('blends a gradient from the hub to the rim', () => {
		expect(swatchFill(['#111', '#222', '#333'], 'gradient')).toBe(
			'radial-gradient(closest-side, #111 34%, #222 65%, #333 96%)'
		);
	});

	it('paints each color through the given function', () => {
		expect(swatchFill(['#111'], 'solid', (c) => `mix(${c})`)).toBe(
			'linear-gradient(mix(#111), mix(#111))'
		);
		expect(swatchFill([], 'none')).toBeNull();
	});
});

describe('hex codes', () => {
	it('writes them the way the server stores them', () => {
		expect(normalizeHex('abc')).toBe('#AABBCC');
		expect(normalizeHex(' #1a2b3c ')).toBe('#1A2B3C');
		expect(normalizeHex('#12345')).toBeNull();
		expect(normalizeHex('red')).toBeNull();
	});

	it('reads a typed list, and refuses it when any part is wrong', () => {
		expect(parseHexList('#ff0000, 00ff00  #00F')).toEqual(['#FF0000', '#00FF00', '#0000FF']);
		expect(parseHexList('  ')).toEqual([]);
		expect(parseHexList('#ff0000 blue')).toBeNull();
	});

	it("lists a filament's colors from the list or the two older fields", () => {
		expect(colorList({ color_hexes: ['#111111', '#222222', '#333333'] })).toHaveLength(3);
		expect(colorList({ color_hex: '#111111', color_hex_secondary: '#222222' })).toEqual([
			'#111111',
			'#222222'
		]);
		expect(colorList({ color_hex: null, color_hex_secondary: '#222222' })).toEqual([]);
		expect(colorList(null)).toEqual([]);
	});
});
