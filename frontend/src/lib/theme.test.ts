import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { readFileSync } from 'node:fs';
import {
	THEMES,
	apply,
	choose,
	chooseWidth,
	hexColor,
	isDark,
	savedMode,
	savedTheme,
	savedWidth,
	savedWorkshop,
	themeById
} from './theme.ts';

const file = (path: string) => readFileSync(new URL(path, import.meta.url), 'utf8');
const css = file('../app.css');
const html = file('../app.html');

/** `oklch(L% C H)` as `#rrggbb`, the way a browser paints it. */
function oklchHex(lightness: number, chroma: number, hue: number): string {
	const h = (hue * Math.PI) / 180;
	const [L, a, b] = [lightness / 100, chroma * Math.cos(h), chroma * Math.sin(h)];
	const l = (L + 0.3963377774 * a + 0.2158037573 * b) ** 3;
	const m = (L - 0.1055613458 * a - 0.0638541728 * b) ** 3;
	const s = (L - 0.0894841775 * a - 1.291485548 * b) ** 3;
	const gamma = (v: number) =>
		255 * (v <= 0.0031308 ? 12.92 * v : 1.055 * Math.max(v, 0) ** (1 / 2.4) - 0.055);
	return hexColor(
		gamma(4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s),
		gamma(-1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s),
		gamma(-0.0041960863 * l - 0.7034186147 * m + 1.707614701 * s)
	);
}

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
		const listed = html.match(/\/\^\(([a-z|]+)\)\$\/\.test\(theme\)/);
		expect(listed).not.toBeNull();
		expect(listed![1].split('|').sort()).toEqual(
			THEMES.map((t) => t.id)
				.filter((id) => id !== 'rollcall')
				.sort()
		);
	});

	// The picker's swatch is the one color kept here as well as in app.css.
	it('shows each theme in the accent app.css gives it', () => {
		for (const t of THEMES.filter((t) => t.id !== 'rollcall')) {
			const block = css.match(new RegExp(`\\[data-theme='${t.id}'\\] \\{([^}]+)\\}`));
			expect(block, t.id).not.toBeNull();
			expect(block![1].match(/--accent: (#[0-9a-f]{6});/)?.[1], t.id).toBe(t.accent);
		}
	});

	// The browser's bar is read from the page once it has loaded. Until then
	// app.html gives it Rollcall's own dark page color, which has to be the
	// one app.css paints.
	it('starts the browser bar in the dark page color of app.css', () => {
		const dark = css.match(/\n\.dark \{([^}]*--color-slate-950[^}]*)\}/)?.[1] ?? '';
		const hue = Number(dark.match(/--h: var\(--hue, ([\d.]+)\);/)?.[1]);
		const page = dark.match(/--color-slate-950: oklch\(([\d.]+)% ([\d.]+) var\(--h\)\);/);
		expect(page).not.toBeNull();
		const early = html.match(/bar\.content = dark \? '(#[0-9a-f]{6})' : '(#[0-9a-f]{6})'/);
		expect(early).not.toBeNull();
		expect(early![1]).toBe(oklchHex(Number(page![1]), Number(page![2]), hue));
		// And Tailwind's slate-50, the light page.
		expect(early![2]).toBe('#f8fafc');
	});
});

describe('workshop mode', () => {
	// Links drawn as chips or ring buttons (a model's tags, a backup's
	// Download) aren't underlined: their shape says what they are.
	it('underlines links in the text, not links drawn as controls', () => {
		const rule = css.slice(css.indexOf('A link looks like one'));
		const not = rule.slice(rule.indexOf('a:not('), rule.indexOf('text-decoration-line'));
		for (const left of ['.rounded-full', "[class*='ring-']", "[class*='btn']"]) {
			expect(not).toContain(left);
		}
	});

	// Decoration stops; a progress bar with no percentage keeps showing
	// that the work is going on.
	it('stops decorative animations, not the one that shows work going on', () => {
		const rule = css.slice(css.indexOf('Nor does decoration move'));
		const head = rule.slice(0, rule.indexOf('{'));
		expect(head).toContain('.feed-in');
		expect(head).toContain(".animate-pulse:not([role='progressbar'] > *)");
		expect(rule.slice(0, rule.indexOf('}'))).toContain('animation: none !important');
	});
});

describe('what is saved in the browser', () => {
	type Root = { dataset: Record<string, string>; dark: boolean; style: { colorScheme: string } };
	let root: Root;
	let stored: Map<string, string>;

	beforeEach(() => {
		stored = new Map();
		root = { dataset: {}, dark: false, style: { colorScheme: '' } };
		vi.stubGlobal('localStorage', {
			getItem: (k: string) => stored.get(k) ?? null,
			setItem: (k: string, v: string) => void stored.set(k, v),
			removeItem: (k: string) => void stored.delete(k)
		});
		vi.stubGlobal('document', {
			documentElement: {
				dataset: root.dataset,
				style: root.style,
				classList: { toggle: (_: string, on: boolean) => (root.dark = on) }
			},
			// No canvas here, so the browser bar is left alone.
			createElement: () => ({ getContext: () => null }),
			querySelector: () => null
		});
	});
	afterEach(() => vi.unstubAllGlobals());

	it('starts as Rollcall, following the device, with workshop mode off', () => {
		expect(savedTheme().id).toBe('rollcall');
		expect(savedMode()).toBe('system');
		expect(savedWorkshop()).toBe(false);
	});

	it('keeps a choice and puts it on the page', () => {
		choose(themeById('prusa'), 'dark', true);
		expect(savedTheme().id).toBe('prusa');
		expect(savedMode()).toBe('dark');
		expect(savedWorkshop()).toBe(true);
		expect(root.dataset).toEqual({ theme: 'prusa', contrast: 'high' });
		expect(root.dark).toBe(true);
		expect(root.style.colorScheme).toBe('dark');
	});

	it('takes workshop mode and the theme off again', () => {
		choose(themeById('prusa'), 'dark', true);
		choose(themeById('rollcall'), 'light', false);
		expect(savedWorkshop()).toBe(false);
		expect(stored.has('rollcall-contrast')).toBe(false);
		expect(root.dataset).toEqual({});
		expect(root.dark).toBe(false);
		expect(root.style.colorScheme).toBe('light');
	});

	it('leaves workshop mode as saved when only the theme or mode is applied', () => {
		choose(themeById('bambu'), 'light', true);
		apply(themeById('elegoo'), 'light');
		expect(root.dataset).toEqual({ theme: 'elegoo', contrast: 'high' });
		choose(themeById('elegoo'), 'dark');
		expect(savedWorkshop()).toBe(true);
	});

	it('ignores a saved value it does not know', () => {
		stored.set('rollcall-mode', 'sepia');
		stored.set('rollcall-contrast', 'yes');
		stored.set('rollcall-theme', 'voron');
		expect(savedMode()).toBe('system');
		expect(savedWorkshop()).toBe(false);
		expect(savedTheme().id).toBe('rollcall');
	});

	it('keeps a page width, and standard takes it off again', () => {
		expect(savedWidth()).toBe('standard');
		chooseWidth('full');
		expect(savedWidth()).toBe('full');
		expect(root.dataset.width).toBe('full');
		expect(html).toContain("localStorage.getItem('rollcall-width')");
		expect(html).toContain("width === 'full'");
		chooseWidth('standard');
		expect(stored.has('rollcall-width')).toBe(false);
		expect(root.dataset.width).toBeUndefined();
		stored.set('rollcall-width', 'huge');
		expect(savedWidth()).toBe('standard');
	});

	// app.html reads the same keys before the page paints.
	it('uses the keys and values app.html reads', () => {
		choose(themeById('creality'), 'dark', true);
		for (const [key, value] of stored) {
			expect(html, key).toContain(`localStorage.getItem('${key}')`);
			if (key !== 'rollcall-theme') expect(html, value).toContain(`=== '${value}'`);
		}
		expect([...stored.keys()].sort()).toEqual([
			'rollcall-contrast',
			'rollcall-mode',
			'rollcall-theme'
		]);
	});
});
