// What the spool page shows and the changes every part of it can make. The
// page creates one and hands it to its sections, so the spool, its busy flag
// and the one error line are shared, and each section keeps only its own
// form state.
import { goto } from '$app/navigation';
import { resolve } from '$app/paths';
import { SvelteSet } from 'svelte/reactivity';
import { api, ApiError, latestOnly, SUPERSEDED } from '#lib/api/client.ts';
import type {
	Filament,
	Location,
	Material,
	Spool,
	WeightAdjustment,
	WeightEvent
} from '#lib/api/types.ts';
import { canEdit, ownsAndWrites } from '#lib/state/session.svelte.ts';
import { spoolUpdate } from '#lib/util/spoolUpdate.ts';

/** The most weight changes the history asks for. */
export const HISTORY_LIMIT = 500;

export class SpoolView {
	spool = $state<Spool | null>(null);
	filament = $state<Filament | null>(null);
	events = $state<WeightEvent[]>([]);
	detailsLoaded = $state(false);
	locations = $state<Location[]>([]);
	materials = $state<Material[]>([]);
	/** How many spools share the filament, anyone's that you can see. */
	sharedCount = $state<number | null>(null);
	/** Spools of this filament still in stock, yours only, for the reorder alert. */
	inStock = $state<number | null>(null);
	duplicates = $state<Spool[]>([]);
	/** Your other entries of this filament, such as the sealed spools one was taken out of. */
	siblings = $state<Spool[]>([]);
	/** All your spools, for colors that go with this one. */
	allSpools = $state<Spool[]>([]);
	loadError = $state<string | null>(null);
	/** No spool at this address: deleted, or a link that was never one. */
	notFound = $state(false);

	/** A change is being saved: every button waits. */
	busy = $state(false);
	/** Why the last change didn't save, shown under the weight buttons. */
	actionError = $state<string | null>(null);
	/** Which edit form is open; one at a time. */
	editing = $state<'spool' | 'filament' | null>(null);

	// Both are false for a view-only account, whatever was shared with it.
	readonly canEdit = $derived(canEdit(this.spool));
	readonly isOwner = $derived(ownsAndWrites(this.spool));

	// Open forms and dialogs, by the name their section gave them.
	#holds = new SvelteSet<string>();

	/** A section says its form or dialog is open (or closed again). */
	hold(name: string, on: boolean) {
		if (on) this.#holds.add(name);
		else this.#holds.delete(name);
	}

	/** Whether one of the named forms or dialogs is open. */
	holds(...names: string[]): boolean {
		return names.some((n) => this.#holds.has(n));
	}

	/** Something is open or being saved: a reload would pull it from under the user. */
	get occupied(): boolean {
		return this.busy || this.editing !== null || this.#holds.size > 0;
	}

	/** Another spool's page: nothing of the last one's forms carries over. */
	leave() {
		this.editing = null;
		this.actionError = null;
		this.#holds.clear();
	}

	// Only the newest load counts: moving from one spool to the next while
	// the first is still loading must not show the first one's details under
	// the second, and a slow answer must not undo a newer one.
	#newestLoad = latestOnly();

	/** `quiet` keeps what's shown until the new data is in, for live updates. */
	async load(spoolId: string, quiet = false) {
		this.loadError = null;
		this.notFound = false;
		if (!quiet) this.detailsLoaded = false;
		try {
			const r = await this.#newestLoad(async (signal) => {
				const s = await api.spool(spoolId, { signal });
				if (signal.aborted) return null;
				this.spool = s;
				const [f, ev, locs, mats, all, dups] = await Promise.all([
					api.filament(s.filament_id, { signal }),
					api.weightEvents(spoolId, HISTORY_LIMIT, { signal }),
					api.locations(),
					api.materials(),
					api.spools({ include_empty: true }, { signal }),
					api.spoolDuplicates(spoolId).catch(() => [])
				]);
				return { s, f, ev, locs, mats, all, dups };
			});
			if (r === SUPERSEDED || r === null) return;
			const { s, f, ev, locs, mats, all, dups } = r;
			this.duplicates = dups;
			this.allSpools = all;
			this.filament = f;
			this.events = ev;
			this.locations = locs;
			this.materials = mats;
			this.sharedCount = all
				.filter((x) => x.filament_id === s.filament_id)
				.reduce((n, x) => n + x.spool_count, 0);
			const mine = all.filter(
				(x) =>
					x.filament_id === s.filament_id &&
					x.access === 'owner' &&
					x.status !== 'empty' &&
					x.status !== 'archived'
			);
			this.siblings = mine.filter((x) => x.id !== s.id);
			this.inStock = mine.reduce((n, x) => n + x.spools_left, 0);
			this.detailsLoaded = true;
		} catch (e) {
			// 404: it's gone. 400: the address isn't a spool's at all.
			if (e instanceof ApiError && (e.status === 404 || e.status === 400)) {
				this.notFound = true;
				this.spool = null;
			} else this.loadError = e instanceof ApiError ? e.message : 'Could not load this spool.';
		}
	}

	/** Loads the shown spool again without blanking the page. */
	reload() {
		if (this.spool) return this.load(this.spool.id, true);
	}

	/**
	 * Changes the weight. A change that would use the spool up when the caller
	 * said not to (`allow_empty: false`) isn't an error: `wouldEmpty` gets the
	 * server's words, to ask with.
	 */
	async adjust(body: WeightAdjustment, wouldEmpty?: (message: string) => void): Promise<boolean> {
		const spool = this.spool;
		if (!spool) return false;
		this.busy = true;
		this.actionError = null;
		try {
			const res = await api.adjustWeight(spool.id, body);
			this.spool = res.spool;
			this.events = [res.event, ...this.events];
			return true;
		} catch (e) {
			// It holds less than this page knew (it changed somewhere else).
			if (
				wouldEmpty &&
				e instanceof ApiError &&
				e.code === 'would_empty' &&
				body.allow_empty === false
			) {
				wouldEmpty(e.message);
			} else this.actionError = e instanceof ApiError ? e.message : 'Something went wrong.';
			return false;
		} finally {
			this.busy = false;
		}
	}

	/** Saves a few fields of the spool straight away, without the edit form. */
	async quickSave(changes: Parameters<typeof spoolUpdate>[1]): Promise<boolean> {
		const spool = this.spool;
		if (!spool) return false;
		return this.run('Could not save the change.', async () => {
			await this.landed(await api.updateSpool(spool.id, spoolUpdate(spool, changes)));
		});
	}

	/** Runs one change with the page busy; a failure shows as the page's error. */
	async run(failed: string, change: () => Promise<void>): Promise<boolean> {
		this.busy = true;
		this.actionError = null;
		try {
			await change();
			return true;
		} catch (e) {
			this.actionError = e instanceof ApiError ? e.message : failed;
			return false;
		} finally {
			this.busy = false;
		}
	}

	/**
	 * Shows a saved spool. Opening one spool of a sealed entry of several
	 * takes it out into its own entry, so the page moves to that one.
	 */
	async landed(s: Spool) {
		if (this.spool && s.id !== this.spool.id) {
			this.editing = null;
			await goto(resolve('/spools/[id]', { id: s.id }) + '?split=1');
		} else {
			this.spool = s;
		}
	}
}
