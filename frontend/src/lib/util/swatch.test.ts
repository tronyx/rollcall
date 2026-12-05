import { describe, expect, it } from 'vitest';
import { swatchColor } from './swatch.ts';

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
