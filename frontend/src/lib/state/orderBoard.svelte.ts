// The Orders page's list: one tab of the orders a page at a time, sorted
// and searched by the server, and the counts its tabs and tiles show.
import { api, ApiError } from '#lib/api/client.ts';
import type { Order, OrderBoard, OrderFilter } from '#lib/api/types.ts';
import { localToday } from '#lib/util/format.ts';

const PAGE = 50;
/** The most the server gives in one answer. */
const MOST = 500;

/** Which orders are asked for: the tab, sort, search and customer. */
export type BoardChoice = Pick<OrderFilter, 'view' | 'sort' | 'q' | 'customer_id'>;

export class OrderList {
	/** The orders loaded so far; null until the first answer. */
	orders = $state<Order[] | null>(null);
	board = $state<OrderBoard | null>(null);
	/** Where the next page starts; null once everything is loaded. */
	next = $state<string | null>(null);
	/** How many orders match in all, loaded or not. */
	total = $state<number | null>(null);
	loading = $state(false);
	loadingMore = $state(false);
	error = $state<string | null>(null);
	moreError = $state<string | null>(null);

	#choice: BoardChoice = {};
	// Counts the loads from the top: an answer that a newer load has
	// replaced is dropped.
	#loads = 0;

	/** Loads a choice of orders from the top. */
	show(choice: BoardChoice) {
		this.#choice = choice;
		return this.#load(PAGE);
	}

	/** Brings the list up to date, keeping as many orders loaded. */
	refresh() {
		return this.#load(this.orders?.length ?? 0);
	}

	async #load(atLeast: number) {
		const mine = ++this.#loads;
		const choice = this.#choice;
		this.loading = true;
		try {
			const [page, board] = await Promise.all([
				api.ordersPage({ ...choice, limit: Math.min(MOST, Math.max(PAGE, atLeast)) }),
				api.orderBoard({ customer_id: choice.customer_id, today: localToday() })
			]);
			if (mine !== this.#loads) return;
			this.orders = page.items;
			this.next = page.next;
			this.total = page.total;
			this.board = board;
			this.error = null;
			this.moreError = null;
		} catch (e) {
			if (mine === this.#loads)
				this.error = e instanceof ApiError ? e.message : 'Could not load the orders.';
		} finally {
			if (mine === this.#loads) this.loading = false;
		}
	}

	/** The next page, added below what is shown. */
	async more() {
		if (!this.next || this.loadingMore || this.loading) return;
		const mine = this.#loads;
		this.loadingMore = true;
		this.moreError = null;
		try {
			const page = await api.ordersPage({ ...this.#choice, limit: PAGE, cursor: this.next });
			if (mine !== this.#loads) return;
			const had = this.orders ?? [];
			const have = new Set(had.map((o) => o.id));
			this.orders = [...had, ...page.items.filter((o) => !have.has(o.id))];
			this.next = page.next;
			this.total = page.total ?? this.total;
		} catch (e) {
			if (mine === this.#loads)
				this.moreError = e instanceof ApiError ? e.message : 'Could not load more orders.';
		} finally {
			this.loadingMore = false;
		}
	}
}
