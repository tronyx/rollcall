// The theme's accent is `accent-*`: Rollcall's orange, or a maker theme's
// own color. Pages and components say `accent-*`, so a class that means the
// accent says so, and `orange-*` is left for orange as such (there is none
// yet). The themes, dark pages and workshop mode recolor the accent's own
// steps and leave Tailwind's orange alone, so orange stays orange in every
// theme. See `accent-*` in app.css.
import { describe, expect, it } from 'vitest';
import { readFileSync, readdirSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

const src = fileURLToPath(new URL('..', import.meta.url));
const css = readFileSync(join(src, 'app.css'), 'utf8').replace(/\/\*[\s\S]*?\*\//g, '');

function files(dir: string): string[] {
	return readdirSync(dir, { withFileTypes: true }).flatMap((e) => {
		const path = join(dir, e.name);
		if (e.isDirectory()) return files(path);
		return /\.(svelte|ts)$/.test(e.name) && !e.name.endsWith('.test.ts') ? [path] : [];
	});
}

// A Tailwind class in an orange step: `bg-orange-700`, `dark:hover:ring-orange-400/90`.
const ORANGE_CLASS =
	/(?<![\w-])(?:[\w-]+:)*[a-z]+(?:-[a-z]+)*-orange-(?:50|[1-9]00|950)(?:\/\d+)?(?![\w-])/g;

// Orange named in a stylesheet: a step's variable, set or read, or an
// orange class in a selector, such as `--color-orange-700` or `.bg-orange-700`.
const ORANGE_IN_CSS =
	/--color-orange-[\w-]*|\.[a-z]+(?:-[a-z]+)*-orange-(?:50|[1-9]00|950)(?![\w-])/g;

describe('the accent', () => {
	it('is what pages and components name, not orange', () => {
		const found = files(src).flatMap((path) =>
			[...readFileSync(path, 'utf8').matchAll(ORANGE_CLASS)].map(
				(m) => `${path.slice(src.length)}: ${m[0]}`
			)
		);
		expect(found).toEqual([]);
	});

	it('is what app.css applies, not orange', () => {
		const found = [...css.matchAll(/@apply[^;]*;/g)].flatMap((m) => m[0].match(ORANGE_CLASS) ?? []);
		expect(found).toEqual([]);
	});

	it('is what app.css recolors, leaving orange alone', () => {
		expect(css.match(ORANGE_IN_CSS)).toBeNull();
	});

	it('is found the way the checks look for it', () => {
		const sample =
			'size-4 accent-orange-600 dark:hover:ring-orange-400/90 bg-accent-700 text-orange-x';
		expect(sample.match(ORANGE_CLASS)).toEqual([
			'accent-orange-600',
			'dark:hover:ring-orange-400/90'
		]);
		expect('--color-orange-700: red'.match(ORANGE_CLASS)).toBeNull();
		expect(
			'.a :is(.bg-orange-700, .bg-accent-700) { --color-orange-700: var(--color-accent-700); }'.match(
				ORANGE_IN_CSS
			)
		).toEqual(['.bg-orange-700', '--color-orange-700']);
		expect('.text-orange-x { color: var(--color-accent-700) }'.match(ORANGE_IN_CSS)).toBeNull();
	});
});
