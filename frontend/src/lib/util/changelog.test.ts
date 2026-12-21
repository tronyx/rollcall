import { readdirSync, readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { entryIds, onlyUnseen, parseChangelog, withUnreleased, type Inline } from './changelog.ts';

const SAMPLE = `# 📜 Changelog

The notable changes to Rollcall, newest first.

## Unreleased

### Added

- **Share this filament**: a filament's page offers it.
- Printers have slots.

## 0.4.0 (beta), 2026-12-11

Emailed invoices and more.

### Fixed

- An invoice over 1.5 MB couldn't be emailed.
`;

describe('parseChangelog', () => {
	it('reads versions and groups in order', () => {
		const versions = parseChangelog(SAMPLE);
		expect(versions.map((v) => v.title)).toEqual(['Unreleased', '0.4.0 (beta), 2026-12-11']);
		expect(versions.map((v) => v.groups.map((g) => g.title))).toEqual([['Added'], ['Fixed']]);
		expect(versions[0].intro).toEqual([]);
		expect(versions[1].intro).toHaveLength(1);
		expect(versions[0].groups[0].entries).toHaveLength(2);
	});

	it('entry keeps its nested lines', () => {
		const versions = parseChangelog(
			'## Unreleased\n\n### Added\n\n- The bullet\n  - nested\n  carried on\n- Next\n'
		);
		const entries = versions[0].groups[0].entries;
		expect(entries).toHaveLength(2);
		expect(entries[0].lines).toEqual([
			[{ kind: 'text', text: 'The bullet' }],
			[{ kind: 'text', text: 'nested carried on' }]
		]);
		// The id is the one this entry had before wrapped lines were joined.
		expect(entries[0].id).toBe('e0fb215e');
	});

	it('joins a wrapped line without an indent', () => {
		const entry = parseChangelog('## Unreleased\n\n### Added\n\n- First line\ncarried on\n')[0]
			.groups[0].entries[0];
		expect(entry.lines).toEqual([[{ kind: 'text', text: 'First line carried on' }]]);
	});

	it('keeps a paragraph inside an item', () => {
		const entries = parseChangelog(
			'## Unreleased\n\n### Added\n\n- Item\n\n  More about it.\n- Next\n'
		)[0].groups[0].entries;
		expect(entries).toHaveLength(2);
		expect(entries[0].lines).toEqual([
			[{ kind: 'text', text: 'Item' }],
			[{ kind: 'text', text: 'More about it.' }]
		]);
	});

	it('a paragraph in a group is an entry of its own', () => {
		const entries = parseChangelog('## Unreleased\n\n### Added\n\n- One.\n\nA note.\n')[0].groups[0]
			.entries;
		expect(entries.map((e) => [e.bullet, e.lines[0]])).toEqual([
			[true, [{ kind: 'text', text: 'One.' }]],
			[false, [{ kind: 'text', text: 'A note.' }]]
		]);
	});

	it('a tab-indented nested bullet', () => {
		const entry = parseChangelog('## Unreleased\n\n### Added\n\n- One\n\t- nested\n')[0].groups[0]
			.entries[0];
		expect(entry.lines).toEqual([
			[{ kind: 'text', text: 'One' }],
			[{ kind: 'text', text: 'nested' }]
		]);
	});

	it('autolinks', () => {
		const line = parseChangelog('## Unreleased\n\n### Added\n\n- See <https://x.y/z>.\n')[0]
			.groups[0].entries[0].lines[0];
		expect(line).toEqual([
			{ kind: 'text', text: 'See ' },
			{ kind: 'link', href: 'https://x.y/z', parts: [{ kind: 'text', text: 'https://x.y/z' }] },
			{ kind: 'text', text: '.' }
		]);
	});

	it('ids depend on text only', () => {
		const a = parseChangelog('## Unreleased\n\n### Added\n\n- Same words\n');
		const b = parseChangelog('## 0.5.0, 2027-01-01\n\n### Changed\n\n- Same words\n');
		const c = parseChangelog('## Unreleased\n\n### Added\n\n- Same word\n');
		expect(entryIds(a)).toEqual(entryIds(b));
		expect(entryIds(a)).not.toEqual(entryIds(c));
		expect(entryIds(a)[0]).toMatch(/^[0-9a-f]{8}$/);
	});

	it('inline formatting', () => {
		const line = parseChangelog(
			'## Unreleased\n\n### Added\n\n- **Bold** and `code` and [link](https://x.y)\n'
		)[0].groups[0].entries[0].lines[0];
		expect(line.map((p) => p.kind)).toEqual(['bold', 'text', 'code', 'text', 'link']);
		expect(line[0]).toEqual({ kind: 'bold', parts: [{ kind: 'text', text: 'Bold' }] });
		expect(line[2]).toEqual({ kind: 'code', text: 'code' });
		expect(line[4]).toEqual({
			kind: 'link',
			href: 'https://x.y',
			parts: [{ kind: 'text', text: 'link' }]
		});
	});

	it('links leave the repository', () => {
		const hrefs = (md: string) =>
			parseChangelog(`## Unreleased\n\n### Added\n\n- ${md}\n`)[0]
				.groups[0].entries[0].lines[0].filter(
					(p): p is Extract<Inline, { kind: 'link' }> => p.kind === 'link'
				)
				.map((p) => p.href);
		expect(hrefs('[a](docs/usage.md#-adding-a-spool)')).toEqual([
			'https://docs.rollcallapp.dev/usage/#-adding-a-spool'
		]);
		expect(hrefs('[a](docs/README.md)')).toEqual(['https://docs.rollcallapp.dev/']);
		expect(hrefs('[a](.github/SPONSORS.md)')).toEqual([
			'https://github.com/tronyx/rollcall/blob/main/.github/SPONSORS.md'
		]);
		expect(hrefs('[a](https://semver.org)')).toEqual(['https://semver.org']);
	});

	it('keeps bullets before the first group, under their lead-in', () => {
		const v = parseChangelog(
			'## 0.2.0 (beta), 2026-12-06\n\nA large release.\n\n**Before you upgrade:**\n\n- Set TRUSTED_PROXIES.\n- Make a backup.\n\n**Not yet tried:** some things.\n\n### Added\n\n- A thing.\n'
		)[0];
		expect(v.groups.map((g) => g.title)).toEqual(['Before you upgrade', 'Added']);
		expect(v.groups[0].entries).toHaveLength(2);
		expect(v.intro).toHaveLength(2);
		const bare = parseChangelog('## Unreleased\n\n- Loose bullet.\n\n### Added\n\n- A thing.\n')[0];
		expect(bare.groups.map((g) => g.title)).toEqual(['', 'Added']);
	});

	it('merges a group named twice', () => {
		const v = parseChangelog(
			'## Unreleased\n\n### Fixed\n\n- One.\n\n### Added\n\n- Two.\n\n### Fixed\n\n- Three.\n'
		)[0];
		expect(v.groups.map((g) => g.title)).toEqual(['Fixed', 'Added']);
		expect(v.groups[0].entries).toHaveLength(2);
	});

	it('onlyUnseen drops what was seen', () => {
		const versions = parseChangelog(SAMPLE);
		const [first, , fixed] = entryIds(versions);
		const left = onlyUnseen(versions, new Set([first, fixed]));
		expect(left).toHaveLength(1);
		expect(left[0].groups).toHaveLength(1);
		expect(left[0].groups[0].entries).toHaveLength(1);
		expect(left[0].groups[0].entries[0].lines[0]).toEqual([
			{ kind: 'text', text: 'Printers have slots.' }
		]);
	});

	it('parses the real changelog', () => {
		const versions = parseChangelog(readFileSync('../CHANGELOG.md', 'utf8'));
		expect(versions.length).toBeGreaterThan(5);
		for (const v of versions) for (const g of v.groups) expect(g.entries.length).toBeGreaterThan(0);
		const ids = entryIds(versions);
		const bullets = readFileSync('../CHANGELOG.md', 'utf8').match(/^- /gm)!.length;
		// Every bullet, and no paragraph (the real file has none inside a group).
		expect(ids).toHaveLength(bullets);
		expect(new Set(ids).size).toBe(ids.length);
	});
});

describe('withUnreleased', () => {
	const changelog =
		'# Changelog\n\nIntro.\n\n## 0.7.4 (beta), 2026-12-20\n\n### Fixed\n\n- Old fix.\n';

	it('puts the changelog.d files above the newest release, as the release script does', () => {
		const merged = withUnreleased(changelog, [
			'### Fixed\n\n- **B**: fix b.\n\n### Added\n\n- **A**: add a.\n  - nested\n',
			'Summary line.\n\n### Added\n\n- **C**: add c.\n'
		]);
		expect(merged).toBe(
			'# Changelog\n\nIntro.\n\n## Unreleased\n\nSummary line.\n\n### Added\n\n' +
				'- **A**: add a.\n  - nested\n- **C**: add c.\n\n### Fixed\n\n- **B**: fix b.\n\n' +
				'## 0.7.4 (beta), 2026-12-20\n\n### Fixed\n\n- Old fix.\n'
		);
		const versions = parseChangelog(merged);
		expect(versions[0].title).toBe('Unreleased');
		expect(versions[0].groups.map((g) => g.title)).toEqual(['Added', 'Fixed']);
	});

	it('leaves the changelog alone with no files, and reads Windows line endings', () => {
		expect(withUnreleased(changelog, [])).toBe(changelog);
		expect(withUnreleased(changelog, ['### Fixed\r\n\r\n- **B**: fix b.\r\n'])).toContain(
			'## Unreleased\n\n### Fixed\n\n- **B**: fix b.\n\n## 0.7.4'
		);
	});

	it('shows the unreleased entries of the real changelog.d', () => {
		const files = readdirSync('../changelog.d')
			.filter((f) => f.endsWith('.md') && f !== 'README.md')
			.map((f) => readFileSync(`../changelog.d/${f}`, 'utf8'));
		const versions = parseChangelog(withUnreleased(readFileSync('../CHANGELOG.md', 'utf8'), files));
		if (files.length) expect(versions[0].title).toBe('Unreleased');
		const bullets = files.join('\n').match(/^- /gm)?.length ?? 0;
		expect(versions[0].title === 'Unreleased' ? entryIds([versions[0]]) : []).toHaveLength(bullets);
	});
});
