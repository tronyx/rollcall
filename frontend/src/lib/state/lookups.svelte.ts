// The short lists nearly every page needs (locations, materials, brands,
// custom fields), fetched once and shared, instead of by each page that
// opens. Live updates and this tab's own saves say when one is out of date:
// a list on screen is read again, one that isn't waits until it is asked for.
import { createSubscriber } from 'svelte/reactivity';
import { api, handleSaved } from '#lib/api/client.ts';
import type { Brand, CustomField, Location, Material } from '#lib/api/types.ts';
import { EVERYTHING, onLiveChange } from '#lib/state/live.ts';

/** A list on screen is read again at most this often for changes that only may touch it. */
export const SOFT_EVERY_MS = 30_000;

export class Lookup<T> {
	#items = $state.raw<T[]>([]);
	/** Whether it has been fetched at all. */
	loaded = $state(false);
	#fetch: () => Promise<T[]>;
	#hard: readonly string[];
	#soft: readonly string[];
	#fresh = false;
	#inflight: Promise<T[]> | null = null;
	#watched = false;
	#softTimer: ReturnType<typeof setTimeout> | null = null;
	#lastFetch = 0;
	// Counts resets, so an answer for the account before isn't kept.
	#epoch = 0;
	#subscribe: () => void;

	/**
	 * `hard` topics change the list itself: it is read again at once if it is
	 * on screen. `soft` topics may have changed it (a spool added with a new
	 * brand, a move that changes how full a location is): for those it is
	 * read at most every `SOFT_EVERY_MS`, unless the change was made here.
	 */
	constructor(fetch: () => Promise<T[]>, hard: readonly string[], soft: readonly string[] = []) {
		this.#fetch = fetch;
		this.#hard = hard;
		this.#soft = soft;
		this.#subscribe = createSubscriber(() => {
			this.#watched = true;
			listen();
			if (!this.#fresh) this.refresh().catch(() => {});
			return () => {
				this.#watched = false;
			};
		});
	}

	/** The list, for a component: reading it keeps it up to date while it is on screen. */
	get items(): T[] {
		this.#subscribe();
		return this.#items;
	}

	/** The list, fetched if it isn't known or is out of date. */
	load(): Promise<T[]> {
		listen();
		// Fresh from when it was asked for: an answer still on its way is the list.
		if (this.#inflight) return this.#inflight;
		return this.#fresh ? Promise.resolve(this.#items) : this.refresh();
	}

	/** Fetches the list again. A failure leaves the last one in place. */
	refresh(): Promise<T[]> {
		if (this.#inflight) return this.#inflight;
		const epoch = this.#epoch;
		this.#lastFetch = Date.now();
		// Fresh from when it was asked: a change that comes in while the
		// answer is on its way marks it stale again.
		this.#fresh = true;
		const run = this.#fetch()
			.then((items) => {
				if (epoch !== this.#epoch) return this.#items;
				this.#items = items;
				this.loaded = true;
				return items;
			})
			.catch((e) => {
				if (epoch === this.#epoch) this.#fresh = false;
				throw e;
			})
			.finally(() => {
				if (this.#inflight === run) this.#inflight = null;
				// Changed while it was being read: read it again.
				if (epoch === this.#epoch && !this.#fresh && this.#watched) {
					this.refresh().catch(() => {});
				}
			});
		this.#inflight = run;
		return run;
	}

	/** Puts a list a page has just read or changed in place of the cached one. */
	set(items: T[]) {
		this.#items = items;
		this.loaded = true;
		this.#fresh = true;
	}

	/**
	 * Topics changed. `own` is for a change this tab made that the list
	 * should show at once, whichever kind of topic it is.
	 */
	changed(topics: ReadonlySet<string>, own = false) {
		// The connection was down, or a backup was restored: anything goes.
		const all = topics.has(EVERYTHING) || topics.has('backups');
		const hard = all || this.#hard.some((t) => topics.has(t));
		const soft = !hard && this.#soft.some((t) => topics.has(t));
		if (!hard && !soft) return;
		this.#fresh = false;
		if (!this.#watched) return;
		if (hard || own) {
			this.refresh().catch(() => {});
		} else if (!this.#softTimer) {
			const wait = Math.max(0, this.#lastFetch + SOFT_EVERY_MS - Date.now());
			this.#softTimer = setTimeout(() => {
				this.#softTimer = null;
				if (!this.#fresh && this.#watched) this.refresh().catch(() => {});
			}, wait);
		}
	}

	/** Forgets the list: the account signed out. */
	reset() {
		this.#epoch += 1;
		this.#items = [];
		this.loaded = false;
		this.#fresh = false;
		this.#inflight = null;
		this.#lastFetch = 0;
		if (this.#softTimer) clearTimeout(this.#softTimer);
		this.#softTimer = null;
	}
}

/**
 * The shared lists. A spool or filament saved with a new brand or material
 * adds to those lists, and a move or a print changes how full a location is,
 * so those are their soft topics. `users` covers sharing and roles.
 */
export const lookups = {
	locations: new Lookup<Location>(
		() => api.locations(),
		['locations', 'users'],
		['spools', 'prints']
	),
	materials: new Lookup<Material>(() => api.materials(), ['materials'], ['spools', 'filaments']),
	brands: new Lookup<Brand>(() => api.brands(), ['brands'], ['spools', 'filaments', 'equipment']),
	/** Only the brands you have a spool of, for the dashboard's brand filter. */
	brandsInUse: new Lookup<Brand>(
		() => api.brandsInUse(),
		['brands', 'spools', 'filaments', 'locations', 'users']
	),
	customFields: new Lookup<CustomField>(() => api.customFields(), ['custom-fields'])
};

const all: Lookup<unknown>[] = Object.values(lookups);

const TOPICS = [
	'locations',
	'users',
	'spools',
	'prints',
	'materials',
	'filaments',
	'brands',
	'equipment',
	'custom-fields',
	'backups'
];

let stop: (() => void) | null = null;

// Taking weight off a spool is most of what a tab saves, and adds no brand,
// material or place: it counts like someone else's change, not one to show
// at once.
const WEIGHT = /^\/spools\/[^/]+\/weight\b/;

/** Starts hearing changes, once the first list is asked for. */
function listen() {
	if (stop) return;
	const others = onLiveChange(TOPICS, (changed) => {
		for (const l of all) l.changed(changed);
	});
	// What this tab saves doesn't come back as a live update (the server
	// leaves the sender out), so the API client says so. Saves in a row
	// (a batch) are heard together.
	let mine = new Set<string>();
	let minor = new Set<string>();
	let timer: ReturnType<typeof setTimeout> | null = null;
	handleSaved((topic, path) => {
		(WEIGHT.test(path) ? minor : mine).add(topic);
		timer ??= setTimeout(() => {
			timer = null;
			const [now, later] = [mine, minor];
			mine = new Set();
			minor = new Set();
			for (const l of all) {
				if (now.size) l.changed(now, true);
				if (later.size) l.changed(later);
			}
		}, 50);
	});
	stop = () => {
		others();
		handleSaved(() => {});
		if (timer) clearTimeout(timer);
	};
}

/** Forgets every list and stops listening: the account signed out. */
export function resetLookups() {
	stop?.();
	stop = null;
	for (const l of all) l.reset();
}
