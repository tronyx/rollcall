<script lang="ts">
	import NoticeIcon, { NOTICE_TINT } from '#lib/components/NoticeIcon.svelte';
	import Notice from '#lib/components/Notice.svelte';
	import { resolve } from '$app/paths';
	import { replaceState } from '$app/navigation';
	import { page } from '$app/state';
	import { api, ApiError, latestOnly, SUPERSEDED } from '#lib/api/client.ts';
	import type {
		Brand,
		CustomField,
		InventoryStats,
		Location,
		Material,
		Reorder,
		Spool,
		BatchChange,
		SpoolFilter,
		SpoolQuery,
		SpoolStatus,
		SpoolSummary
	} from '#lib/api/types.ts';
	import { inTreeOrder, locationLabel, roomFor, roomNote } from '#lib/util/locations.ts';
	import LogPrintDialog from '#lib/components/LogPrintDialog.svelte';
	import MoveDialog from '#lib/components/MoveDialog.svelte';
	import RefillDialog from '#lib/components/RefillDialog.svelte';
	import { canWrite, session } from '#lib/state/session.svelte.ts';
	import AddSpoolModal from '#lib/components/AddSpoolModal.svelte';
	import OrderImportModal from '#lib/components/OrderImportModal.svelte';
	import FilterBar from '#lib/components/FilterBar.svelte';
	import NfcScanButton from '#lib/components/NfcScanButton.svelte';
	import CameraScanButton from '#lib/components/CameraScanButton.svelte';
	import ColorSwatch from '#lib/components/ColorSwatch.svelte';
	import SpoolCard from '#lib/components/SpoolCard.svelte';
	import SpoolRow from '#lib/components/SpoolRow.svelte';
	import StatTiles from '#lib/components/StatTiles.svelte';
	import ListSkeleton from '#lib/components/ListSkeleton.svelte';
	import { onLiveChange } from '#lib/state/live.ts';
	import { typing } from '#lib/util/shortcuts.ts';
	import { onMount, untrack } from 'svelte';
	import { SvelteSet } from 'svelte/reactivity';
	import {
		filtering,
		fromParams,
		toParams,
		type ColorFamily,
		type SpoolSort
	} from '#lib/util/spoolList.ts';

	// The spools loaded so far: the server filters and sorts, and gives them a
	// page at a time, so a large inventory opens as fast as a small one.
	const PAGE = 60;
	/** The most the server gives in one answer. */
	const MOST = 5000;
	let spools = $state<Spool[]>([]);
	/** Where the next page starts; null once everything is loaded. */
	let next = $state<string | null>(null);
	/** How many spools match in all, loaded or not. */
	let total = $state<number | null>(null);
	/** Counts over every matching spool, for the chips and notices. */
	let summary = $state<SpoolSummary | null>(null);
	let loadingMore = $state(false);
	let moreError = $state<string | null>(null);
	let stats = $state<InventoryStats | null>(null);
	let brands = $state<Brand[]>([]);
	let materials = $state<Material[]>([]);
	let locations = $state<Location[]>([]);
	let customFields = $state<CustomField[]>([]);
	// Filters and sort live in the address, so coming Back from a spool keeps them.
	const initial = fromParams(page.url.searchParams);
	let filter = $state<SpoolFilter>(initial.filter);
	let sort = $state<SpoolSort>(initial.sort);
	let hue = $state<ColorFamily | ''>(initial.hue);
	// Cards or rows: a per-browser preference, so it isn't in the address.
	const VIEW_KEY = 'rollcall.compact';
	let compact = $state(readCompact());
	function readCompact(): boolean {
		try {
			return localStorage.getItem(VIEW_KEY) === '1';
		} catch {
			return false;
		}
	}
	$effect(() => {
		try {
			localStorage.setItem(VIEW_KEY, compact ? '1' : '0');
		} catch {
			// Private windows may refuse; the view still works for this visit.
		}
	});
	const hues = $derived((summary?.hues ?? []) as ColorFamily[]);
	// Only the spools due for drying, from the banner.
	let dryOnly = $state(false);
	const dueForDrying = $derived(summary?.needs_drying ?? 0);
	// Whose spools show: all you can see, only yours, or only the ones other
	// people shared with you. Kept for the visit, like the drying filter.
	let whose = $state<'' | 'mine' | 'shared'>('');
	const mineCount = $derived(summary?.mine ?? 0);
	const sharedCount = $derived(summary?.shared ?? 0);
	$effect(() => {
		// Nothing shared (any more): the filter has nothing to tell apart.
		if (summary && sharedCount === 0 && whose !== '') whose = '';
	});
	// The server has already filtered and sorted them.
	const shown = $derived(spools);
	// Yours first, then each person's who shared some with you, so it is
	// plain whose a spool is. One group needs no heading. The server sends
	// them in this order, so a group is whole before the next one starts.
	const groups = $derived.by(() => {
		const byOwner = new Map<string, Spool[]>();
		for (const s of shown) {
			const key = s.owner_username ?? '';
			const list = byOwner.get(key);
			if (list) list.push(s);
			else byOwner.set(key, [s]);
		}
		const out: { key: string; title: string; spools: Spool[] }[] = [];
		const mine = byOwner.get('');
		if (mine) out.push({ key: '', title: 'Your spools', spools: mine });
		// The other owners in the order the server sent them (by name), so
		// a page that arrives later never lands above one already shown.
		for (const [o, theirs] of byOwner) {
			if (o !== '') out.push({ key: o, title: `Shared with you by ${o}`, spools: theirs });
		}
		return out;
	});
	const narrowed = $derived(filtering(filter) || !!hue || dryOnly || whose !== '');
	let loading = $state(true);
	let error = $state<string | null>(null);
	// Whether the list has loaded at least once: a failed load is not an empty
	// inventory, so the first-run invitation waits for a real answer.
	let loaded = $state(false);
	let retrying = $state(false);
	let addOpen = $state(false);
	let orderOpen = $state(false);
	let pendingPrints = $state(0);
	let reorders = $state<Reorder[]>([]);

	const LIVE_TOPICS = [
		'spools',
		'filaments',
		'locations',
		'brands',
		'materials',
		'settings',
		'custom-fields',
		'prints',
		'photos',
		'users'
	];

	// Only the newest search counts: a slower answer to what was typed
	// before must not replace the answer to what is typed now, and the
	// request it belonged to is dropped.
	const newestSpools = latestOnly();
	// Counts the loads from the top, so a "more" page that was asked for
	// before one of them is not added to the list that replaced its own.
	let loads = 0;

	/** The filters and sort as the server takes them. */
	function listQuery(): SpoolQuery {
		return {
			...($state.snapshot(filter) as SpoolFilter),
			sort: sort === 'default' ? undefined : sort,
			hue: hue || undefined,
			needs_drying: dryOnly,
			owner: whose || undefined
		};
	}

	/**
	 * Loads the list from the top: one page, or as many spools as `atLeast`
	 * when what is on the page is only being brought up to date.
	 */
	async function loadSpools(q: SpoolQuery, atLeast = PAGE) {
		const limit = Math.min(MOST, Math.max(PAGE, atLeast));
		try {
			const r = await newestSpools((signal) =>
				Promise.all([
					api.spoolsPage({ ...q, limit }, { signal }),
					// The list is worth showing without its counts.
					api.spoolSummary(q, { signal }).catch(() => null)
				])
			);
			// A newer load is on its way and finishes the job.
			if (r === SUPERSEDED) return;
			loads += 1;
			spools = r[0].items;
			next = r[0].next;
			total = r[0].total;
			if (r[1]) summary = r[1];
			moreError = null;
			error = null;
			loaded = true;
		} catch (e) {
			// What was last loaded stays on the page.
			error = e instanceof ApiError ? e.message : 'Could not load spools.';
		}
		loading = false;
	}

	/** The next page, added below what is shown. */
	async function loadMore() {
		if (!next || loadingMore) return;
		const mine = loads;
		loadingMore = true;
		moreError = null;
		try {
			const p = await api.spoolsPage({ ...listQuery(), limit: PAGE, cursor: next });
			if (mine !== loads) return;
			const have = new Set(spools.map((s) => s.id));
			spools = [...spools, ...p.items.filter((s) => !have.has(s.id))];
			next = p.next;
			total = p.total ?? total;
		} catch (e) {
			if (mine === loads) {
				moreError = e instanceof ApiError ? e.message : 'Could not load more spools.';
			}
		} finally {
			loadingMore = false;
		}
	}

	/** Loads the next page when the end of the list comes near the screen. */
	function nearEnd(node: HTMLElement) {
		if (typeof IntersectionObserver === 'undefined') return;
		const io = new IntersectionObserver(
			(entries) => {
				if (entries.some((e) => e.isIntersecting) && !moreError) loadMore();
			},
			{ rootMargin: '600px' }
		);
		io.observe(node);
		return { destroy: () => io.disconnect() };
	}

	/** Brings what is on the page up to date, keeping as many spools loaded. */
	function reloadShown() {
		return loadSpools(listQuery(), spools.length);
	}

	async function retry() {
		retrying = true;
		try {
			await reloadShown();
		} finally {
			retrying = false;
		}
		if (!error) {
			refreshStats();
			loadLookups().catch(() => {});
		}
	}

	async function refreshStats() {
		stats = await api.stats().catch(() => stats);
	}

	async function loadLookups() {
		[brands, materials, locations, customFields] = await Promise.all([
			api.brands(),
			api.materials(),
			api.locations(),
			api.customFields()
		]);
	}

	function loadReorders() {
		api
			.reorders()
			.then((r) => (reorders = r))
			.catch(() => {});
	}

	function loadPendingPrints() {
		// One print is enough to ask for: the count of them all comes with it.
		api
			.printsPage({ pending: true, limit: 1 })
			.then((p) => (pendingPrints = p.total ?? p.items.length))
			.catch(() => {});
	}

	onMount(() => {
		loadLookups().catch(() => {});
		refreshStats();
		loadPendingPrints();
		loadReorders();
		// Someone else changed something: show it.
		return onLiveChange(LIVE_TOPICS, () => {
			reloadShown();
			refreshStats();
			loadLookups().catch(() => {});
			loadPendingPrints();
			loadReorders();
		});
	});

	// Reload when filters change, debounced so typing in search doesn't spam
	// the API. The first load has nothing to wait for.
	let asked = false;
	$effect(() => {
		const snapshot = $state.snapshot(filter) as SpoolFilter;
		const query = toParams(snapshot, sort, hue);
		// Sort, color, drying and whose are the server's work too.
		const q = listQuery();
		const t = setTimeout(
			() => {
				loadSpools(q);
				untrack(() => {
					if (query !== page.url.search) replaceState(resolve('/') + query, page.state);
				});
			},
			asked ? 200 : 0
		);
		asked = true;
		return () => clearTimeout(t);
	});

	// Picking spools for one change to all of them.
	let selecting = $state(false);
	// A set, so that picking one spool among thousands asks only that card
	// whether it is picked.
	const picked = new SvelteSet<string>();
	let batchBusy = $state(false);
	let batchNote = $state<string | null>(null);
	let confirmDelete = $state(false);
	const pickedSpools = $derived(spools.filter((s) => picked.has(s.id)));
	const STATUSES: { value: SpoolStatus; label: string }[] = [
		{ value: 'sealed', label: 'Sealed' },
		{ value: 'active', label: 'Open' },
		{ value: 'drying', label: 'Drying' },
		{ value: 'empty', label: 'Empty' },
		{ value: 'archived', label: 'Archived' }
	];

	function toggleSelecting() {
		selecting = !selecting;
		picked.clear();
		confirmDelete = false;
		batchNote = null;
	}

	function pick(id: string) {
		if (!picked.delete(id)) picked.add(id);
		confirmDelete = false;
	}

	// Drop what's no longer shown, such as after a filter change.
	$effect(() => {
		const ids = new Set(shown.map((s) => s.id));
		untrack(() => {
			for (const p of [...picked]) if (!ids.has(p)) picked.delete(p);
		});
	});

	async function applyBatch(change: BatchChange, done: string) {
		if (!picked.size) return;
		batchBusy = true;
		batchNote = null;
		try {
			const n = picked.size;
			const r = await api.batchSpools({ ...change, ids: [...picked] });
			const names = (id: string) => {
				const s = spools.find((x) => x.id === id);
				return s ? `${s.color_name} (${s.brand_name})` : 'A spool';
			};
			batchNote =
				`${done} ${r.changed === 1 ? '1 spool' : `${r.changed} spools`}` +
				(r.changed < n && !r.failed.length ? ' (the rest already were)' : '') +
				'.' +
				r.failed.map((f) => ` ${names(f.id)}: ${f.error}`).join('');
			picked.clear();
			for (const f of r.failed) picked.add(f.id);
			confirmDelete = false;
			await reloadShown();
			refreshStats();
		} catch (e) {
			batchNote = e instanceof ApiError ? e.message : 'Could not change the spools.';
		} finally {
			batchBusy = false;
		}
	}

	// "Buy again" for a used-up spool, from its card or the reorder list.
	let refillFor = $state<Spool | null>(null);
	let refillOpen = $state(false);
	let reorderBusy = $state<string | null>(null);
	function buyAgain(s: Spool) {
		refillFor = s;
		refillOpen = true;
	}

	/** From the reorder list: the newest spool of the filament is what's bought again. */
	async function buyAgainFilament(r: Reorder) {
		reorderBusy = r.filament_id;
		error = null;
		try {
			const all = await api.spools({ include_empty: true, filament_id: r.filament_id });
			const of = all
				.filter((s) => s.access === 'owner')
				.sort((a, b) => b.created_at.localeCompare(a.created_at));
			if (of.length) buyAgain(of[0]);
			else error = `There's no spool of ${r.name} left to copy. Add it with "Add spool".`;
		} catch (e) {
			error = e instanceof ApiError ? e.message : 'Could not load that filament.';
		} finally {
			reorderBusy = null;
		}
	}

	// A print of several filaments, opened from a card.
	let severalFor = $state<string | null>(null);
	let severalOpen = $state(false);

	// A batch move into a location that is full: asked about first.
	let moveAsk = $state<{ to: Location; adding: number } | null>(null);
	let swapSpool = $state<Spool | null>(null);
	let swapTo = $state<Location | null>(null);
	let swapOpen = $state(false);

	function batchMove(v: string) {
		const to = v === 'none' ? null : v;
		const l = to ? (locations.find((x) => x.id === to) ?? null) : null;
		moveAsk = null;
		if (l) {
			const coming = pickedSpools.filter((s) => s.location_id !== l.id);
			const adding = coming.reduce((n, s) => n + Math.max(1, s.spools_left), 0);
			const room = roomFor(l, adding);
			// One spool into a taken slot: swap it, or move the other out.
			if (room === 'slot_taken' && coming.length === 1) {
				swapSpool = coming[0];
				swapTo = l;
				swapOpen = true;
				return;
			}
			if (room !== 'room') {
				moveAsk = { to: l, adding };
				return;
			}
		}
		applyBatch(
			{ action: 'move', location_id: to },
			l ? `Moved to ${l.name}:` : 'Took out of their location:'
		);
	}

	/** The counts beside the list, after a change that may have moved them. */
	function refreshSummary() {
		const mine = loads;
		api
			.spoolSummary(listQuery())
			.then((s) => {
				if (mine === loads) summary = s;
			})
			.catch(() => {});
	}

	function onChanged(updated: Spool) {
		spools = spools.map((s) => (s.id === updated.id ? updated : s));
		refreshStats();
		refreshSummary();
	}

	function onMerged(merged: Spool) {
		spools = spools.map((s) => (s.id === merged.id ? merged : s));
		refreshStats();
		refreshSummary();
	}

	function onCreated(created: Spool) {
		spools = [created, ...spools.filter((s) => s.id !== created.id)];
		if (total !== null) total += 1;
		refreshStats();
		refreshSummary();
		loadLookups().catch(() => {});
		loadReorders();
	}

	/** Something changed several spools at once: show them as they are now. */
	function reloadAll() {
		reloadShown();
		refreshStats();
		loadLookups().catch(() => {});
		loadReorders();
	}

	// A viewer who owns nothing isn't told the spools are theirs.
	const heading = $derived(
		loaded && sharedCount > 0 && mineCount === 0 && !filtering(filter)
			? 'Spools shared with you'
			: 'Your spools'
	);
</script>

<svelte:window
	onkeydown={(e) => {
		if (typing(e) || addOpen || orderOpen || refillOpen || severalOpen || swapOpen) return;
		if (e.key === 'n') {
			if (!canWrite()) return;
			e.preventDefault();
			addOpen = true;
		} else if (e.key === 'v') compact = !compact;
		else if (e.key === 'Escape' && selecting) toggleSelecting();
	}}
/>

<!-- Every page names itself; without this the tab kept the last page's name. -->
<svelte:head>
	<title>Rollcall</title>
</svelte:head>

<div class="mb-4 flex items-center justify-between gap-2">
	<h1 class="text-xl font-bold tracking-tight">{heading}</h1>
	<div class="flex items-center gap-2">
		<CameraScanButton
			class="flex items-center rounded-lg px-3 py-2 text-sm font-semibold text-slate-700 ring-1 ring-slate-300 hover:bg-slate-50 dark:text-slate-200 dark:ring-slate-700 dark:hover:bg-slate-800"
		/>
		<NfcScanButton
			onLocation={(id) => (filter = { ...filter, location_id: id })}
			class="flex items-center rounded-lg px-3 py-2 text-sm font-semibold text-slate-700 ring-1 ring-slate-300 hover:bg-slate-50 dark:text-slate-200 dark:ring-slate-700 dark:hover:bg-slate-800"
		/>
		<button
			type="button"
			data-write
			onclick={() => (addOpen = true)}
			class="hidden rounded-lg bg-orange-700 px-4 py-2 text-sm font-semibold whitespace-nowrap text-white shadow-sm hover:bg-orange-800 sm:block"
		>
			+ Add spool
		</button>
	</div>
</div>

<div class="space-y-4">
	{#if pendingPrints}
		<Notice kind="warning" href={resolve('/prints') + '?pending'}>
			{pendingPrints === 1 ? '1 print needs' : `${pendingPrints} prints need`} a spool picked. Pick it
			→
		</Notice>
	{/if}
	{#if reorders.length}
		<details class="rounded-lg px-3 py-2 text-sm {NOTICE_TINT}">
			<summary class="cursor-pointer font-medium">
				<NoticeIcon kind="warning" class="mr-1 inline-block align-[-4px]" />
				{reorders.length === 1
					? 'Time to reorder 1 filament'
					: `Time to reorder ${reorders.length} filaments`}: fewer spools left than you keep
			</summary>
			<ul class="mt-2 space-y-1">
				{#each reorders as r (r.filament_id)}
					<li class="flex items-center gap-2">
						<ColorSwatch hex={r.color_hex} size="xs" />
						{#if r.spool_id}
							<a href={resolve('/spools/[id]', { id: r.spool_id })} class="hover:underline">
								{r.name}
							</a>
						{:else}
							<span>{r.name}</span>
						{/if}
						<span class="text-orange-800/80 dark:text-orange-200/80">
							{r.spools_left} of {r.reorder_below} left
						</span>
						<button
							type="button"
							data-write
							class="tap-pad ml-auto shrink-0 font-semibold underline-offset-2 hover:underline disabled:opacity-50"
							disabled={reorderBusy !== null}
							onclick={() => buyAgainFilament(r)}
						>
							{reorderBusy === r.filament_id ? 'Opening…' : 'Buy again'}
						</button>
					</li>
				{/each}
			</ul>
		</details>
	{/if}
	{#if dueForDrying || dryOnly}
		<Notice kind="info" pressed={dryOnly} onclick={() => (dryOnly = !dryOnly)}>
			{dryOnly
				? 'Showing only spools due for drying. Show all →'
				: `${dueForDrying === 1 ? '1 open spool is' : `${dueForDrying} open spools are`} due for drying. Show ${dueForDrying === 1 ? 'it' : 'them'} →`}
		</Notice>
	{/if}
	<StatTiles
		{stats}
		lowStockActive={!!filter.low_stock}
		onLowStock={() => (filter.low_stock = !filter.low_stock)}
	/>
	{#if loading || spools.length || narrowed || filter.include_empty || (stats?.spools_in_stock ?? 0) + (stats?.spools_empty ?? 0) > 0}
		<FilterBar
			bind:filter
			bind:sort
			bind:hue
			bind:compact
			{hues}
			count={loading || (error && !shown.length) ? null : (total ?? shown.length)}
			{brands}
			{materials}
			{locations}
			fields={customFields}
		>
			{#snippet actions()}
				{#if sharedCount > 0}
					<!-- Whose spools: yours, or the ones other people share with you. -->
					<div class="flex gap-1" role="group" aria-label="Whose spools">
						{#each [{ v: '', label: 'All' }, { v: 'mine', label: `Yours ${mineCount}` }, { v: 'shared', label: `Shared with you ${sharedCount}` }] as const as o (o.v)}
							<button
								type="button"
								aria-pressed={whose === o.v}
								onclick={() => (whose = o.v)}
								class="rounded-lg px-3 py-1 text-xs font-medium whitespace-nowrap ring-1 ring-slate-300 dark:ring-slate-700 {whose ===
								o.v
									? 'bg-slate-900 text-white dark:bg-slate-100 dark:text-slate-900'
									: 'text-slate-700 dark:text-slate-200'}"
							>
								{o.label}
							</button>
						{/each}
					</div>
				{/if}
				{#if spools.length}
					<button
						type="button"
						data-write
						onclick={toggleSelecting}
						aria-pressed={selecting}
						class="rounded-lg px-3 py-1 text-xs font-medium ring-1 ring-slate-300 dark:ring-slate-700 {selecting
							? 'bg-slate-900 text-white dark:bg-slate-100 dark:text-slate-900'
							: 'text-slate-700 dark:text-slate-200'}"
					>
						{selecting ? 'Done selecting' : 'Select'}
					</button>
				{/if}
			{/snippet}
		</FilterBar>
	{/if}

	{#if error}
		<Notice kind="error">
			<div class="flex flex-wrap items-center justify-between gap-x-4 gap-y-2">
				<p>
					{error}
					{loaded && spools.length
						? 'Showing what was loaded last.'
						: "Your spools aren't shown until it loads."}
				</p>
				<button
					type="button"
					onclick={retry}
					disabled={retrying}
					class="rounded-lg bg-white px-3 py-1.5 text-sm font-semibold text-slate-900 ring-1 ring-orange-300 hover:bg-orange-100 disabled:opacity-50 dark:bg-slate-900 dark:text-slate-100 dark:ring-orange-800 dark:hover:bg-slate-800"
				>
					{retrying ? 'Trying…' : 'Retry'}
				</button>
			</div>
		</Notice>
	{/if}

	{#if loading}
		<ListSkeleton label="Loading spools…" />
	{:else if error && !shown.length}
		<!-- Nothing to show, and no telling yet whether there are spools. -->
	{:else if shown.length === 0}
		<div
			class="rounded-2xl border-2 border-dashed border-slate-300 px-4 py-12 text-center dark:border-slate-700"
		>
			{#if narrowed}
				<p class="font-medium">No spools match.</p>
				<p class="mt-1 text-sm text-slate-500 dark:text-slate-400">
					Try fewer filters, or Clear filters above.
				</p>
			{:else if !canWrite()}
				<p class="font-medium">Nothing is shared with you yet</p>
				<p class="mx-auto mt-1 max-w-md text-sm text-slate-500 dark:text-slate-400">
					Your account is view only. Ask the person whose spools you want to see to share their
					locations with you, under Settings › Locations.
				</p>
			{:else}
				<p class="font-medium">No spools yet</p>
				<p class="mx-auto mt-1 max-w-md text-sm text-slate-500 dark:text-slate-400">
					Add your first one: search the community catalog by brand and color, paste a product link,
					or type it in.
				</p>
				<button
					type="button"
					onclick={() => (addOpen = true)}
					class="mt-4 rounded-lg bg-orange-700 px-4 py-2 text-sm font-semibold text-white shadow-sm hover:bg-orange-800"
				>
					+ Add spool
				</button>
			{/if}
		</div>
	{:else}
		<!-- On a phone the Add button floats over the bottom corner: the room
		     below (with the layout's own) lets the last card's buttons clear it. -->
		<div class="space-y-4 pb-[calc(1.5rem+env(safe-area-inset-bottom))] sm:pb-0">
			{#each groups as g (g.key)}
				<section aria-label={g.title}>
					{#if groups.length > 1 || g.key}
						<h2
							class="mb-2 flex items-baseline gap-2 text-sm font-semibold text-slate-700 dark:text-slate-200"
						>
							{g.title}
							{#if !next}
								<!-- Only once they are all loaded is this how many there are. -->
								<span class="font-normal text-slate-500 tabular-nums dark:text-slate-400">
									{g.spools.length}
								</span>
							{/if}
						</h2>
					{/if}
					{#if compact}
						<div
							class="overflow-hidden rounded-2xl bg-white shadow-sm ring-1 ring-slate-200 dark:bg-slate-900 dark:ring-slate-800"
						>
							<!-- Column names, lined up with SpoolRow's columns. Each row already says
							     what its values are, so a screen reader skips these. -->
							<div
								class="flex items-center gap-3 border-b border-slate-200 px-3 py-1.5 text-xs font-medium text-slate-600 dark:border-slate-800 dark:text-slate-400"
								aria-hidden="true"
							>
								{#if selecting}<span class="w-5 shrink-0"></span>{/if}
								<span class="w-6 shrink-0"></span>
								<span class="min-w-0 flex-1">Spool</span>
								<span class="hidden w-20 shrink-0 sm:block">Status</span>
								<span class="hidden w-16 shrink-0 text-right md:block">Length</span>
								<span class="w-24 shrink-0 text-right">Left</span>
							</div>
							<ul class="divide-y divide-slate-100 dark:divide-slate-800">
								{#each g.spools as spool (spool.id)}
									<SpoolRow {spool} {selecting} selected={picked.has(spool.id)} onSelect={pick} />
								{/each}
							</ul>
						</div>
					{:else}
						<div class="grid grid-cols-1 gap-3 sm:grid-cols-2 lg:grid-cols-3">
							{#each g.spools as spool (spool.id)}
								<SpoolCard
									{spool}
									{onChanged}
									{selecting}
									selected={picked.has(spool.id)}
									onSelect={pick}
									onBuyAgain={buyAgain}
									onLogSeveral={(s) => {
										severalFor = s.id;
										severalOpen = true;
									}}
								/>
							{/each}
						</div>
					{/if}
				</section>
			{/each}
			{#if next}
				<!-- More to load: it comes by itself near the end of the list, and
				     the button is there for when it doesn't. -->
				<div class="flex flex-col items-center gap-2 py-2 text-sm" aria-live="polite">
					{#if moreError}
						<Notice kind="error">{moreError}</Notice>
					{/if}
					<p class="text-slate-600 dark:text-slate-400">
						Showing {shown.length.toLocaleString()}{total !== null
							? ` of ${total.toLocaleString()}`
							: ''} spools
					</p>
					<button
						type="button"
						onclick={loadMore}
						disabled={loadingMore}
						class="rounded-lg px-4 py-2 font-semibold text-slate-700 ring-1 ring-slate-300 hover:bg-slate-50 disabled:opacity-50 dark:text-slate-200 dark:ring-slate-700 dark:hover:bg-slate-800"
					>
						{loadingMore ? 'Loading…' : 'Load more'}
					</button>
					{#key shown.length}
						<div use:nearEnd aria-hidden="true"></div>
					{/key}
				</div>
			{/if}
		</div>
	{/if}
</div>

{#if selecting}
	<!-- What to do with the spools picked, kept in reach at the bottom. -->
	<div
		class="fixed inset-x-0 bottom-0 z-30 border-t border-slate-200 bg-white/95 px-4 pt-3 pb-[max(0.75rem,env(safe-area-inset-bottom))] shadow-lg backdrop-blur dark:border-slate-800 dark:bg-slate-900/95"
		role="region"
		aria-label="Change the selected spools"
	>
		<div class="mx-auto flex max-w-6xl flex-col gap-2">
			<div class="flex flex-wrap items-center gap-x-3 gap-y-1 text-sm">
				<span class="font-semibold" role="status">
					{picked.size === 1 ? '1 selected' : `${picked.size} selected`}
				</span>
				<button
					type="button"
					class="font-medium text-orange-700 hover:underline dark:text-orange-400"
					onclick={() => {
						for (const s of shown) picked.add(s.id);
					}}
				>
					{next ? `Select the ${shown.length} shown` : `Select all ${shown.length}`}
				</button>
				{#if picked.size}
					<button
						type="button"
						class="font-medium text-orange-700 hover:underline dark:text-orange-400"
						onclick={() => picked.clear()}
					>
						Select none
					</button>
				{/if}
				<button
					type="button"
					class="ml-auto font-medium text-slate-600 hover:underline dark:text-slate-300"
					onclick={toggleSelecting}
				>
					Done
				</button>
			</div>
			{#if batchNote}
				<p class="text-sm text-slate-700 dark:text-slate-200" role="alert">{batchNote}</p>
			{/if}
			{#if moveAsk}
				<!-- More than the location says it holds: a word first, then as you say. -->
				<Notice kind="warning">
					<p class="mb-2">
						{moveAsk.to.name} holds {moveAsk.to.capacity} and has {moveAsk.to.spools_here}: {moveAsk.adding ===
						1
							? 'this one makes'
							: `these ${moveAsk.adding} make`}
						{moveAsk.to.spools_here + moveAsk.adding}.
					</p>
					<div class="flex flex-wrap gap-2">
						<button
							type="button"
							disabled={batchBusy}
							class="rounded-lg bg-orange-700 px-3 py-1.5 font-semibold text-white disabled:opacity-50"
							onclick={() => {
								const to = moveAsk!.to;
								moveAsk = null;
								applyBatch({ action: 'move', location_id: to.id }, `Moved to ${to.name}:`);
							}}
						>
							Move anyway
						</button>
						<button
							type="button"
							class="rounded-lg px-3 py-1.5 font-semibold ring-1 ring-slate-300 dark:ring-slate-700"
							onclick={() => (moveAsk = null)}
						>
							Cancel
						</button>
					</div>
				</Notice>
			{/if}
			<div class="flex flex-wrap items-center gap-2">
				<select
					aria-label="Move the selected spools to"
					disabled={!picked.size || batchBusy}
					class="rounded-lg border-0 bg-white px-2 py-1.5 text-sm ring-1 ring-slate-300 disabled:opacity-50 dark:bg-slate-800 dark:ring-slate-700"
					onchange={(e) => {
						const v = e.currentTarget.value;
						e.currentTarget.value = '';
						if (v) batchMove(v);
					}}
				>
					<option value="">Move to…</option>
					{#each inTreeOrder(locations.filter((l) => l.access !== 'view')) as { location: l } (l.id)}
						<option value={l.id}>{locationLabel(l, locations)}{roomNote(l)}</option>
					{/each}
					<option value="none">No location</option>
				</select>
				<select
					aria-label="Set the status of the selected spools"
					disabled={!picked.size || batchBusy}
					class="rounded-lg border-0 bg-white px-2 py-1.5 text-sm ring-1 ring-slate-300 disabled:opacity-50 dark:bg-slate-800 dark:ring-slate-700"
					onchange={(e) => {
						const v = e.currentTarget.value as SpoolStatus | '';
						e.currentTarget.value = '';
						if (!v) return;
						const label = STATUSES.find((x) => x.value === v)?.label ?? v;
						applyBatch({ action: 'status', status: v }, `Set to ${label.toLowerCase()}:`);
					}}
				>
					<option value="">Status…</option>
					{#each STATUSES as st (st.value)}<option value={st.value}>{st.label}</option>{/each}
				</select>
				<button
					type="button"
					disabled={!picked.size || batchBusy}
					onclick={() =>
						applyBatch(
							{ action: 'favorite', favorite: !pickedSpools.every((s) => s.favorite) },
							pickedSpools.every((s) => s.favorite) ? 'Took the star off' : 'Starred'
						)}
					class="rounded-lg px-3 py-1.5 text-sm font-semibold ring-1 ring-slate-300 disabled:opacity-50 dark:ring-slate-700"
				>
					{picked.size && pickedSpools.every((s) => s.favorite) ? 'Unstar' : 'Star'}
				</button>
				{#if confirmDelete}
					<span class="text-sm">
						Delete {picked.size === 1 ? 'this spool' : `these ${picked.size} spools`} for good?
					</span>
					<button
						type="button"
						disabled={batchBusy}
						onclick={() => applyBatch({ action: 'delete' }, 'Deleted')}
						class="rounded-lg bg-red-700 px-3 py-1.5 text-sm font-semibold text-white disabled:opacity-50"
					>
						Delete
					</button>
					<button
						type="button"
						onclick={() => (confirmDelete = false)}
						class="rounded-lg px-3 py-1.5 text-sm font-semibold ring-1 ring-slate-300 dark:ring-slate-700"
					>
						Keep them
					</button>
				{:else}
					<button
						type="button"
						disabled={!picked.size || batchBusy}
						onclick={() => (confirmDelete = true)}
						class="rounded-lg px-3 py-1.5 text-sm font-semibold text-red-700 ring-1 ring-red-300 disabled:opacity-50 dark:text-red-400 dark:ring-red-900"
					>
						Delete…
					</button>
				{/if}
			</div>
		</div>
	</div>
	<!-- Room so the bar doesn't cover the last spools. -->
	<div class="h-40" aria-hidden="true"></div>
{/if}

<!-- Thumb-reachable add button on phones, above the cards and their stars but
     under menus, dialogs and toasts. The list leaves room below the last card. -->
<button
	type="button"
	data-write
	onclick={() => (addOpen = true)}
	class="fixed right-4 bottom-[max(1rem,env(safe-area-inset-bottom))] z-30 rounded-full bg-orange-700 px-5 py-3.5 font-semibold text-white shadow-lg hover:bg-orange-800 sm:hidden"
	class:hidden={selecting}
	aria-label="Add spool"
>
	+ Add spool
</button>

<AddSpoolModal
	bind:open={addOpen}
	{materials}
	{locations}
	{onCreated}
	{onMerged}
	onImportOrder={() => (orderOpen = true)}
	onBuyAgain={buyAgain}
/>
<OrderImportModal bind:open={orderOpen} {materials} {locations} {onCreated} />
<RefillDialog bind:open={refillOpen} spool={refillFor} {onCreated} onMerged={reloadAll} />
<LogPrintDialog bind:open={severalOpen} spoolId={severalFor} onLogged={reloadAll} />
<MoveDialog
	bind:open={swapOpen}
	spool={swapSpool}
	to={swapTo}
	{locations}
	onMoved={() => {
		batchNote = swapTo ? `Moved to ${swapTo.name}.` : null;
		picked.clear();
		reloadAll();
	}}
/>
