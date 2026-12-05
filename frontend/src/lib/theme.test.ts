import { describe, expect, it } from 'vitest';
import { THEMES, isDark, themeById } from './theme.ts';

describe('themes', () => {
	it('falls back to Rollcall for an unknown or missing theme', () => {
		expect(themeById('bambu').name).toBe('Bambu Lab');
		expect(themeById('nope').id).toBe('rollcall');
		expect(themeById(null).id).toBe('rollcall');
	});

	it('has one entry per id', () => {
		expect(new Set(THEMES.map((t) => t.id)).size).toBe(THEMES.length);
	});

	it('follows the device only when asked to', () => {
		expect(isDark('system', true)).toBe(true);
		expect(isDark('system', false)).toBe(false);
		expect(isDark('light', true)).toBe(false);
		expect(isDark('dark', false)).toBe(true);
	});
});
