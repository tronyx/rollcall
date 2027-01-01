// The prints page's list and what its cards do to it. The page creates one
// and hands it to the cards, so the prints, the spools for the pickers, the
// one busy key and the error and success lines are shared, and each card
// keeps only its own open forms.
import { api, ApiError } from '#lib/api/client.ts';
import type {
	LibraryModel,
	Order,
	Print,
	PrintFailureReason,
	PrintOrder,
	PrintSlot,
	Project,
	Spool
} from '#lib/api/types.ts';
import { grams } from '#lib/util/format.ts';
import { OPEN_STATUSES } from '#lib/util/orders.ts';
import { gcodeSummary, spoolChoices, spoolLabel } from '#lib/util/prints.ts';

// Prints come a page at a time, newest first; the rest load as the end of
// the list comes near, so a long history opens as fast as a short one.
const PAGE = 50;
/** The most the server gives in one answer. */
const MOST = 500;
const NO_SPOOLS: Spool[] = [];
/** In the printer filter, the prints with no printer: logged by hand or from a file. */
export const NO_PRINTER = 'none';

/**
 * The printer filter as the server takes it: the picked printer ids, and
 * whether the prints on no printer are wanted too.
 */
export function printerQuery(printers: string): { printer_id?: string; no_printer?: boolean } {
	const picked = printers
		.split(',')
		.map((v) => v.trim())
		.filter(Boolean);
	const ids = picked.filter((v) => v !== NO_PRINTER);
	return {
		printer_id: ids.length ? ids.join(',') : undefined,
		no_printer: picked.includes(NO_PRINTER) || undefined
	};
}

/** A print that was printed and still has a filament without a spool. */
export const waiting = (p: Print) =>
	!p.awaiting_print && p.slots.some((s) => s.status === 'pending');

/** Names one filament of one print, for what is picked or typed for it. */
export const slotKey = (p: Print, s: PrintSlot) => `${p.id}:${s.slot}`;

const spoolIds = (p: Print | undefined) =>
	p ? p.slots.map((s) => s.spool_id).filter((id) => id !== null) : [];

export class PrintsView {
	prints = $state<Print[]>([]);
	/** Where the next page starts; null once everything is loaded. */
	next = $state<string | null>(null);
	/** How many prints match in all, loaded or not. */
	total = $state<number | null>(null);
	loadingMore = $state(false);
	moreError = $state<string | null>(null);
	loading = $state(true);
	error = $state<string | null>(null);
	/** What the last change did, in words. */
	notice = $state<string | null>(null);
	/** Only the prints that still need a spool. */
	onlyPending = $state(false);
	/** Only this project's prints; '' for every project. */
	projectId = $state('');
	/** Only the prints of these printers, comma-separated, with `NO_PRINTER` for none; '' for every printer. */
	printers = $state('');
	/** How many prints still need a spool picked, loaded or not. */
	pendingCount = $state(0);

	spools = $state<Spool[]>([]);
	/** Whether the spools for the pickers have arrived. */
	spoolsLoaded = $state(false);
	projects = $state<Project[]>([]);
	/** Models from the library, to say which one a print was. */
	models = $state<LibraryModel[]>([]);
	/** Orders still being made, to count a print toward; none with Orders off. */
	openOrders = $state<Order[]>([]);

	/** Prints opened or folded by hand, by id; the rest follow needsYou. */
	opened = $state<Record<string, boolean>>({});

	/** What is being saved: a print's id, a slot's key, or 'project'. */
	busy = $state<string | null>(null);

	// Per slot: the spool picked, whether to remember the preset, and the
	// grams typed for a slot a printer reported without them.
	picked = $state<Record<string, string>>({});
	remember = $state<Record<string, boolean>>({});
	typed = $state<Record<string, number | null>>({});

	readonly project = $derived(this.projects.find((x) => x.id === this.projectId) ?? null);
	// A print whose last spool was just picked leaves "Needs a spool" at once.
	readonly shown = $derived(this.onlyPending ? this.prints.filter(waiting) : this.prints);
	// The spools each waiting slot may take from, likeliest first. Ranked
	// once for a slot, however often the page asks.
	readonly #choices = $derived.by(() => {
		const out = new Map<string, Spool[]>();
		for (const p of this.shown) {
			if (p.awaiting_print) continue;
			for (const s of p.slots) {
				if (s.status === 'pending') out.set(slotKey(p, s), spoolChoices(s, this.spools));
			}
		}
		return out;
	});

	// Counts the loads from the top: an answer that a newer load has
	// replaced is dropped.
	#loads = 0;

	constructor(start: { onlyPending: boolean; projectId: string; printers?: string }) {
		this.onlyPending = start.onlyPending;
		this.projectId = start.projectId;
		this.printers = start.printers ?? '';
	}

	/** The project and printers asked for, as the server takes them. */
	#filter() {
		return { project_id: this.projectId || undefined, ...printerQuery(this.printers) };
	}

	/**
	 * Loads the prints from the top: one page, or as many as `atLeast` when
	 * what is on the page is only being brought up to date.
	 */
	async loadPrints(atLeast = PAGE) {
		const mine = ++this.#loads;
		const filter = this.#filter();
		const onlyPending = this.onlyPending;
		try {
			const [p, needing] = await Promise.all([
				api.printsPage({
					...filter,
					pending: onlyPending,
					limit: Math.min(MOST, Math.max(PAGE, atLeast))
				}),
				// The count on the "Needs a spool" tab; the list is worth showing without it.
				onlyPending
					? null
					: api.printsPage({ ...filter, pending: true, limit: 1 }).catch(() => null)
			]);
			if (mine !== this.#loads) return;
			this.prints = p.items;
			this.next = p.next;
			this.total = p.total;
			this.pendingCount = onlyPending
				? (p.total ?? p.items.length)
				: (needing?.total ?? this.pendingCount);
			this.moreError = null;
			this.error = null;
		} catch (e) {
			if (mine === this.#loads) {
				this.error = e instanceof ApiError ? e.message : 'Could not load prints.';
			}
		} finally {
			if (mine === this.#loads) this.loading = false;
		}
	}

	/** The next page, added below what is shown. */
	async more() {
		if (!this.next || this.loadingMore) return;
		const mine = this.#loads;
		this.loadingMore = true;
		this.moreError = null;
		try {
			const p = await api.printsPage({
				...this.#filter(),
				pending: this.onlyPending,
				limit: PAGE,
				cursor: this.next
			});
			if (mine !== this.#loads) return;
			const have = new Set(this.prints.map((x) => x.id));
			this.prints = [...this.prints, ...p.items.filter((x) => !have.has(x.id))];
			this.next = p.next;
			this.total = p.total ?? this.total;
		} catch (e) {
			if (mine === this.#loads) {
				this.moreError = e instanceof ApiError ? e.message : 'Could not load more prints.';
			}
		} finally {
			this.loadingMore = false;
		}
	}

	refreshPending() {
		const mine = this.#loads;
		api
			.printsPage({ ...this.#filter(), pending: true, limit: 1 })
			.then((p) => {
				if (mine === this.#loads && p.total !== null) this.pendingCount = p.total;
			})
			.catch(() => {});
	}

	async loadSpools() {
		try {
			this.spools = await api.spools();
			this.spoolsLoaded = true;
		} catch {
			// The pickers keep what they had.
		}
	}

	/**
	 * What the prints are shown with: the spools for the pickers, the
	 * projects and the models. The prints don't wait for them.
	 */
	loadRest() {
		this.loadSpools();
		api
			.projects()
			.then((r) => (this.projects = r))
			.catch(() => {});
		api
			.models({ sort: 'name' })
			.then((r) => (this.models = r))
			.catch(() => {});
		this.loadOrders();
	}

	/** The orders a print can count toward: the open ones. */
	loadOrders() {
		api
			.orders({ status: OPEN_STATUSES.join(',') })
			.then((r) => (this.openOrders = r))
			.catch(() => (this.openOrders = []));
	}

	/** A print waiting to be marked printed, or for a spool to be picked. */
	needsYou(p: Print): boolean {
		return (
			p.awaiting_print ||
			waiting(p) ||
			// The second spool ran out too, and its part isn't split yet.
			p.slots.some((s) => s.ran_out_again_at != null)
		);
	}

	/** Whether a print's card is open: folded to one line unless it needs you. */
	isOpen(p: Print): boolean {
		return this.opened[p.id] ?? this.needsYou(p);
	}

	toggle(p: Print) {
		this.opened = { ...this.opened, [p.id]: !this.isOpen(p) };
	}

	/** Opens, or folds, every print shown. */
	openAll(open: boolean) {
		const next = { ...this.opened };
		for (const p of this.shown) next[p.id] = open;
		this.opened = next;
	}

	/** Whether every print shown is open. */
	get allOpen(): boolean {
		return this.shown.length > 0 && this.shown.every((p) => this.isOpen(p));
	}

	/** The order item a print counts toward, open or done; the first when it counts toward more. */
	orderOf(p: Print): PrintOrder | null {
		return p.orders?.[0] ?? null;
	}

	/**
	 * Counts the print toward an order's item (one piece; the order page
	 * changes how many), or stops counting it with '' for no order.
	 */
	async forOrder(p: Print, choice: string) {
		const was = this.orderOf(p);
		const [orderId, itemId] = choice.split(':');
		this.busy = p.id;
		this.error = null;
		try {
			if (was) {
				if (choice === `${was.order_id}:${was.item_id}`) return;
				this.#putOrder(await api.unlinkOrderPrint(was.order_id, was.item_id, p.id));
				this.#setOrders(
					p.id,
					(p.orders ?? []).filter((l) => l.order_id !== was.order_id || l.item_id !== was.item_id)
				);
			}
			if (orderId && itemId) {
				const o = await api.linkOrderPrint(orderId, itemId, p.id, 1);
				this.#putOrder(o);
				const item = o.items.find((i) => i.id === itemId);
				const link: PrintOrder = {
					order_id: o.id,
					number: o.number,
					status: o.status,
					item_id: itemId,
					description: item?.description ?? ''
				};
				const now = this.prints.find((x) => x.id === p.id)?.orders ?? [];
				this.#setOrders(p.id, [link, ...now]);
			}
		} catch (e) {
			this.error = e instanceof ApiError ? e.message : 'Could not change the order.';
		} finally {
			this.busy = null;
		}
	}

	#putOrder(o: Order) {
		this.openOrders = this.openOrders.map((x) => (x.id === o.id ? o : x));
	}

	#setOrders(id: string, orders: PrintOrder[]) {
		this.prints = this.prints.map((x) => (x.id === id ? { ...x, orders } : x));
	}

	/** Brings the page up to date, keeping as many prints loaded. */
	load() {
		this.loadRest();
		return this.loadPrints(this.prints.length);
	}

	/** Another project, other printers, or the other tab: the list starts over. */
	show(change: { projectId?: string; printers?: string; onlyPending?: boolean }) {
		if (change.projectId !== undefined) this.projectId = change.projectId;
		if (change.printers !== undefined) this.printers = change.printers;
		if (change.onlyPending !== undefined) this.onlyPending = change.onlyPending;
		this.loading = true;
		this.loadPrints();
	}

	/**
	 * Reads these spools again, after a print took from them or gave back.
	 * A few are read one by one; the whole list only when many changed.
	 */
	async refreshSpools(ids: Iterable<string>) {
		const want = [...new Set(ids)];
		if (!want.length) return;
		if (!this.spoolsLoaded || want.length > 8) return this.loadSpools();
		const fresh = (await Promise.all(want.map((id) => api.spool(id).catch(() => null)))).filter(
			(s) => s !== null
		);
		const byId = new Map(fresh.map((s) => [s.id, s]));
		const have = new Set(this.spools.map((s) => s.id));
		this.spools = [
			...this.spools.map((s) => byId.get(s.id) ?? s),
			// One that was used up and has filament again.
			...fresh.filter((s) => !have.has(s.id))
		];
	}

	choicesFor(p: Print, s: PrintSlot): Spool[] {
		return this.#choices.get(slotKey(p, s)) ?? NO_SPOOLS;
	}

	/**
	 * A slot's grams: from the slicer, else what was typed for it, else the
	 * printer's estimate, which shows in the field until you change it.
	 */
	gramsOf(p: Print, s: PrintSlot): number | null {
		if (s.grams != null) return s.grams;
		const k = slotKey(p, s);
		const g = k in this.typed ? this.typed[k] : (s.estimated_grams ?? null);
		return g != null && g > 0 ? g : null;
	}

	/** The spool a waiting slot takes from: the one picked, else the likeliest. */
	spoolFor(p: Print, s: PrintSlot): string | undefined {
		return this.picked[slotKey(p, s)] ?? this.choicesFor(p, s)[0]?.id;
	}

	/**
	 * The pending slots that have a spool to take from. One whose spool may
	 * have run out partway isn't taken from one spool along with the others.
	 */
	ready(p: Print): PrintSlot[] {
		return p.slots.filter(
			(s) =>
				s.status === 'pending' &&
				s.ran_out_at == null &&
				this.gramsOf(p, s) != null &&
				this.spoolFor(p, s)
		);
	}

	/** The spool a waiting slot would take from, when it holds less than the slot used. */
	short(p: Print, s: PrintSlot): Spool | null {
		const g = this.gramsOf(p, s);
		const id = this.spoolFor(p, s);
		const spool = this.choicesFor(p, s).find((x) => x.id === id);
		return spool && g != null && g > spool.remaining_weight_g ? spool : null;
	}

	#replace(updated: Print) {
		this.prints = this.prints.map((p) => (p.id === updated.id ? updated : p));
	}

	/**
	 * Does one change to a print. `fn` answers the print as it is now, and
	 * calls `touch` for any other print whose spools it changed. Answers
	 * whether it worked; a failure shows as the page's error.
	 */
	async act(k: string, fn: (touch: (p: Print) => void) => Promise<Print | void>): Promise<boolean> {
		this.busy = k;
		this.error = null;
		let ok = true;
		const touched = new Set<string>();
		const touch = (p: Print | undefined) => {
			for (const id of spoolIds(p)) touched.add(id);
		};
		try {
			const result = await fn(touch);
			if (result) {
				touch(this.prints.find((p) => p.id === result.id));
				touch(result);
				this.#replace(result);
			}
			// Weights changed: read those spools again for the pickers.
			await this.refreshSpools(touched);
		} catch (e) {
			ok = false;
			this.error = e instanceof ApiError ? e.message : 'That didn’t work.';
			// Part of it may have happened.
			if (this.spoolsLoaded) this.loadSpools();
		} finally {
			this.busy = null;
		}
		this.refreshPending();
		return ok;
	}

	/** Sets a print's project, outcome, why it failed or its time, keeping the project totals current. */
	setPrint(
		p: Print,
		change: {
			project_id?: string | null;
			failed?: boolean;
			failure_reason?: PrintFailureReason | null;
			failure_note?: string | null;
			duration_s?: number | null;
			pieces?: number | null;
		}
	): Promise<boolean> {
		return this.act(p.id, async () => {
			const updated = await api.updatePrint(p.id, {
				project_id: change.project_id !== undefined ? change.project_id : p.project_id,
				outcome: change.failed !== undefined ? (change.failed ? 'failed' : 'success') : p.outcome,
				...('failure_reason' in change ? { failure_reason: change.failure_reason } : {}),
				...('failure_note' in change ? { failure_note: change.failure_note } : {}),
				...('duration_s' in change ? { duration_s: change.duration_s } : {}),
				...('pieces' in change ? { pieces: change.pieces } : {})
			});
			this.projects = await api.projects();
			return updated;
		});
	}

	/** Makes a project and puts the print in it. Answers whether the project was made. */
	async addProject(p: Print, name: string): Promise<boolean> {
		this.busy = p.id;
		this.error = null;
		let created: Project | undefined;
		try {
			created = await api.createProject({ name });
			this.projects = [created, ...this.projects];
		} catch (e) {
			this.error = e instanceof ApiError ? e.message : 'Could not add the project.';
		} finally {
			this.busy = null;
		}
		if (created) await this.setPrint(p, { project_id: created.id });
		return created !== undefined;
	}

	/** Takes one filament of a print from the spool shown for it. */
	log(p: Print, s: PrintSlot) {
		const k = slotKey(p, s);
		const spoolId = this.spoolFor(p, s);
		const g = this.gramsOf(p, s);
		if (!spoolId || g == null) return;
		const spool = this.spools.find((x) => x.id === spoolId);
		this.notice = null;
		this.act(k, async () => {
			const updated = await api.assignPrintSlot(p.id, s.slot, {
				spool_id: spoolId,
				remember: this.remember[k] ?? true,
				...(s.grams == null ? { grams: g } : {})
			});
			// With "Needs a spool" showing, the print may drop out of the list.
			if (spool) this.notice = `Took ${grams(g)} from ${spoolLabel(spool)} for ${p.name}.`;
			return updated;
		});
	}

	/** Takes every waiting filament of a print from the spool shown for it. */
	takeAll(p: Print) {
		const slots = this.ready(p);
		this.notice = null;
		this.act(p.id, async () => {
			let updated: Print | undefined;
			for (const s of slots) {
				updated = await api.assignPrintSlot(p.id, s.slot, {
					spool_id: this.spoolFor(p, s)!,
					remember: this.remember[slotKey(p, s)] ?? true,
					...(s.grams == null ? { grams: this.gramsOf(p, s)! } : {})
				});
			}
			const total = slots.reduce((g, s) => g + (this.gramsOf(p, s) ?? 0), 0);
			this.notice = `Took ${grams(total)} for ${p.name}.`;
			return updated;
		});
	}

	/** Logs the same print once more, from the same spools. */
	printAgain(p: Print) {
		this.notice = null;
		this.act(p.id, async (touch) => {
			const again = await api.printAgain(p.id);
			touch(again);
			this.prints = [again, ...this.prints];
			if (this.total !== null) this.total += 1;
			const taken = again.slots
				.filter((s) => s.status === 'logged')
				.reduce((g, s) => g + (s.grams ?? 0), 0);
			this.notice = taken
				? `Logged ${p.name} again and took ${grams(taken)}.`
				: `Logged ${p.name} again. Pick the spools below.`;
		});
	}

	markPrinted(p: Print) {
		this.notice = null;
		this.act(p.id, async () => {
			const done = await api.markPrinted(p.id);
			const taken = done.slots.filter((s) => s.status === 'logged').length;
			this.notice =
				taken === done.slots.length
					? `Took ${p.name}'s filament off your spools.`
					: `Logged ${p.name}. Pick the spool for what's left below.`;
			return done;
		});
	}

	async remove(p: Print) {
		await this.act(p.id, async (touch) => {
			await api.deletePrint(p.id);
			touch(p);
			this.prints = this.prints.filter((x) => x.id !== p.id);
			if (this.total !== null) this.total -= 1;
		});
	}

	/** Adds prints from G-code files, sending only the lines Rollcall reads. */
	async upload(files: File[]) {
		this.error = null;
		this.notice = null;
		const added: string[] = [];
		const took: string[] = [];
		for (const f of files) {
			try {
				const p = await api.logPrint(f.name, gcodeSummary(await f.text()));
				if (this.prints.some((x) => x.id === p.id)) this.#replace(p);
				else {
					this.prints = [p, ...this.prints];
					if (this.total !== null) this.total += 1;
				}
				added.push(p.name);
				took.push(...spoolIds(p));
			} catch (err) {
				this.error = `${f.name}: ${err instanceof ApiError ? err.message : 'could not read it'}`;
			}
		}
		if (added.length) {
			this.notice = `Added ${added.join(', ')}.`;
			this.refreshPending();
			await this.refreshSpools(took);
		}
	}

	/** A print logged by hand goes to the top, and the spools it took from are read again. */
	async loggedByHand(p: Print) {
		if (this.total !== null && !this.prints.some((x) => x.id === p.id)) this.total += 1;
		this.prints = [p, ...this.prints.filter((x) => x.id !== p.id)];
		const taken = p.slots.reduce((g, s) => g + (s.grams ?? 0), 0);
		this.notice = `Logged ${p.name} and took ${grams(taken)}.`;
		await this.refreshSpools(spoolIds(p));
	}
}
