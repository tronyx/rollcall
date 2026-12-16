// The dashboard's list of spools, loaded a page at a time. The server filters
// and sorts, so a large inventory opens as fast as a small one; this keeps
// what has been loaded, where the next page starts, and the counts beside it.
import { api, ApiError, latestOnly, SUPERSEDED } from '#lib/api/client.ts';
import type { Spool, SpoolQuery, SpoolSummary } from '#lib/api/types.ts';

/** Spools in one page. */
export const PAGE = 60;
/** The most the server gives in one answer. */
export const MOST = 5000;

export class SpoolList {
	spools = $state<Spool[]>([]);
	/** Where the next page starts; null once everything is loaded. */
	next = $state<string | null>(null);
	/** How many spools match in all, loaded or not. */
	total = $state<number | null>(null);
	/** Counts over every matching spool, for the chips and notices. */
	summary = $state<SpoolSummary | null>(null);
	/** True until the first load has answered, one way or the other. */
	loading = $state(true);
	/** Whether the list has loaded at least once: a failed load is not an empty inventory. */
	loaded = $state(false);
	error = $state<string | null>(null);
	loadingMore = $state(false);
	moreError = $state<string | null>(null);

	// Only the newest search counts: a slower answer to what was typed
	// before must not replace the answer to what is typed now, and the
	// request it belonged to is dropped.
	#newest = latestOnly();
	// Counts the loads from the top, so a "more" page that was asked for
	// before one of them is not added to the list that replaced its own.
	#loads = 0;
	// Spools added since the list was last loaded: the load that brings
	// them in keeps room for all of them, so none that was shown drops off.
	#added = 0;
	#query: () => SpoolQuery;

	/** `query` gives the filters and sort as the server takes them, as they are now. */
	constructor(query: () => SpoolQuery) {
		this.#query = query;
	}

	/**
	 * Loads the list from the top: one page, or as many spools as `atLeast`
	 * when what is on the page is only being brought up to date.
	 */
	async load(q: SpoolQuery = this.#query(), atLeast = PAGE) {
		const limit = Math.min(MOST, Math.max(PAGE, atLeast));
		try {
			const r = await this.#newest((signal) =>
				Promise.all([
					api.spoolsPage({ ...q, limit }, { signal }),
					// The list is worth showing without its counts.
					api.spoolSummary(q, { signal }).catch(() => null)
				])
			);
			// A newer load is on its way and finishes the job.
			if (r === SUPERSEDED) return;
			this.#loads += 1;
			this.#added = 0;
			this.spools = r[0].items;
			this.next = r[0].next;
			this.total = r[0].total;
			if (r[1]) this.summary = r[1];
			this.moreError = null;
			this.error = null;
			this.loaded = true;
		} catch (e) {
			// What was last loaded stays on the page.
			this.error = e instanceof ApiError ? e.message : 'Could not load spools.';
		}
		this.loading = false;
	}

	/** Brings what is on the page up to date, keeping as many spools loaded. */
	reload() {
		return this.load(this.#query(), this.spools.length);
	}

	/** The next page, added below what is shown. */
	async more() {
		if (!this.next || this.loadingMore) return;
		const mine = this.#loads;
		this.loadingMore = true;
		this.moreError = null;
		try {
			const p = await api.spoolsPage({ ...this.#query(), limit: PAGE, cursor: this.next });
			if (mine !== this.#loads) return;
			const have = new Set(this.spools.map((s) => s.id));
			this.spools = [...this.spools, ...p.items.filter((s) => !have.has(s.id))];
			this.next = p.next;
			this.total = p.total ?? this.total;
		} catch (e) {
			if (mine === this.#loads) {
				this.moreError = e instanceof ApiError ? e.message : 'Could not load more spools.';
			}
		} finally {
			this.loadingMore = false;
		}
	}

	/** The counts beside the list, after a change that may have moved them. */
	refreshSummary() {
		const mine = this.#loads;
		api
			.spoolSummary(this.#query())
			.then((s) => {
				if (mine === this.#loads) this.summary = s;
			})
			.catch(() => {});
	}

	/** Shows a spool as it is after a change, where it stands in the list. */
	replace(spool: Spool) {
		this.spools = this.spools.map((s) => (s.id === spool.id ? spool : s));
		this.refreshSummary();
	}

	/**
	 * Brings in a spool just added, where the sort and filters put it: the
	 * server decides, so it may land anywhere in the list, or outside it.
	 */
	add() {
		this.#added += 1;
		return this.load(this.#query(), this.spools.length + this.#added);
	}
}
