import { afterEach, describe, expect, it, vi } from 'vitest';
import type { Spool, SpoolQuery } from '#lib/api/types.ts';
import { makeSpool } from '#lib/testing/fixtures.ts';
import { fakeServer, refusal, type Asked, type Reply } from '#lib/testing/server.ts';

vi.mock('$app/paths', () => ({ asset: (p: string) => p }));

import { MOST, PAGE, SpoolList } from './spoolList.svelte.ts';

/** `n` spools with ids `s<from>`, `s<from + 1>`, … */
const some = (n: number, from = 0): Spool[] =>
	Array.from({ length: n }, (_, i) => makeSpool({ id: `s${from + i}` }));

const summary = { total: 0, mine: 0, shared: 0, needs_drying: 0, hues: [] };

/** A page of the list as the server sends it: the spools, and where the rest starts. */
const page = (items: Spool[], next: string | null, total: number): Reply => ({
	body: items,
	headers: { 'x-total-count': String(total), ...(next ? { 'x-next-cursor': next } : {}) }
});

const param = (a: Asked, name: string) =>
	new URL(a.path, 'http://rollcall.test').searchParams.get(name);
const isSummary = (a: Asked) => a.path.startsWith('/spools/summary');

/** A server with `all` spools that pages them the way Rollcall does. */
function inventory(all: Spool[]) {
	return fakeServer((a) => {
		if (isSummary(a)) return { ...summary, total: all.length, mine: all.length };
		const from = Number(param(a, 'cursor') ?? 0);
		const limit = Number(param(a, 'limit'));
		const end = Math.min(all.length, from + limit);
		return page(all.slice(from, end), end < all.length ? String(end) : null, all.length);
	});
}

afterEach(() => vi.unstubAllGlobals());

describe('the paged spool list', () => {
	it('loads the first page with the filters, and the counts beside it', async () => {
		const asked = inventory(some(150));
		const list = new SpoolList(() => ({ q: 'pla', sort: 'remaining' }) as SpoolQuery);
		expect(list.loading).toBe(true);
		await list.load();

		expect(list.loading).toBe(false);
		expect(list.loaded).toBe(true);
		expect(list.spools).toHaveLength(PAGE);
		expect(list.total).toBe(150);
		expect(list.next).toBe('60');
		expect(list.summary?.mine).toBe(150);
		const first = asked.find((a) => !isSummary(a))!;
		expect(param(first, 'q')).toBe('pla');
		expect(param(first, 'sort')).toBe('remaining');
		expect(param(first, 'limit')).toBe(String(PAGE));
		// The counts are over everything that matches, not one page of it.
		const counts = asked.find(isSummary)!;
		expect(param(counts, 'q')).toBe('pla');
		expect(param(counts, 'limit')).toBeNull();
	});

	it('adds the next pages below, until there are no more', async () => {
		const asked = inventory(some(150));
		const list = new SpoolList(() => ({}));
		await list.load();
		await list.more();
		expect(list.spools).toHaveLength(120);
		expect(list.next).toBe('120');
		await list.more();
		expect(list.spools.map((s) => s.id)).toEqual(some(150).map((s) => s.id));
		expect(list.next).toBeNull();

		const before = asked.length;
		await list.more();
		expect(asked).toHaveLength(before);
	});

	it('does not show a spool twice when the list moved between pages', async () => {
		const [a, b, c] = some(3);
		fakeServer((asked) => {
			if (isSummary(asked)) return summary;
			// A spool was added at the top meanwhile: `b` comes again.
			return param(asked, 'cursor') ? page([b, c], null, 3) : page([a, b], 'x', 3);
		});
		const list = new SpoolList(() => ({}));
		await list.load();
		await list.more();
		expect(list.spools.map((s) => s.id)).toEqual([a.id, b.id, c.id]);
	});

	it('asks for one page at a time, however often the end comes into view', async () => {
		const asked = inventory(some(150));
		const list = new SpoolList(() => ({}));
		await list.load();
		const before = asked.length;
		await Promise.all([list.more(), list.more(), list.more()]);
		expect(asked).toHaveLength(before + 1);
		expect(list.spools).toHaveLength(120);
	});

	it('keeps the list when a page fails, says why, and can try again', async () => {
		const all = some(100);
		let down = false;
		fakeServer((a) => {
			if (isSummary(a)) return summary;
			if (down) return refusal(503, 'unavailable', 'The server is busy. Try again.');
			return param(a, 'cursor')
				? page(all.slice(60), null, 100)
				: page(all.slice(0, 60), '60', 100);
		});
		const list = new SpoolList(() => ({}));
		await list.load();
		down = true;
		await list.more();
		expect(list.moreError).toBeTruthy();
		expect(list.spools).toHaveLength(60);
		expect(list.next).toBe('60');
		expect(list.loadingMore).toBe(false);

		down = false;
		await list.more();
		expect(list.moreError).toBeNull();
		expect(list.spools).toHaveLength(100);
	});

	it('tells a failed first load from an empty inventory', async () => {
		fakeServer(() => refusal(500, 'internal', 'boom'));
		const list = new SpoolList(() => ({}));
		await list.load();
		expect(list.loading).toBe(false);
		expect(list.loaded).toBe(false);
		expect(list.error).toBeTruthy();
		expect(list.spools).toEqual([]);
	});

	it('keeps what is shown when bringing it up to date fails', async () => {
		let down = false;
		const all = some(10);
		fakeServer((a) => {
			if (down) return refusal(500, 'internal', 'boom');
			return isSummary(a) ? summary : page(all, null, 10);
		});
		const list = new SpoolList(() => ({}));
		await list.load();
		down = true;
		await list.reload();
		expect(list.error).toBeTruthy();
		expect(list.spools).toHaveLength(10);
		expect(list.loaded).toBe(true);

		down = false;
		await list.reload();
		expect(list.error).toBeNull();
	});

	it('shows the list even when its counts could not be read', async () => {
		fakeServer((a) => (isSummary(a) ? refusal(500, 'internal', 'boom') : page(some(3), null, 3)));
		const list = new SpoolList(() => ({}));
		await list.load();
		expect(list.error).toBeNull();
		expect(list.spools).toHaveLength(3);
		expect(list.summary).toBeNull();
	});

	it('brings up to date as many spools as are loaded, in one request', async () => {
		const asked = inventory(some(300));
		const list = new SpoolList(() => ({}));
		await list.load();
		await list.more();
		await list.more();
		expect(list.spools).toHaveLength(180);

		asked.length = 0;
		await list.reload();
		const pages = asked.filter((a) => !isSummary(a));
		expect(pages).toHaveLength(1);
		expect(param(pages[0], 'limit')).toBe('180');
		expect(list.spools).toHaveLength(180);
		expect(list.next).toBe('180');
	});

	it('never asks for more than the server gives at once', async () => {
		const asked = inventory([]);
		const list = new SpoolList(() => ({}));
		await list.load({}, MOST * 3);
		expect(
			param(
				asked.find((a) => !isSummary(a))!,
				'limit'
			)
		).toBe(String(MOST));
	});

	it('drops the slower answer to an older search', async () => {
		const answers = new Map<string, (r: Reply) => void>();
		fakeServer((a) => {
			if (isSummary(a)) return summary;
			return new Promise<Reply>((done) => answers.set(param(a, 'q')!, done));
		});
		const list = new SpoolList(() => ({}));
		const old = list.load({ q: 'pl' } as SpoolQuery);
		const newer = list.load({ q: 'pla' } as SpoolQuery);
		await vi.waitFor(() => expect(answers.has('pla')).toBe(true));
		answers.get('pla')!(page(some(2, 100), null, 2));
		await newer;
		// The first never got as far as asking, or its answer comes too late.
		answers.get('pl')?.(page(some(5), null, 5));
		await old;
		expect(list.spools.map((s) => s.id)).toEqual(['s100', 's101']);
		expect(list.total).toBe(2);
	});

	it('does not add a page that was asked for before the list was loaded anew', async () => {
		let late: ((r: Reply) => void) | null = null;
		const all = some(100);
		fakeServer((a) => {
			if (isSummary(a)) return summary;
			if (param(a, 'cursor')) return new Promise<Reply>((done) => (late = done));
			return param(a, 'q') ? page(some(1, 500), null, 1) : page(all.slice(0, 60), '60', 100);
		});
		let q: SpoolQuery = {};
		const list = new SpoolList(() => q);
		await list.load();
		const more = list.more();
		await vi.waitFor(() => expect(late).not.toBeNull());
		// The filter changes while the second page is on its way.
		q = { q: 'teal' } as SpoolQuery;
		await list.load();
		late!(page(all.slice(60), null, 100));
		await more;
		expect(list.spools.map((s) => s.id)).toEqual(['s500']);
		expect(list.loadingMore).toBe(false);
	});

	it('shows a changed spool in place, and counts again', async () => {
		const all = some(3);
		const asked = fakeServer((a) => (isSummary(a) ? summary : page(all, null, 3)));
		const list = new SpoolList(() => ({}));
		await list.load();
		asked.length = 0;

		list.replace({ ...all[1], remaining_weight_g: 5 });
		expect(list.spools[1].remaining_weight_g).toBe(5);
		await vi.waitFor(() => expect(asked.filter(isSummary)).toHaveLength(1));
		expect(asked.every(isSummary)).toBe(true);
	});

	describe('a new spool', () => {
		/** A server that keeps `all` sorted by color name, the way the chosen sort asks. */
		function sorted(all: Spool[]) {
			const byName = () => [...all].sort((x, y) => x.color_name.localeCompare(y.color_name));
			const asked = fakeServer((a) => {
				if (isSummary(a)) return { ...summary, total: all.length, mine: all.length };
				const limit = Number(param(a, 'limit'));
				const items = byName();
				return page(items.slice(0, limit), limit < items.length ? 'more' : null, items.length);
			});
			return { asked, byName };
		}
		const named = (id: string, color_name: string) => makeSpool({ id, color_name });

		it('lands where the sort puts it, not on top', async () => {
			const all = [named('a', 'Alpha'), named('c', 'Charlie'), named('e', 'Echo')];
			const { asked } = sorted(all);
			const list = new SpoolList((): SpoolQuery => ({ sort: 'color' }));
			await list.load();
			asked.length = 0;

			const d = named('d', 'Delta');
			all.push(d);
			await list.add();
			expect(list.spools.map((s) => s.id)).toEqual(['a', 'c', 'd', 'e']);
			expect(list.total).toBe(4);
			// Asked with the sort and filters as they are now.
			const reload = asked.find((a) => !isSummary(a))!;
			expect(param(reload, 'sort')).toBe('color');
		});

		it('lands in place when several are added at once, keeping what was loaded', async () => {
			const all = some(PAGE).map((s, i) => ({
				...s,
				color_name: `m${String(i).padStart(3, '0')}`
			}));
			const { byName } = sorted(all);
			const list = new SpoolList((): SpoolQuery => ({ sort: 'color' }));
			await list.load();
			expect(list.spools).toHaveLength(PAGE);

			const x = named('x', 'a-first');
			const y = named('y', 'm030b');
			all.push(x, y);
			await Promise.all([list.add(), list.add()]);
			// Both new spools show, and none that was on the page dropped off.
			expect(list.spools).toHaveLength(PAGE + 2);
			expect(list.spools.map((s) => s.id)).toEqual(byName().map((s) => s.id));
			expect(list.spools[0].id).toBe('x');
		});

		it('is not shown twice when it was already in the list (a merge)', async () => {
			const all = [named('a', 'Alpha'), named('b', 'Bravo')];
			sorted(all);
			const list = new SpoolList((): SpoolQuery => ({ sort: 'color' }));
			await list.load();
			await list.add();
			expect(list.spools.map((s) => s.id)).toEqual(['a', 'b']);
		});
	});
});
