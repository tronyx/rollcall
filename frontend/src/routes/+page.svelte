<script lang="ts">
	import PageTitle from '#lib/components/PageTitle.svelte';
	import MenuIcon from '#lib/components/MenuIcon.svelte';
	import Notice from '#lib/components/Notice.svelte';
	import { resolve } from '$app/paths';
	import { replaceState } from '$app/navigation';
	import { page } from '$app/state';
	import { api, ApiError } from '#lib/api/client.ts';
	import type {
		CatalogMatch,
		InventoryStats,
		Reorder,
		Spool,
		SpoolFilter,
		SpoolQuery
	} from '#lib/api/types.ts';
	import RefillDialog from '#lib/components/RefillDialog.svelte';
	import { canWrite } from '#lib/state/session.svelte.ts';
	import { addingFor, addingFromTag } from '#lib/state/scan.svelte.ts';
	import FilterBar from '#lib/components/FilterBar.svelte';
	import NfcScanButton from '#lib/components/NfcScanButton.svelte';
	import CameraScanButton from '#lib/components/CameraScanButton.svelte';
	import ReorderList from '#lib/components/ReorderList.svelte';
	import BatchBar from '#lib/components/home/BatchBar.svelte';
	import EmptyInventory from '#lib/components/home/EmptyInventory.svelte';
	import ListError from '#lib/components/home/ListError.svelte';
	import SpoolGroups from '#lib/components/home/SpoolGroups.svelte';
	import WhoseFilter from '#lib/components/home/WhoseFilter.svelte';
	import { SpoolList } from '#lib/state/spoolList.svelte.ts';
	import MaterialTiles from '#lib/components/MaterialTiles.svelte';
	import StatTiles from '#lib/components/StatTiles.svelte';
	import ListSkeleton from '#lib/components/ListSkeleton.svelte';
	import { onLiveChange, touches } from '#lib/state/live.ts';
	import { lookups } from '#lib/state/lookups.svelte.ts';
	import { typing } from '#lib/util/shortcuts.ts';
	import { onMount, untrack } from 'svelte';
	import LoadFailed from '#lib/components/LoadFailed.svelte';
	import { SvelteSet } from 'svelte/reactivity';
	import {
		filtering,
		fromParams,
		saveCompact,
		savedCompact,
		toParams,
		type ColorFamily,
		type SpoolSort
	} from '#lib/util/spoolList.ts';

	let stats = $state<InventoryStats | null>(null);
	// The shared lists, which keep themselves up to date.
	const materials = $derived(lookups.materials.items);
	const locations = $derived(lookups.locations.items);
	// Filters and sort live in the address, so coming Back from a spool keeps them.
	const initial = fromParams(page.url.searchParams);
	let filter = $state<SpoolFilter>(initial.filter);
	let sort = $state<SpoolSort>(initial.sort);
	let hue = $state<ColorFamily | ''>(initial.hue);
	// Cards or rows: a per-browser preference, so it isn't in the address.
	let compact = $state(savedCompact());
	$effect(() => saveCompact(compact));
	// Only the spools due for drying, from the banner.
	let dryOnly = $state(false);
	// Whose spools show: all you can see, only yours, or only the ones other
	// people shared with you. Kept for the visit, like the drying filter.
	let whose = $state<'' | 'mine' | 'shared'>('');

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

	// The spools, loaded a page at a time as the filters say.
	const list = new SpoolList(listQuery);

	const hues = $derived((list.summary?.hues ?? []) as ColorFamily[]);
	const dueForDrying = $derived(list.summary?.needs_drying ?? 0);
	const mineCount = $derived(list.summary?.mine ?? 0);
	const sharedCount = $derived(list.summary?.shared ?? 0);

	// The brands you have a spool of, and any still ticked that you no longer
	// have, so the filter can be cleared.
	const filterBrands = $derived.by(() => {
		const used = lookups.brandsInUse.items;
		const ticked = (filter.brand_id ?? '').split(',').filter(Boolean);
		const gone = lookups.brands.items.filter(
			(b) => ticked.includes(b.id) && !used.some((u) => u.id === b.id)
		);
		return gone.length ? [...used, ...gone].sort((a, b) => a.name.localeCompare(b.name)) : used;
	});
	$effect(() => {
		// Nothing shared (any more): the filter has nothing to tell apart.
		if (list.summary && sharedCount === 0 && whose !== '') whose = '';
	});
	const narrowed = $derived(filtering(filter) || !!hue || dryOnly || whose !== '');
	// A link can ask for something to be open when the page shows, as the
	// installed app's shortcuts do: `/?add` for the add-spool dialog, `/?scan`
	// for the camera scanner. The address is tidied up once the list loads.
	const wanted = page.url.searchParams;
	let addOpen = $state(wanted.has('add') && canWrite());
	const scanAtOnce = wanted.has('scan');
	let orderOpen = $state(false);
	// `/?import` opens the import of a file, as Settings › Export spools links it.
	let importOpen = $state(wanted.has('import') && canWrite());
	let pendingPrints = $state(0);
	let reorders = $state<Reorder[]>([]);

	// What someone else's change can have changed here, by its topic.
	// The spools and what is counted from them.
	const STOCK = ['spools', 'filaments', 'prints', 'users'];
	// Only how the spools show: a name, a picture.
	const LOOKS = ['locations', 'brands', 'materials', 'photos'];

	async function retry() {
		await list.reload();
		if (!list.error) refreshStats();
	}

	async function refreshStats() {
		stats = await api.stats().catch(() => stats);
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
		refreshStats();
		loadPendingPrints();
		loadReorders();
		// Someone else changed something: read again what that can have changed.
		return onLiveChange([...STOCK, ...LOOKS, 'settings', 'reorder'], (changed) => {
			const stock = touches(changed, ...STOCK);
			// The low-stock line is a setting, and both the list and the tiles count by it.
			const settings = touches(changed, 'settings');
			if (stock || settings || touches(changed, ...LOOKS)) list.reload();
			if (stock || settings) refreshStats();
			if (stock || touches(changed, 'reorder')) loadReorders();
			if (touches(changed, 'prints', 'users')) loadPendingPrints();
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
				list.load(q);
				// The address bar, not page.url: replaceState doesn't move page.url,
				// so clearing the last filter would leave its address behind.
				untrack(() => {
					if (query !== location.search) replaceState(resolve('/') + query, page.state);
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

	function toggleSelecting() {
		selecting = !selecting;
		picked.clear();
	}

	function pick(id: string) {
		if (!picked.delete(id)) picked.add(id);
	}

	// "Add spool(s)" for a used-up spool, from its card or the reorder list.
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
		list.error = null;
		try {
			const all = await api.spools({ include_empty: true, filament_id: r.filament_id });
			const of = all
				.filter((s) => s.access === 'owner')
				.sort((a, b) => b.created_at.localeCompare(a.created_at));
			if (of.length) buyAgain(of[0]);
			else list.error = `There's no spool of ${r.name} left to copy. Add it with "Add spool".`;
		} catch (e) {
			list.error = e instanceof ApiError ? e.message : 'Could not load that filament.';
		} finally {
			reorderBusy = null;
		}
	}

	// A print of several filaments, opened from a card.
	let severalFor = $state<string | null>(null);
	let severalOpen = $state(false);

	// Moving one picked spool into a taken slot, in the bar for select mode.
	let swapOpen = $state(false);

	// The dialogs are loaded the first time one opens, not with the page: a
	// look at the list on a phone shouldn't wait for the add-spool code. Once
	// loaded, each stays, so it can close as it always does. (Refill comes with
	// the scan dialog in the layout, so it is loaded already.)
	const loaded = $state({ add: false, order: false, import: false, several: false });
	$effect.pre(() => {
		if (addOpen) loaded.add = true;
		if (orderOpen) loaded.order = true;
		if (importOpen) loaded.import = true;
		if (severalOpen) loaded.several = true;
	});

	function onChanged(updated: Spool) {
		list.replace(updated);
		refreshStats();
	}

	function added() {
		// The server puts the new spool where the sort and filters say.
		list.add();
		refreshStats();
		loadReorders();
	}
	function onCreated(created: Spool) {
		added();
		linkScanned(created);
	}

	// A scanned barcode Rollcall didn't know: "Add spool" opens for it
	// (filled in from the catalog filament it's on, if there's one), and the
	// code is linked to the filament of the spool that gets saved.
	let barcodeFor = $state<string | null>(null);
	let matchFor = $state<CatalogMatch | null>(null);
	$effect(() => {
		const code = addingFor.code;
		const match = addingFor.match;
		if (code == null) return;
		addingFor.code = null;
		addingFor.match = null;
		if (!canWrite()) return;
		barcodeFor = code;
		matchFor = match;
		addOpen = true;
	});
	// An OpenSpool tag Rollcall didn't write: "Add spool" opens filled in from it.
	let draftFor = $state<(typeof addingFromTag)['draft']>(null);
	$effect(() => {
		const draft = addingFromTag.draft;
		if (draft == null) return;
		addingFromTag.draft = null;
		if (!canWrite()) return;
		draftFor = draft;
		addOpen = true;
	});
	// Closed without saving: the code stays unknown.
	$effect(() => {
		if (!addOpen && !refillOpen && !orderOpen) {
			barcodeFor = null;
			matchFor = null;
			draftFor = null;
		}
	});
	function linkScanned(s: Spool) {
		const code = barcodeFor;
		if (!code) return;
		barcodeFor = null;
		api.linkBarcode(code, s.filament_id).catch((e) => {
			list.error = e instanceof ApiError ? e.message : 'The barcode could not be linked.';
		});
	}

	/** Something changed several spools at once: show them as they are now. */
	function reloadAll() {
		list.reload();
		refreshStats();
		loadReorders();
	}

	// A viewer who owns nothing isn't told the spools are theirs.
	const heading = $derived(
		list.loaded && sharedCount > 0 && mineCount === 0 && !filtering(filter)
			? 'Spools shared with you'
			: 'Your spools'
	);
</script>

<svelte:window
	onkeydown={(e) => {
		if (typing(e) || addOpen || orderOpen || importOpen || refillOpen || severalOpen || swapOpen)
			return;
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

<div class="mb-4 flex items-end justify-between gap-2">
	<PageTitle eyebrow="Inventory" title={heading} />
	<div class="flex items-center gap-2">
		<CameraScanButton
			autostart={scanAtOnce}
			class="flex items-center justify-center rounded-lg px-3 py-2 text-sm font-semibold text-slate-700 ring-1 ring-line-strong hover:bg-slate-50 dark:text-slate-200 dark:hover:bg-slate-800"
		/>
		<NfcScanButton
			onLocation={(id) =>
				(filter = { ...filter, location_id: id, printer_id: undefined, no_location: undefined })}
			class="flex items-center justify-center rounded-lg px-3 py-2 text-sm font-semibold text-slate-700 ring-1 ring-line-strong hover:bg-slate-50 dark:text-slate-200 dark:hover:bg-slate-800"
		/>
		<!-- A stocktake of the location the list shows, when it shows one. -->
		<a
			data-write
			href={resolve('/spools/stocktake') +
				(filter.location_id && !filter.location_id.includes(',')
					? `?location_id=${filter.location_id}`
					: '')}
			title="Check that the spools are where Rollcall says"
			class="flex items-center justify-center rounded-lg px-3 py-2 text-sm font-semibold whitespace-nowrap text-slate-700 ring-1 ring-line-strong hover:bg-slate-50 dark:text-slate-200 dark:hover:bg-slate-800"
		>
			<!-- An icon on a phone, as the scan buttons beside it are. -->
			<MenuIcon name="list" class="size-5" /><span class="sr-only md:not-sr-only md:ml-1">
				Stocktake
			</span>
		</a>
		<button
			type="button"
			data-write
			onclick={() => (addOpen = true)}
			class="btn-primary hidden whitespace-nowrap sm:block"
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
	<ReorderList {reorders} busy={reorderBusy} onbuy={buyAgainFilament} onchanged={loadReorders} />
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
		noPriceActive={!!filter.no_price}
		onNoPrice={() => (filter.no_price = !filter.no_price)}
	/>
	<!-- Exact materials here, families in the filter bar: picking one drops the other. -->
	<MaterialTiles
		stock={stats?.by_material ?? []}
		value={filter.material}
		onpick={(material) => (filter = { ...filter, material, material_family: undefined })}
	/>
	{#if list.loading || list.spools.length || narrowed || filter.include_empty || (stats?.spools_in_stock ?? 0) + (stats?.spools_empty ?? 0) > 0}
		<FilterBar
			bind:filter
			bind:sort
			bind:hue
			bind:compact
			{hues}
			count={list.loading || (list.error && !list.spools.length)
				? null
				: (list.total ?? list.spools.length)}
			brands={filterBrands}
			{materials}
			{locations}
			fields={lookups.customFields.items}
		>
			{#snippet actions()}
				{#if sharedCount > 0}
					<WhoseFilter bind:whose mine={mineCount} shared={sharedCount} />
				{/if}
				{#if list.spools.length}
					<button
						type="button"
						data-write
						onclick={toggleSelecting}
						aria-pressed={selecting}
						class="rounded-lg px-3 py-1 text-xs font-medium ring-1 ring-line-strong {selecting
							? 'toggle-on'
							: 'text-slate-700 dark:text-slate-200'}"
					>
						{selecting ? 'Done selecting' : 'Select'}
					</button>
				{/if}
			{/snippet}
		</FilterBar>
	{/if}

	{#if list.error}
		<ListError message={list.error} stale={list.loaded && list.spools.length > 0} onretry={retry} />
	{/if}

	{#if list.loading}
		<ListSkeleton label="Loading spools…" />
	{:else if list.error && !list.spools.length}
		<!-- Nothing to show, and no telling yet whether there are spools. -->
	{:else if list.spools.length === 0}
		<EmptyInventory
			{narrowed}
			onadd={() => (addOpen = true)}
			onimport={() => (importOpen = true)}
		/>
	{:else}
		<SpoolGroups
			{list}
			{compact}
			{selecting}
			{picked}
			onpick={pick}
			onchanged={onChanged}
			onbuyagain={buyAgain}
			onlogseveral={(s) => {
				severalFor = s.id;
				severalOpen = true;
			}}
		/>
	{/if}
</div>

{#if selecting}
	<BatchBar
		shown={list.spools}
		more={!!list.next}
		{picked}
		{locations}
		bind:swapOpen
		ondone={toggleSelecting}
		onchanged={(places) => (places ? reloadAll() : list.reload().then(refreshStats))}
	/>
	<!-- Room so the bar doesn't cover the last spools. -->
	<div class="h-40" aria-hidden="true"></div>
{/if}

<!-- Thumb-reachable add button on phones, above the cards and their stars but
     under menus, dialogs and toasts. The list leaves room below the last card. -->
<button
	type="button"
	data-write
	onclick={() => (addOpen = true)}
	class="fixed right-4 bottom-[max(1rem,env(safe-area-inset-bottom))] z-30 rounded-full bg-accent-700 px-5 py-3.5 font-semibold text-white shadow-lg hover:bg-accent-800 sm:hidden"
	class:hidden={selecting}
	aria-label="Add spool"
>
	+ Add spool
</button>

{#if loaded.add}
	{#await import('#lib/components/AddSpoolModal.svelte') then { default: AddSpoolModal }}
		<AddSpoolModal
			bind:open={addOpen}
			{materials}
			{locations}
			barcode={barcodeFor}
			prefill={matchFor}
			draft={draftFor}
			onCreated={() => {
				// The save linked the scanned code already.
				barcodeFor = null;
				added();
			}}
			onMerged={(s) => {
				// So did the save before the merge, which keeps the filament.
				barcodeFor = null;
				onChanged(s);
			}}
			onImportOrder={() => (orderOpen = true)}
			onImportFile={() => (importOpen = true)}
			onBuyAgain={buyAgain}
		/>
	{:catch}
		<LoadFailed
			onfail={() => {
				addOpen = false;
				loaded.add = false;
			}}
		/>
	{/await}
{/if}
{#if loaded.order}
	{#await import('#lib/components/OrderImportModal.svelte') then { default: OrderImportModal }}
		<OrderImportModal bind:open={orderOpen} {materials} {locations} {onCreated} />
	{:catch}
		<LoadFailed
			onfail={() => {
				orderOpen = false;
				loaded.order = false;
			}}
		/>
	{/await}
{/if}
{#if loaded.import}
	{#await import('#lib/components/SpoolImportModal.svelte') then { default: SpoolImportModal }}
		<SpoolImportModal bind:open={importOpen} onImported={reloadAll} />
	{:catch}
		<LoadFailed
			onfail={() => {
				importOpen = false;
				loaded.import = false;
			}}
		/>
	{/await}
{/if}
<RefillDialog
	bind:open={refillOpen}
	spool={refillFor}
	{onCreated}
	onMerged={(s) => {
		reloadAll();
		linkScanned(s);
	}}
/>
{#if loaded.several}
	{#await import('#lib/components/LogPrintDialog.svelte') then { default: LogPrintDialog }}
		<LogPrintDialog bind:open={severalOpen} spoolId={severalFor} onLogged={reloadAll} />
	{:catch}
		<LoadFailed
			onfail={() => {
				severalOpen = false;
				loaded.several = false;
			}}
		/>
	{/await}
{/if}
