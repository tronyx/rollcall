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

// One class list (a quoted string) with the old light grey and the dark
// token. Controls draw their line with a ring; a dashed border round an empty
// list is a decoration and may stay light.
const HALF_LINE =
	/["'`][^"'`]*?(?<![\w:-])(?:file:)?ring-slate-300(?![\w-])[^"'`]*?dark:(?:file:)?ring-line-strong[^"'`]*["'`]/g;

describe('lines on dark pages', () => {
	it('use the line colors, not a surface grey', () => {
		const found = files(src).flatMap((path) =>
			[...readFileSync(path, 'utf8').matchAll(GREY_LINE)].map(
				(m) => `${path.slice(src.length)}: ${m[0]}`
			)
		);
		expect(found).toEqual([]);
	});

	// A control's line is `ring-line-strong` in both modes: the light grey
	// beside a dark token is 1.48:1 on white, and misses workshop mode's 2 px.
	it('around a control are the same line in light mode', () => {
		const found = files(src).flatMap((path) =>
			[...readFileSync(path, 'utf8').matchAll(HALF_LINE)].map(
				(m) => `${path.slice(src.length)}: ${m[0].slice(0, 80)}`
			)
		);
		expect(found).toEqual([]);
	});

	it('are what the check looks for', () => {
		const sample = 'ring-1 ring-slate-200 dark:ring-slate-700 dark:hover:ring-slate-700';
		expect(sample.match(GREY_LINE)).toEqual(['dark:ring-slate-700']);
		expect('"ring-1 ring-slate-300 dark:ring-line-strong"'.match(HALF_LINE)).toHaveLength(1);
		expect('"ring-1 ring-line-strong"'.match(HALF_LINE)).toBeNull();
		expect('"border-dashed border-slate-300 dark:border-line-strong"'.match(HALF_LINE)).toBeNull();
	});
});
