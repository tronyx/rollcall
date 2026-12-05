import { describe, expect, it } from 'vitest';
import { readFileSync } from 'node:fs';
import { THEMES, hexColor, isDark, themeById } from './theme.ts';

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

	it('writes a color as #rrggbb', () => {
		expect(hexColor(248, 250, 252)).toBe('#f8fafc');
		expect(hexColor(2, 6, 24)).toBe('#020618');
		expect(hexColor(-3, 255.4, 300)).toBe('#00ffff');
	});

	// app.html applies the saved theme before the page paints, from its own
	// short list, and must not put an unknown id on the page.
	it('has the same themes in app.html as here', () => {
		const html = readFileSync(new URL('../app.html', import.meta.url), 'utf8');
		const listed = html.match(/\/\^\(([a-z|]+)\)\$\/\.test\(theme\)/);
		expect(listed).not.toBeNull();
		expect(listed![1].split('|').sort()).toEqual(
			THEMES.map((t) => t.id)
				.filter((id) => id !== 'rollcall')
				.sort()
		);
	});
});
