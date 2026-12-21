// The changelog, read for the What's new window: CHANGELOG.md from the
// repository, built into the app, split into versions (`## `), their groups
// (`### Added`...) and the entries in them (`- `). An entry is known by a hash
// of its text, so the same entry moved from Unreleased to a version is still
// the same entry, and a reworded one is new.

/** A piece of a line: the little markdown the changelog uses. */
export type Inline =
	| { kind: 'text'; text: string }
	| { kind: 'bold'; parts: Inline[] }
	| { kind: 'code'; text: string }
	| { kind: 'link'; href: string; parts: Inline[] };

export interface Entry {
	id: string;
	/** False for a paragraph in a group rather than a bullet. */
	bullet: boolean;
	/** The bullet's line, then its nested bullets and paragraphs. */
	lines: Inline[][];
}

export interface Group {
	/** Added, Changed, Fixed... */
	title: string;
	entries: Entry[];
}

export interface Version {
	/** Unreleased, or a version and its date: "0.4.0 (beta), 2026-12-11". */
	title: string;
	/** The paragraphs before its first group. */
	intro: Inline[][];
	groups: Group[];
}

const REPOSITORY = 'https://github.com/tronyx/rollcall/blob/main/';
/** The documentation site, which docs/ is built into. */
export const DOCS_SITE = 'https://docs.rollcallapp.dev/';

/** The changelog built into this build, fetched only when it's needed:
 * CHANGELOG.md, with what's waiting in changelog.d/ as Unreleased. */
export async function loadChangelog(): Promise<string> {
	const files = import.meta.glob<string>(
		['../../../../changelog.d/*.md', '!../../../../changelog.d/README.md'],
		{ query: '?raw', import: 'default' }
	);
	const [changelog, unreleased] = await Promise.all([
		import('../../../../CHANGELOG.md?raw').then((m) => m.default),
		Promise.all(
			Object.keys(files)
				.sort()
				.map((f) => files[f]())
		)
	]);
	return withUnreleased(changelog, unreleased);
}

/** Keep a Changelog's sections, in its order, as `scripts/changelog.py`. */
const SECTIONS = ['Added', 'Changed', 'Deprecated', 'Removed', 'Fixed', 'Security'];

/**
 * The changelog with the files in changelog.d/ (one a pull request, each
 * with `### Added` and the like over its entries) as an Unreleased section
 * above the newest release, combined as `scripts/changelog.py release`
 * does: opening paragraphs first, then each section's entries in the
 * files' order. (The script takes the files in the order they were
 * committed; a build has no history, so here it's the order given.)
 */
export function withUnreleased(changelog: string, files: string[]): string {
	const intros: string[] = [];
	const sections = new Map<string, string[]>(SECTIONS.map((s) => [s, []]));
	for (const file of files) {
		const intro: string[] = [];
		let section: string[] | undefined;
		for (const line of file.replace(/\r\n/g, '\n').split('\n')) {
			const heading = /^### (.+)$/.exec(line);
			if (heading) section = sections.get(heading[1].trim());
			else if (!section) intro.push(line);
			else if (line.startsWith('- ')) section.push(line);
			else if (line.startsWith(' ') && line.trim() && section.length)
				section[section.length - 1] += `\n${line}`;
		}
		const text = intro.join('\n').trim();
		if (text) intros.push(text);
	}
	const parts = [
		...intros,
		...[...sections]
			.filter(([, entries]) => entries.length)
			.map(([title, entries]) => `### ${title}\n\n${entries.join('\n')}`)
	];
	if (!parts.length) return changelog;
	const unreleased = `## Unreleased\n\n${parts.join('\n\n')}\n\n`;
	const at = changelog.search(/^## /m);
	return at < 0
		? `${changelog.trimEnd()}\n\n${unreleased}`
		: changelog.slice(0, at) + unreleased + changelog.slice(at);
}

export function parseChangelog(markdown: string): Version[] {
	const versions: Version[] = [];
	let version: Version | undefined;
	let group: Group | undefined;
	// A list before the version's first heading, such as "Before you upgrade".
	let lead = false;
	let lastIntro: string | undefined;
	// `raw` is what the id is made from, one item per line of the file, so
	// joining wrapped lines for show never changes an id; `shown` is the lines
	// as they show: a wrapped line joined to the one before it.
	let entry: { raw: string[]; shown: string[]; bullet: boolean; gap: boolean } | undefined;
	const start = (text: string, bullet: boolean) => {
		entry = { raw: [text], shown: [text], bullet, gap: false };
	};
	const carryOn = (text: string) => {
		if (!entry) return;
		entry.shown[entry.shown.length - 1] += ` ${text}`;
	};

	// A group of the version, or the one already named so: two "### Fixed"
	// headings, from changes merged side by side, make one group.
	const groupNamed = (title: string): Group | undefined => {
		if (!version) return undefined;
		let found = version.groups.find((g) => g.title === title);
		if (!found) {
			found = { title, entries: [] };
			version.groups.push(found);
		}
		return found;
	};

	const finish = () => {
		if (entry && group) {
			group.entries.push({
				id: hash(entry.raw.join('\n')),
				bullet: entry.bullet,
				lines: entry.shown.map(inline)
			});
		}
		entry = undefined;
	};

	for (const line of markdown.split(/\r?\n/)) {
		if (line.startsWith('## ')) {
			finish();
			version = { title: line.slice(3).trim(), intro: [], groups: [] };
			versions.push(version);
			group = undefined;
			lead = false;
			lastIntro = undefined;
		} else if (line.startsWith('### ')) {
			finish();
			group = groupNamed(line.slice(4).trim());
			lead = false;
		} else if (line.startsWith('- ')) {
			finish();
			if (!group && version) {
				// A bold line ending in a colon just above names the list.
				const named = lastIntro && /^\*\*([^*]+?):?\*\*:?$/.exec(lastIntro);
				if (named) version.intro.pop();
				group = groupNamed(named ? named[1].trim() : '');
				lead = true;
			}
			lastIntro = undefined;
			if (group) start(line.slice(2).trim(), true);
		} else if (/^(?: {2,}|\t)\s*\S/.test(line) && entry) {
			// Indented: a nested bullet, a paragraph after a blank line, or the
			// bullet's text wrapped onto the next line.
			const text = line.trim();
			const nested = text.startsWith('- ');
			entry.raw.push(text.replace(/^- /, ''));
			if (nested || entry.gap) entry.shown.push(text.replace(/^- /, ''));
			else carryOn(text);
			entry.gap = false;
		} else if (line.trim()) {
			const text = line.trim();
			if (entry && !entry.gap) {
				// Wrapped without an indent: still the same line.
				entry.raw.push(text);
				carryOn(text);
				continue;
			}
			finish();
			if (version && (!group || lead)) {
				version.intro.push(inline(text));
				lastIntro = text;
				group = undefined;
			} else if (group) {
				start(text, false);
			}
		} else if (entry) {
			entry.gap = true;
		}
	}
	finish();
	for (const v of versions) v.groups = v.groups.filter((g) => g.entries.length > 0);
	return versions;
}

/** Every entry's id, in order. */
export function entryIds(versions: Version[]): string[] {
	return versions.flatMap((v) => v.groups.flatMap((g) => g.entries.map((e) => e.id)));
}

/** The changelog without the entries already seen, and without what that empties. */
export function onlyUnseen(versions: Version[], seen: ReadonlySet<string>): Version[] {
	return versions
		.map((v) => ({
			...v,
			groups: v.groups
				.map((g) => ({ ...g, entries: g.entries.filter((e) => !seen.has(e.id)) }))
				.filter((g) => g.entries.length > 0)
		}))
		.filter((v) => v.groups.length > 0);
}

/** FNV-1a, 32 bits, as 8 hex digits: short and the same in every browser. */
function hash(text: string): string {
	let h = 0x811c9dc5;
	for (let i = 0; i < text.length; i++) {
		h ^= text.charCodeAt(i);
		h = Math.imul(h, 0x01000193);
	}
	return (h >>> 0).toString(16).padStart(8, '0');
}

/** A link written for the repository, made to work from inside the app. */
function linkTarget(href: string): string {
	if (/^[a-z][a-z0-9+.-]*:/i.test(href)) return href;
	const doc = /^docs\/([\w-]+)\.md(#.*)?$/.exec(href);
	if (doc) return DOCS_SITE + (doc[1] === 'README' ? '' : `${doc[1]}/`) + (doc[2] ?? '');
	if (href.startsWith('#')) return `${REPOSITORY}CHANGELOG.md${href}`;
	return REPOSITORY + href.replace(/^\.\//, '');
}

function inline(text: string): Inline[] {
	const parts: Inline[] = [];
	let plain = '';
	const flush = () => {
		if (plain) parts.push({ kind: 'text', text: plain });
		plain = '';
	};
	let i = 0;
	while (i < text.length) {
		if (text.startsWith('**', i)) {
			const end = text.indexOf('**', i + 2);
			if (end > i + 2) {
				flush();
				parts.push({ kind: 'bold', parts: inline(text.slice(i + 2, end)) });
				i = end + 2;
				continue;
			}
		} else if (text[i] === '`') {
			const end = text.indexOf('`', i + 1);
			if (end > i) {
				flush();
				parts.push({ kind: 'code', text: text.slice(i + 1, end) });
				i = end + 1;
				continue;
			}
		} else if (text[i] === '<') {
			const auto = /^<(https?:\/\/[^>\s]+)>/.exec(text.slice(i));
			if (auto) {
				flush();
				parts.push({ kind: 'link', href: auto[1], parts: [{ kind: 'text', text: auto[1] }] });
				i += auto[0].length;
				continue;
			}
		} else if (text[i] === '[') {
			const link = /^\[([^\]]+)\]\(([^)\s]+)\)/.exec(text.slice(i));
			if (link) {
				flush();
				parts.push({ kind: 'link', href: linkTarget(link[2]), parts: inline(link[1]) });
				i += link[0].length;
				continue;
			}
		}
		plain += text[i];
		i++;
	}
	flush();
	return parts;
}
