// The theme's accent is `accent-*`: Rollcall's orange, or a maker theme's
// own color. Pages and components say `accent-*`, so a class that means the
// accent says so, and `orange-*` is left for orange as such (there is none
// yet). app.css rules that pick out an orange class name its accent twin as
// well, so either one is styled the same. See `accent-*` in app.css.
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

// `.bg-orange-700` in a selector, and the class it stands for.
const ORANGE_SELECTOR = /\.([a-z]+(?:-[a-z]+)*)-orange-(50|[1-9]00|950)(?![\w-])/g;

/** Every selector list in the file, with the rules inside nested ones. */
function selectors(text: string): string[] {
	return [...text.matchAll(/([^{};]+)\{/g)].map((m) => m[1].trim());
}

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

	it('is picked out with its orange twin in app.css', () => {
		const missing = selectors(css).flatMap((list) =>
			[...list.matchAll(ORANGE_SELECTOR)]
				.map((m) => `.${m[1]}-accent-${m[2]}`)
				.filter((twin) => !list.includes(twin))
				.map((twin) => `${list}: ${twin}`)
		);
		expect(missing).toEqual([]);
	});

	it('is found the way the checks look for it', () => {
		const sample =
			'size-4 accent-orange-600 dark:hover:ring-orange-400/90 bg-accent-700 text-orange-x';
		expect(sample.match(ORANGE_CLASS)).toEqual([
			'accent-orange-600',
			'dark:hover:ring-orange-400/90'
		]);
		expect('--color-orange-700: red'.match(ORANGE_CLASS)).toBeNull();
		expect(selectors('.a :is(.bg-orange-700, .bg-accent-700) { b: c; }')).toEqual([
			'.a :is(.bg-orange-700, .bg-accent-700)'
		]);
	});
});
