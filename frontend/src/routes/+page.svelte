<script lang="ts">
	import { resolve } from '$app/paths';
	import { replaceState } from '$app/navigation';
	import { page } from '$app/state';
	import { api, ApiError } from '#lib/api/client.ts';
	import type {
		Brand,
		CustomField,
		InventoryStats,
		Location,
		Material,
		Reorder,
		Spool,
		SpoolFilter
	} from '#lib/api/types.ts';
	import AddSpoolModal from '#lib/components/AddSpoolModal.svelte';
	import FilterBar from '#lib/components/FilterBar.svelte';
	import NfcScanButton from '#lib/components/NfcScanButton.svelte';
	import SpoolCard from '#lib/components/SpoolCard.svelte';
	import SpoolRow from '#lib/components/SpoolRow.svelte';
	import StatTiles from '#lib/components/StatTiles.svelte';
	import { onLiveChange } from '#lib/state/live.ts';
	import { typing } from '#lib/util/shortcuts.ts';
	import { onMount, untrack } from 'svelte';
	import {
		colorFamily,
		filtering,
		fromParams,
		sortSpools,
		toParams,
		type ColorFamily,
		type SpoolSort
	} from '#lib/util/spoolList.ts';

	let spools = $state<Spool[]>([]);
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
	const hues = $derived([
		...new Set(spools.map((s) => colorFamily(s.color_hex)).filter((h) => h !== null))
	]);
	// Only the spools due for drying, from the banner.
	let dryOnly = $state(false);
	const dueForDrying = $derived(spools.filter((s) => s.needs_drying).length);
	const shown = $derived(
		sortSpools(
			spools.filter(
				(s) => (!hue || colorFamily(s.color_hex) === hue) && (!dryOnly || s.needs_drying)
			),
			sort
		)
	);
	const narrowed = $derived(filtering(filter) || !!hue || dryOnly);
	let loading = $state(true);
	let error = $state<string | null>(null);
	let addOpen = $state(false);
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

	async function loadSpools(f: SpoolFilter) {
		try {
			spools = await api.spools(f);
			error = null;
		} catch (e) {
			error = e instanceof ApiError ? e.message : 'Could not load spools.';
		} finally {
			loading = false;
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
		api
			.prints({ pending: true })
			.then((p) => (pendingPrints = p.length))
			.catch(() => {});
	}

	onMount(() => {
		loadLookups().catch(() => {});
		refreshStats();
		loadPendingPrints();
		loadReorders();
		// Someone else changed something: show it.
		return onLiveChange(LIVE_TOPICS, () => {
			loadSpools($state.snapshot(filter) as SpoolFilter);
			refreshStats();
			loadLookups().catch(() => {});
			loadPendingPrints();
			loadReorders();
		});
	});

	// Reload when filters change, debounced so typing in search doesn't spam the API.
	$effect(() => {
		const snapshot = $state.snapshot(filter) as SpoolFilter;
		const query = toParams(snapshot, sort, hue);
		const t = setTimeout(() => {
			loadSpools(snapshot);
			untrack(() => {
				if (query !== page.url.search) replaceState(resolve('/') + query, page.state);
			});
		}, 200);
		return () => clearTimeout(t);
	});

	function onChanged(updated: Spool) {
		spools = spools.map((s) => (s.id === updated.id ? updated : s));
		refreshStats();
	}

	function onMerged(merged: Spool) {
		spools = spools.map((s) => (s.id === merged.id ? merged : s));
		refreshStats();
	}

	function onCreated(created: Spool) {
		spools = [created, ...spools];
		refreshStats();
		loadLookups().catch(() => {});
	}
</script>

<svelte:window
	onkeydown={(e) => {
		if (typing(e) || addOpen) return;
		if (e.key === 'n') {
			e.preventDefault();
			addOpen = true;
		} else if (e.key === 'v') compact = !compact;
	}}
/>

<!-- Every page names itself; without this the tab kept the last page's name. -->
<svelte:head>
	<title>Rollcall</title>
</svelte:head>

<div class="mb-4 flex items-center justify-between gap-2">
	<h1 class="text-xl font-bold tracking-tight">Your spools</h1>
	<div class="flex items-center gap-2">
		<NfcScanButton
			class="flex items-center rounded-lg px-3 py-2 text-sm font-semibold text-slate-700 ring-1 ring-slate-300 hover:bg-slate-50 dark:text-slate-200 dark:ring-slate-700 dark:hover:bg-slate-800"
		/>
		<button
			type="button"
			onclick={() => (addOpen = true)}
			class="hidden rounded-lg bg-orange-700 px-4 py-2 text-sm font-semibold whitespace-nowrap text-white shadow-sm hover:bg-orange-800 sm:block"
		>
			+ Add spool
		</button>
	</div>
</div>

<div class="space-y-4">
	{#if pendingPrints}
		<a
			href={resolve('/prints') + '?pending'}
			class="block rounded-lg bg-amber-50 px-3 py-2 text-sm font-medium text-amber-900 ring-1 ring-amber-200 hover:bg-amber-100 dark:bg-amber-950 dark:text-amber-100 dark:ring-amber-900"
		>
			🧾 {pendingPrints === 1 ? '1 print needs' : `${pendingPrints} prints need`} a spool picked. Pick
			it →
		</a>
	{/if}
	{#if reorders.length}
		<details
			class="rounded-lg bg-amber-50 px-3 py-2 text-sm text-amber-900 ring-1 ring-amber-200 dark:bg-amber-950 dark:text-amber-100 dark:ring-amber-900"
		>
			<summary class="cursor-pointer font-medium">
				{reorders.length === 1
					? 'Time to reorder 1 filament'
					: `Time to reorder ${reorders.length} filaments`}: fewer spools left than you keep
			</summary>
			<ul class="mt-2 space-y-1">
				{#each reorders as r (r.filament_id)}
					<li class="flex items-center gap-2">
						<span
							class="size-3 shrink-0 rounded-full ring-1 ring-amber-300 dark:ring-amber-800"
							style:background-color={r.color_hex ?? 'transparent'}
							aria-hidden="true"
						></span>
						{#if r.spool_id}
							<a href={resolve('/spools/[id]', { id: r.spool_id })} class="hover:underline">
								{r.name}
							</a>
						{:else}
							<span>{r.name}</span>
						{/if}
						<span class="text-amber-800/80 dark:text-amber-200/80">
							{r.spools_left} of {r.reorder_below} left
						</span>
					</li>
				{/each}
			</ul>
		</details>
	{/if}
	{#if dueForDrying || dryOnly}
		<button
			type="button"
			aria-pressed={dryOnly}
			onclick={() => (dryOnly = !dryOnly)}
			class="block w-full rounded-lg bg-amber-50 px-3 py-2 text-left text-sm font-medium text-amber-900 ring-1 ring-amber-200 hover:bg-amber-100 dark:bg-amber-950 dark:text-amber-100 dark:ring-amber-900"
		>
			💧 {dryOnly
				? 'Showing only spools due for drying. Show all →'
				: `${dueForDrying === 1 ? '1 open spool is' : `${dueForDrying} open spools are`} due for drying. Show ${dueForDrying === 1 ? 'it' : 'them'} →`}
		</button>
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
			count={loading ? null : shown.length}
			{brands}
			{materials}
			{locations}
			fields={customFields}
		/>
	{/if}

	{#if error}
		<p
			class="rounded-lg bg-red-50 px-3 py-2 text-sm text-red-800 dark:bg-red-950 dark:text-red-100"
			role="alert"
		>
			{error}
		</p>
	{/if}

	{#if loading}
		<p class="py-12 text-center text-slate-500 dark:text-slate-400">Loading spools…</p>
	{:else if shown.length === 0}
		<div
			class="rounded-2xl border-2 border-dashed border-slate-300 px-4 py-12 text-center dark:border-slate-700"
		>
			{#if narrowed}
				<p class="font-medium">No spools match.</p>
				<p class="mt-1 text-sm text-slate-500 dark:text-slate-400">
					Try fewer filters, or Clear filters above.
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
		{#if compact}
			<ul
				class="divide-y divide-slate-100 overflow-hidden rounded-2xl bg-white shadow-sm ring-1 ring-slate-200 dark:divide-slate-800 dark:bg-slate-900 dark:ring-slate-800"
			>
				{#each shown as spool (spool.id)}
					<SpoolRow {spool} />
				{/each}
			</ul>
		{:else}
			<div class="grid grid-cols-1 gap-3 sm:grid-cols-2 lg:grid-cols-3">
				{#each shown as spool (spool.id)}
					<SpoolCard {spool} {onChanged} />
				{/each}
			</div>
		{/if}
	{/if}
</div>

<!-- Thumb-reachable add button on phones; the layout leaves room below the last card. -->
<button
	type="button"
	onclick={() => (addOpen = true)}
	class="fixed right-4 bottom-[max(1rem,env(safe-area-inset-bottom))] rounded-full bg-orange-700 px-5 py-3.5 font-semibold text-white shadow-lg sm:hidden"
	aria-label="Add spool"
>
	+ Add spool
</button>

<AddSpoolModal bind:open={addOpen} {materials} {locations} {onCreated} {onMerged} />
