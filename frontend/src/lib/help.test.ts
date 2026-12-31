// Each help entry's docs link points at a page in docs/ and a heading on it,
// so a renamed heading or page fails here rather than in someone's browser.
// Every entry is also used by a field somewhere.
import { describe, expect, it } from 'vitest';
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { HELP, helpDocUrl, type HelpEntry } from './help.ts';

const at = (path: string) => new URL(path, import.meta.url);

/**
 * A heading's anchor as the docs site makes it (.github/mkdocs/hooks.py,
 * github_slug): lower case, letters, digits, spaces, hyphens, underscores
 * and the emoji variation selector kept, spaces made hyphens.
 */
function githubSlug(heading: string): string {
	return [...heading.trim().toLowerCase()]
		.filter((c) => /[\p{L}\p{N}]/u.test(c) || ' -_\uFE0F'.includes(c))
		.join('')
		.replaceAll(' ', '-');
}

/** The anchors of a page's headings, leaving out code blocks. */
function anchors(markdown: string): Set<string> {
	const text = markdown.replace(/^ *```.*?^ *```/gms, '');
	const out = new Set<string>();
	for (const [, heading] of text.matchAll(/^#{1,6} +(.+?) *#* *$/gm)) {
		// What the heading reads as: links, code and emphasis as their text.
		const plain = heading
			.replace(/!?\[([^\]]*)\]\([^)]*\)/g, '$1')
			.replace(/[`*]/g, '')
			.replace(/\{[^}]*\}$/, '');
		out.add(githubSlug(plain));
	}
	return out;
}

const entries = Object.entries(HELP) as [string, HelpEntry][];

describe('githubSlug', () => {
	it('makes the anchors the docs already link to', () => {
		expect(githubSlug('🔌 Spoolman API')).toBe('-spoolman-api');
		expect(githubSlug("⏳ Slices wait until they're printed")).toBe(
			'-slices-wait-until-theyre-printed'
		);
		expect(githubSlug('What Rollcall does with a print')).toBe('what-rollcall-does-with-a-print');
		expect(githubSlug('⚙️ Settings')).toBe('\uFE0F-settings');
	});
});

describe('the help catalog', () => {
	it('has short texts', () => {
		for (const [id, e] of entries) {
			expect(e.text.trim(), id).toBe(e.text);
			expect(e.text.length, id).toBeGreaterThan(20);
			expect(e.text.length, id).toBeLessThanOrEqual(280);
			// What it says instead on a hosted Rollcall, if that differs.
			if (e.hosted !== undefined) {
				expect(e.hosted.trim(), id).toBe(e.hosted);
				expect(e.hosted.length, id).toBeGreaterThan(20);
				expect(e.hosted.length, id).toBeLessThanOrEqual(280);
				expect(e.hosted, id).not.toBe(e.text);
			}
		}
	});

	it.each(entries.filter(([, e]) => e.doc))('%s links to a heading in docs/', (_, e) => {
		const match = /^([a-z-]+)\/#(.+)$/.exec(e.doc!);
		expect(match, `${e.doc} is page/#anchor`).not.toBeNull();
		const [, page, anchor] = match!;
		const file = at(`../../../docs/${page}.md`);
		expect(existsSync(file), `docs/${page}.md`).toBe(true);
		expect([...anchors(readFileSync(file, 'utf8'))]).toContain(decodeURIComponent(anchor));
	});

	it('links to the docs site', () => {
		expect(helpDocUrl('printers/#-spoolman-api')).toBe(
			'https://docs.rollcallapp.dev/printers/#-spoolman-api'
		);
	});

	it('is used by a field', () => {
		const sources: string[] = [];
		const walk = (dir: URL) => {
			for (const d of readdirSync(dir, { withFileTypes: true })) {
				if (d.isDirectory()) walk(new URL(`${d.name}/`, dir));
				else if (d.name.endsWith('.svelte'))
					sources.push(readFileSync(new URL(d.name, dir), 'utf8'));
			}
		};
		walk(at('../'));
		const all = sources.join('\n');
		for (const [id] of entries) expect(all, id).toContain(`id="${id}"`);
	});
});
