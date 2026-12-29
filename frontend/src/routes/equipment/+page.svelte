<script lang="ts">
	import PageTitle from '#lib/components/PageTitle.svelte';
	import MenuIcon from '#lib/components/MenuIcon.svelte';
	import EquipmentCard from '#lib/components/equipment/EquipmentCard.svelte';
	import EquipmentFilters from '#lib/components/equipment/EquipmentFilters.svelte';
	import EquipmentLowNotice from '#lib/components/equipment/EquipmentLowNotice.svelte';
	import ListSkeleton from '#lib/components/ListSkeleton.svelte';
	import Notice from '#lib/components/Notice.svelte';
	import { resolve } from '$app/paths';
	import { afterNavigate, replaceState } from '$app/navigation';
	import { page } from '$app/state';
	import { api, ApiError } from '#lib/api/client.ts';
	import type {
		Dryer,
		Equipment,
		EquipmentFilter,
		MaintenanceTask,
		Photo,
		Printer,
		PrinterConnection as Connection,
		Spool,
		Wear
	} from '#lib/api/types.ts';
	import PrinterConnection from '#lib/components/PrinterConnection.svelte';
	import PrinterStage from '#lib/components/printer/PrinterStage.svelte';
	import EquipmentForm from '#lib/components/EquipmentForm.svelte';
	import Modal from '#lib/components/Modal.svelte';
	import PhotosSection from '#lib/components/PhotosSection.svelte';
	import Printers from '#lib/components/Printers.svelte';
	import Dryers from '#lib/components/Dryers.svelte';
	import MaintenanceSection from '#lib/components/MaintenanceSection.svelte';
	import WearSection from '#lib/components/WearSection.svelte';
	import { lookups } from '#lib/state/lookups.svelte.ts';
	import { onLiveChange } from '#lib/state/live.ts';
	import { dueByPrinter } from '#lib/util/maintenance.ts';
	import { cardMode } from '#lib/util/printerLive.ts';
	import {
		addressFilter,
		filterEquipment,
		fittedByPrinter,
		lowCount,
		nozzleSetters,
		usedIds,
		withLow
	} from '#lib/util/equipment.ts';
	import { onMount, untrack } from 'svelte';

	let items = $state<Equipment[]>([]);
	// The shared list: a new brand saved here shows up in it by itself.
	const brands = $derived(lookups.brands.items);
	let printers = $state<Printer[]>([]);
	let dryers = $state<Dryer[]>([]);
	/** The dryer whose slots are shown, or ''. */
	let selectedDryer = $state('');
	let connections = $state<Connection[]>([]);
	let spools = $state<Spool[]>([]);
	let currency = $state('USD');
	// What each item has been through on its printer, by item.
	let wear = $state<Record<string, Wear>>({});

	async function loadWear() {
		try {
			wear = Object.fromEntries((await api.wear()).map((w) => [w.equipment_id, w]));
		} catch {
			// The page works without the counters.
		}
	}
	// Every printer's maintenance tasks, for the due badges and the selected printer.
	let maintenance = $state<MaintenanceTask[]>([]);

	async function loadMaintenance() {
		try {
			maintenance = await api.maintenanceTasks();
		} catch {
			// The page works without them.
		}
	}
	const maintenanceDue = $derived(dueByPrinter(maintenance));
	// Goes up when an item's wear changes here: a reset writes in its printer's log.
	let wearChanges = $state(0);

	let loading = $state(true);
	let error = $state<string | null>(null);

	// The filters start from the address, so other pages can link here
	// (?printer=<id> shows one printer's items, ?low=1 the ones running low).
	let filter = $state<EquipmentFilter>({
		...addressFilter(page.url.searchParams),
		q: '',
		include_retired: false
	});
	// A link to this page while it shows (the menu, a notification) reuses it:
	// the filters follow the new address, as a fresh visit's would.
	afterNavigate(({ type }) => {
		if (type === 'enter') return;
		Object.assign(filter, addressFilter(page.url.searchParams), {
			q: '',
			include_retired: false
		});
	});

	// Running low only stays in the address, so Back and a reload keep it.
	$effect(() => {
		const low = !!filter.low;
		const t = setTimeout(() =>
			// The address bar, not page.url: replaceState doesn't move page.url.
			untrack(() => {
				const query = withLow(location.search, low);
				if (query !== location.search) replaceState(resolve('/equipment') + query, page.state);
			})
		);
		return () => clearTimeout(t);
	});

	// null: no form; 'new': adding; otherwise the id being edited. The form
	// opens in a dialog, so the list stays where it was.
	let editing = $state<string | 'new' | null>(null);
	const editingItem = $derived(
		editing && editing !== 'new' ? (items.find((x) => x.id === editing) ?? null) : null
	);

	onMount(async () => {
		try {
			const [all, p, d, s] = await Promise.all([
				api.equipment({ include_retired: true }),
				api.printers(),
				api.dryers(),
				api.settings()
			]);
			items = all;
			printers = p;
			dryers = d;
			currency = s.default_currency;
			loadWear();
			loadMaintenance();
			await loadConnections();
		} catch (e) {
			error = e instanceof ApiError ? e.message : 'Could not load your equipment.';
		} finally {
			loading = false;
		}
	});

	async function loadConnections() {
		try {
			connections = await api.printerConnections();
		} catch {
			// The page works without them.
		}
	}

	// The spools are for picking what is in a printer's or dryer's slots, so
	// they are read when one is picked, not for every visit to the page.
	let spoolsAsked = false;
	$effect(() => {
		if (!(detailsPrinter || selectedDryer) || spoolsAsked) return;
		spoolsAsked = true;
		api
			.spools()
			.then((sp) => (spools = sp))
			.catch(() => (spoolsAsked = false));
	});

	// Spools going in and out of a dryer elsewhere, or a dryer changed in another tab.
	onMount(() =>
		onLiveChange(['spools', 'dryers'], async () => {
			try {
				dryers = await api.dryers();
				if (spoolsAsked) spools = await api.spools();
			} catch {
				// The list shows the change once the page loads again.
			}
		})
	);

	// A print logged or a task done elsewhere moves the maintenance counters.
	onMount(() => onLiveChange(['maintenance', 'prints', 'printers'], loadMaintenance));

	// A spool went in or came out of a dryer here: its status changed.
	async function dryingChanged() {
		if (!spoolsAsked) return;
		try {
			spools = await api.spools();
		} catch {
			// The picker still offers it until the page loads again.
		}
	}

	// The printer whose details are open, in their own dialog.
	let detailsId = $state<string | null>(null);
	const detailsPrinter = $derived(printers.find((p) => p.id === detailsId) ?? null);
	const detailsConnection = $derived(connections.find((c) => c.printer_id === detailsId) ?? null);
	// A turned-off connection shows as no connection, as on the cards.
	const detailsLive = $derived(detailsConnection?.enabled ? detailsConnection : null);

	// What connected printers are doing changes by itself: check now and then,
	// more often while the one whose details are open is printing.
	const pollMs = $derived(
		['printing', 'paused'].includes(cardMode(detailsLive?.live ?? null)) ? 5_000 : 10_000
	);
	$effect(() => {
		const timer = setInterval(async () => {
			if (document.hidden || connections.length === 0) return;
			try {
				connections = await api.printerConnections();
			} catch {
				// Try again next time.
			}
		}, pollMs);
		return () => clearInterval(timer);
	});

	// A spool loaded by hand: the printer lists it, and an entry of several
	// gave one of its spools an entry of its own.
	async function printerSlotsChanged() {
		try {
			[printers, spools] = await Promise.all([api.printers(), api.spools()]);
		} catch {
			// The slot still shows once the page loads again.
		}
	}

	async function connectionChanged(id: string, c: Connection | null) {
		connections = c
			? [...connections.filter((x) => x.printer_id !== id), c]
			: connections.filter((x) => x.printer_id !== id);
		// Picking one spool of an entry of several gives it an entry of its own.
		if (c?.slots.some((sl) => !spools.some((s) => s.id === sl.spool_id))) {
			try {
				spools = await api.spools();
			} catch {
				// The slot still shows once the list loads again.
			}
		}
	}

	const shown = $derived(filterEquipment(items, filter));
	const used = $derived(usedIds(items));
	const brandOptions = $derived(brands.filter((b) => used.brands.has(b.id)));
	const counts = $derived({
		all: filterEquipment(items, { ...filter, category: '' }).length,
		equipment: filterEquipment(items, { ...filter, category: 'equipment' }).length,
		accessory: filterEquipment(items, { ...filter, category: 'accessory' }).length
	});
	// Items per printer, whatever the other filters say.
	const itemCounts = $derived(
		items.reduce<Record<string, number>>((n, e) => {
			if (e.printer_id && (filter.include_retired || !e.retired)) {
				n[e.printer_id] = (n[e.printer_id] ?? 0) + 1;
			}
			return n;
		}, {})
	);
	const selectedPrinter = $derived(printers.find((p) => p.id === filter.printer) ?? null);
	const fitted = $derived(fittedByPrinter(items));
	const nozzleFrom = $derived(nozzleSetters(items));
	const filtered = $derived(
		!!(filter.brand_id || filter.printer || filter.q?.trim() || filter.low)
	);
	// Of the items the tab and filters would show, so "Show only these" shows that many.
	const low = $derived(lowCount(items, filter));

	async function reloadItems() {
		try {
			items = await api.equipment({ include_retired: true });
		} catch {
			// The list keeps the old printer names until the next visit.
		}
	}

	function saved(e: Equipment) {
		items = items.some((x) => x.id === e.id)
			? items.map((x) => (x.id === e.id ? e : x))
			: [...items, e];
		editing = null;
		// Going on or coming off a printer starts or ends what is counted.
		loadWear();
		// An installed nozzle that says whether it's hardened sets the printer's nozzle.
		if (e.installed && e.nozzle_hardened != null) {
			api
				.printers()
				.then((p) => (printers = p))
				.catch(() => {});
		}
	}

	// Keeps the card's picture in step with the item's first photo.
	function photosChanged(id: string, photos: Photo[]) {
		items = items.map((x) => (x.id === id ? { ...x, photo_url: photos[0]?.url ?? null } : x));
	}

	function deleted(id: string) {
		items = items.filter((x) => x.id !== id);
		editing = null;
	}
</script>

<svelte:head>
	<title>Equipment · Rollcall</title>
</svelte:head>

<header class="mb-4 flex flex-wrap items-end justify-between gap-3">
	<PageTitle eyebrow="Your workshop" title="Printers and equipment" />
	<a
		href={resolve('/wall')}
		class="btn-outline inline-flex items-center gap-1.5 px-3 py-2 font-semibold pointer-coarse:min-h-11"
	>
		<MenuIcon name="screen" class="size-4" />Wall view
	</a>
</header>

{#if !loading && !error}
	<section class="card mb-6">
		<Printers
			bind:printers
			bind:selected={filter.printer}
			{itemCounts}
			{fitted}
			{nozzleFrom}
			{connections}
			{maintenanceDue}
			ondetails={(id) => (detailsId = id)}
			onchange={reloadItems}
		/>
	</section>
	<Modal
		open={detailsPrinter != null}
		title="Printer details"
		width="6xl"
		onclose={() => (detailsId = null)}
	>
		{#if detailsPrinter}
			<div class="space-y-4">
				<section class="card">
					<PrinterStage printer={detailsPrinter} connection={detailsLive} {spools} />
				</section>
				<section class="card" data-write-all>
					<PrinterConnection
						printer={detailsPrinter}
						connection={detailsConnection}
						{spools}
						onchange={(c) => connectionChanged(detailsPrinter.id, c)}
						onslots={printerSlotsChanged}
					/>
				</section>
				<section class="card">
					{#key detailsPrinter.id}
						<MaintenanceSection
							printer={detailsPrinter}
							tasks={maintenance.filter((t) => t.printer_id === detailsPrinter.id)}
							reload={wearChanges}
							onchanged={(list) =>
								(maintenance = [
									...maintenance.filter((t) => t.printer_id !== detailsPrinter.id),
									...list
								])}
						/>
					{/key}
				</section>
			</div>
		{/if}
	</Modal>
	<section class="card mb-6">
		<Dryers bind:dryers bind:selected={selectedDryer} {spools} onchange={dryingChanged} />
	</section>
{/if}

<div class="mb-4 flex flex-wrap items-center justify-between gap-3">
	<h2 class="flex flex-wrap items-baseline gap-x-3 text-lg font-semibold">
		{selectedPrinter
			? `For ${selectedPrinter.name}`
			: filter.printer === 'none'
				? 'Not tied to a printer'
				: 'Equipment and accessories'}
		{#if filter.printer}
			<button type="button" onclick={() => (filter.printer = '')} class="link-action">
				× Show all
			</button>
		{/if}
	</h2>
	<button type="button" data-write onclick={() => (editing = 'new')} class="btn-primary">
		{selectedPrinter ? `+ Add for ${selectedPrinter.name}` : '+ Add item'}
	</button>
</div>

{#if !loading && !error}
	<EquipmentLowNotice count={low} bind:low={filter.low} />
{/if}
<EquipmentFilters bind:filter {counts} brands={brandOptions} {printers} />

{#if error}
	<Notice kind="error">
		{error}
	</Notice>
{:else if loading}
	<ListSkeleton label="Loading equipment…" />
{:else if !shown.length}
	<div
		class="rounded-2xl border-2 border-dashed border-slate-300 py-12 text-center dark:border-line-strong"
	>
		{#if items.length && (filtered || filter.category)}
			<p class="font-medium">Nothing matches.</p>
			<p class="mt-1 text-sm text-slate-500 dark:text-slate-400">
				Try another brand, printer, or tab.
			</p>
		{:else}
			<p class="font-medium">No equipment yet.</p>
			<p class="mt-1 text-sm text-slate-500 dark:text-slate-400" data-write>
				Add nozzles, AMS units, build plates, tools and spares to keep track of them.
			</p>
		{/if}
	</div>
{:else}
	<ul
		class="grid grid-cols-1 gap-3 sm:grid-cols-2 lg:grid-cols-[repeat(auto-fill,minmax(19.5rem,1fr))]"
	>
		{#each shown as e (e.id)}
			<EquipmentCard
				item={e}
				wear={wear[e.id]}
				onedit={(id) => (editing = id)}
				onchanged={(c) => (items = items.map((x) => (x.id === c.id ? c : x)))}
			/>
		{/each}
	</ul>
{/if}

<Modal
	open={editing !== null}
	title={editingItem ? `Edit ${editingItem.name}` : 'New item'}
	onclose={() => (editing = null)}
>
	{#key editing}
		{#if editingItem}
			<EquipmentForm
				item={editingItem}
				{brands}
				{printers}
				defaultCurrency={currency}
				onSaved={saved}
				onDeleted={deleted}
				onCancel={() => (editing = null)}
			/>
			<div class="mt-4 border-t border-slate-200 pt-4 dark:border-line-soft">
				<WearSection
					item={editingItem}
					wear={wear[editingItem.id]}
					onchanged={(w) => {
						wear = { ...wear, [w.equipment_id]: w };
						wearChanges++;
					}}
				/>
			</div>
			<div class="mt-4 border-t border-slate-200 pt-4 dark:border-line-soft">
				<PhotosSection
					owner={{ equipment_id: editingItem.id }}
					onchange={(photos) => photosChanged(editingItem.id, photos)}
				/>
			</div>
		{:else if editing === 'new'}
			<EquipmentForm
				category={filter.category || 'equipment'}
				printerId={filter.printer && filter.printer !== 'none' ? filter.printer : ''}
				{brands}
				{printers}
				defaultCurrency={currency}
				onSaved={saved}
				onDeleted={deleted}
				onCancel={() => (editing = null)}
			/>
			<p class="mt-3 text-xs text-slate-500 dark:text-slate-400">
				You can add photos once it's saved.
			</p>
		{/if}
	{/key}
</Modal>
