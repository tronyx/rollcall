// @vitest-environment jsdom
import { flushSync } from 'svelte';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { fakeServer, refusal, type Asked } from '#lib/testing/server.ts';

vi.mock('$app/paths', () => ({ asset: (p: string) => p }));

import * as client from '#lib/api/client.ts';
import * as store from './lookups.svelte.ts';

let asked: Asked[];
/** What the server has, by path; a test changes it to stand for a change somewhere. */
let server: Record<string, unknown>;
let stopWatching: (() => void) | null = null;

const gets = (path: string) => asked.filter((a) => a.method === 'GET' && a.path === path).length;

/** Puts a list on screen: reads it in an effect, as a component would. */
function watch(read: () => unknown) {
	stopWatching = $effect.root(() => {
		$effect(() => void read());
	});
	flushSync();
}

/** Lets answers arrive and the timers that wait for them run. */
const settle = (ms = 0) => vi.advanceTimersByTimeAsync(ms);

beforeEach(() => {
	vi.useFakeTimers();
	server = {
		'/locations': [{ id: 'l1', name: 'Shelf' }],
		'/materials': [{ id: 'm1', code: 'PLA' }],
		'/brands': [{ id: 'b1', name: 'Prusament' }],
		'/custom-fields': []
	};
	asked = fakeServer((a) => (a.method === 'GET' ? server[a.path] : { status: 204 }));
});

afterEach(() => {
	stopWatching?.();
	stopWatching = null;
	// The module keeps the lists: the next test starts without them.
	store.resetLookups();
	vi.useRealTimers();
	vi.unstubAllGlobals();
});

describe('the shared lists', () => {
	it('are fetched once, however many ask', async () => {
		const { locations } = store.lookups;
		expect(locations.loaded).toBe(false);
		const [a, b] = await Promise.all([locations.load(), locations.load()]);
		expect(a).toEqual(server['/locations']);
		expect(b).toBe(a);
		expect(locations.loaded).toBe(true);
		await locations.load();
		expect(gets('/locations')).toBe(1);
		// Nobody asked for the others.
		expect(gets('/brands')).toBe(0);
	});

	it('are fetched when a component first shows them, and kept for the next one', async () => {
		const { brands } = store.lookups;
		watch(() => brands.items);
		await settle();
		expect(brands.items).toEqual(server['/brands']);
		stopWatching!();
		watch(() => brands.items);
		await settle();
		expect(gets('/brands')).toBe(1);
	});

	it('are read again at once when their own topic changes, if they are on screen', async () => {
		const { locations, brands } = store.lookups;
		watch(() => [locations.items, brands.items]);
		await settle();
		server['/locations'] = [{ id: 'l1', name: 'Drybox' }];
		locations.changed(new Set(['locations']));
		brands.changed(new Set(['locations']));
		await settle();
		expect(locations.items).toEqual([{ id: 'l1', name: 'Drybox' }]);
		expect(gets('/locations')).toBe(2);
		// Not its topic.
		expect(gets('/brands')).toBe(1);
	});

	it('wait until they are asked for when they are not on screen', async () => {
		const { materials } = store.lookups;
		await materials.load();
		materials.changed(new Set(['materials']));
		await settle(60_000);
		expect(gets('/materials')).toBe(1);
		await materials.load();
		expect(gets('/materials')).toBe(2);
	});

	it('are read at most every half minute for changes that only may touch them', async () => {
		const { brands } = store.lookups;
		watch(() => brands.items);
		await settle();
		// A burst of spool changes by someone else: a sensor, a printer.
		for (let i = 0; i < 20; i++) {
			brands.changed(new Set(['spools']));
			await settle(1_000);
		}
		expect(gets('/brands')).toBe(1);
		await settle(store.SOFT_EVERY_MS);
		expect(gets('/brands')).toBe(2);
		// Long after the last read, the next such change is read at once.
		await settle(store.SOFT_EVERY_MS);
		brands.changed(new Set(['spools']));
		await settle();
		expect(gets('/brands')).toBe(3);
	});

	it('are read again after everything may have changed, or a backup was restored', async () => {
		const { customFields } = store.lookups;
		watch(() => customFields.items);
		await settle();
		customFields.changed(new Set(['*']));
		await settle();
		customFields.changed(new Set(['backups']));
		await settle();
		expect(gets('/custom-fields')).toBe(3);
	});

	it("show this tab's own save at once: a spool added with a new brand", async () => {
		const { brands, customFields } = store.lookups;
		watch(() => [brands.items, customFields.items]);
		await settle();
		server['/brands'] = [...(server['/brands'] as unknown[]), { id: 'b2', name: 'Polymaker' }];
		await client.api.createSpool({} as Parameters<typeof client.api.createSpool>[0]);
		await settle(50);
		expect(brands.items).toHaveLength(2);
		expect(gets('/brands')).toBe(2);
		expect(gets('/custom-fields')).toBe(1);
	});

	it('hear several saves in a row as one', async () => {
		const { locations } = store.lookups;
		watch(() => locations.items);
		await settle();
		for (let i = 0; i < 5; i++) await client.api.deleteSpool(`s${i}`);
		await settle(50);
		expect(gets('/locations')).toBe(2);
	});

	it('do not read again for every weight taken off a spool', async () => {
		const { locations, brands } = store.lookups;
		watch(() => [locations.items, brands.items]);
		await settle();
		for (let i = 0; i < 5; i++) {
			await client.api.adjustWeight('abc', { kind: 'quick_adjust', delta_g: -10 });
			await settle(1_000);
		}
		expect(gets('/locations')).toBe(1);
		expect(gets('/brands')).toBe(1);
		// In the end it is read, like someone else's change.
		await settle(store.SOFT_EVERY_MS);
		expect(gets('/locations')).toBe(2);
	});

	it('keep the last list when reading it again fails, and try again when asked', async () => {
		const { materials } = store.lookups;
		await materials.load();
		const had = server['/materials'];
		server['/materials'] = refusal(500, 'internal', 'boom');
		materials.changed(new Set(['materials']));
		await expect(materials.load()).rejects.toThrow();
		expect(materials.items).toEqual(had);
		server['/materials'] = [{ id: 'm2', code: 'PETG' }];
		expect(await materials.load()).toEqual([{ id: 'm2', code: 'PETG' }]);
	});

	it('read again when a change comes in while the answer is on its way', async () => {
		const { locations } = store.lookups;
		watch(() => locations.items);
		// The first read is out; the list changes before it is back.
		locations.changed(new Set(['locations']));
		await settle();
		expect(gets('/locations')).toBe(2);
	});

	it('take a list a page has just read or saved', async () => {
		const { locations } = store.lookups;
		locations.set([{ id: 'l9', name: 'Garage' }] as never);
		expect(await locations.load()).toEqual([{ id: 'l9', name: 'Garage' }]);
		expect(gets('/locations')).toBe(0);
	});

	it('are forgotten at sign-out, with an answer still on its way for the account before', async () => {
		const { locations, brands } = store.lookups;
		await brands.load();
		const slow = locations.load();
		store.resetLookups();
		await slow;
		expect(locations.items).toEqual([]);
		expect(locations.loaded).toBe(false);
		expect(brands.items).toEqual([]);
		// The next account's are fetched anew.
		server['/brands'] = [{ id: 'b7', name: 'Other' }];
		expect(await brands.load()).toEqual([{ id: 'b7', name: 'Other' }]);
		// And it no longer hears saves until a list is asked for again.
		store.resetLookups();
		await client.api.deleteSpool('s1');
		await settle(50);
		expect(gets('/brands')).toBe(2);
	});
});
