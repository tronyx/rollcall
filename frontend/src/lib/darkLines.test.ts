// Lines on dark pages use the line colors (`dark:ring-line`,
// `dark:border-line-soft`, `dark:ring-line-strong`), never the grey steps the
// dark surfaces are made of: a dark-800 line around a dark-800 field can't be
// seen. Nothing in app.css turns those steps into lines any more, so one
// written by habit would show as it is. See the line colors in app.css.
import { describe, expect, it } from 'vitest';
import { readFileSync, readdirSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

const src = fileURLToPath(new URL('..', import.meta.url));

function files(dir: string): string[] {
	return readdirSync(dir, { withFileTypes: true }).flatMap((e) => {
		const path = join(dir, e.name);
		if (e.isDirectory()) return files(path);
		return /\.(svelte|ts)$/.test(e.name) && !e.name.endsWith('.test.ts') ? [path] : [];
	});
}

const GREY_LINE =
	/(?<![\w:-])dark:(?:file:)?(?:ring|border|divide)-slate-(?:600|700|800)(?![\w-])/g;

describe('lines on dark pages', () => {
	it('use the line colors, not a surface grey', () => {
		const found = files(src).flatMap((path) =>
			[...readFileSync(path, 'utf8').matchAll(GREY_LINE)].map(
				(m) => `${path.slice(src.length)}: ${m[0]}`
			)
		);
		expect(found).toEqual([]);
	});

	it('are what the check looks for', () => {
		const sample = 'ring-1 ring-slate-200 dark:ring-slate-700 dark:hover:ring-slate-700';
		expect(sample.match(GREY_LINE)).toEqual(['dark:ring-slate-700']);
	});
});
