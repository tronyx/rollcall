<script lang="ts">
	import { inTreeOrder, shelfNote } from '#lib/util/locations.ts';
	import type { Brand, CustomField, Location, Material, SpoolFilter } from '#lib/api/types.ts';
	import CustomFieldInput from './CustomFieldInput.svelte';
	import MultiSelect from './MultiSelect.svelte';
	import ColorSwatch from './ColorSwatch.svelte';
	import { scrollFade } from '#lib/actions/scrollFade.ts';
	import {
		COLOR_FAMILIES,
		filtering,
		joinPlaces,
		NO_PLACE,
		PRINTER_PLACE,
		SORTS,
		splitPlaces,
		STATUSES,
		type ColorFamily,
		type SpoolSort
	} from '#lib/util/spoolList.ts';
	import { FINISHES } from '#lib/util/finish.ts';
	import { loadPrinters, printerList } from '#lib/state/printers.svelte.ts';
	import { prefs } from '#lib/state/prefs.svelte.ts';

	let {
		filter = $bindable(),
		sort = $bindable('default'),
		hue = $bindable(''),
		compact = $bindable(false),
		hues = [],
		count = null,
		brands,
		materials,
		locations,
		fields = [],
		actions
	}: {
		filter: SpoolFilter;
		sort?: SpoolSort;
		/** The color chip picked, or '' for every color. */
		hue?: ColorFamily | '';
		/** Rows instead of cards. */
		compact?: boolean;
		/** The color families your spools have, for the chips. */
		hues?: ColorFamily[];
		/** How many entries the filters left, once loaded. */
		count?: number | null;
		brands: Brand[];
		materials: Material[];
		locations: Location[];
		/** Your custom fields, to filter by one of them. */
		fields?: CustomField[];
		/** Buttons next to the view switch, such as Select. */
		actions?: import('svelte').Snippet;
	} = $props();

	let fieldId = $state('');
	let fieldValue = $state('');
	const chosen = $derived(fields.find((f) => f.id === fieldId));

	// One custom field filter at a time from here.
	$effect(() => {
		const next = fieldId && fieldValue.trim() ? { [fieldId]: fieldValue.trim() } : undefined;
		if (JSON.stringify(next) !== JSON.stringify(filter.fields)) filter.fields = next;
	});

	const families = $derived(
		[...new Set(materials.map((m) => m.family))].map((f) => ({ value: f, label: f }))
	);
	// The exact materials picked in the panels above the bar.
	const exact = $derived((filter.material ?? '').split(',').filter(Boolean));
	const brandChoices = $derived(brands.map((b) => ({ value: b.id, label: b.name })));
	// Your printers are places too: a spool in one of their slots is there,
	// not at its location. They come first, then the locations.
	$effect(() => void loadPrinters());
	const placeChoices = $derived([
		{ value: NO_PLACE, label: 'None' },
		...printerList.printers.map((p) => ({
			value: PRINTER_PLACE + p.id,
			label: `${p.name} (printer)`
		})),
		...inTreeOrder(locations).map(({ location: l, depth }) => ({
			value: l.id,
			label: l.owner_username ? `${l.name} (${l.owner_username})` : l.name + shelfNote(l),
			depth
		}))
	]);
	const active = $derived(filtering(filter) || !!hue);
	const chips = $derived(COLOR_FAMILIES.filter((f) => hues.includes(f.id) || f.id === hue));
	// How many of the drop-downs are set, for the phone's Filters button.
	const set = $derived(
		[
			filter.material_family || filter.material,
			filter.brand_id,
			filter.location_id || filter.printer_id || filter.no_location,
			filter.status,
			filter.color,
			filter.finish,
			filter.fields
		].filter(Boolean).length
	);
	// On a phone the drop-downs fold away so the spools show first.
	let open = $state(false);
	const field =
		'w-full rounded-lg border-0 bg-white px-3 py-2 text-sm shadow-sm ring-1 ring-slate-200 focus:ring-2 focus:ring-accent-500 dark:bg-slate-900 dark:ring-line-strong';
</script>

<div class="space-y-2">
	<div class="flex gap-2">
		<input
			type="search"
			placeholder="Search brand, color, label, notes…"
			bind:value={filter.q}
			class={field}
			aria-label="Search spools"
			data-shortcut="search"
		/>
		<button
			type="button"
			class="shrink-0 rounded-lg px-3 text-sm font-semibold text-slate-700 ring-1 ring-line-strong sm:hidden dark:text-slate-200"
			aria-expanded={open}
			aria-controls="spool-filters"
			onclick={() => (open = !open)}
		>
			Filters{set ? ` (${set})` : ''}
		</button>
	</div>
	{#if chips.length > 1}
		<div
			class="scroll-fade-x -mx-1 flex gap-1.5 px-1 py-0.5"
			role="group"
			aria-label="Color"
			use:scrollFade
		>
			{#each chips as c (c.id)}
				<button
					type="button"
					aria-pressed={hue === c.id}
					onclick={() => (hue = hue === c.id ? '' : c.id)}
					class="flex shrink-0 items-center gap-1.5 rounded-full py-1 pr-3 pl-1.5 text-xs font-medium ring-1 {hue ===
					c.id
						? 'bg-accent-50 text-accent-900 ring-accent-400 dark:bg-accent-950/60 dark:text-accent-100 dark:ring-accent-600'
						: 'text-slate-700 ring-line-strong hover:bg-slate-50 dark:text-slate-200 dark:hover:bg-slate-800'}"
				>
					<ColorSwatch hex={c.swatch} size="custom" class="size-4" />
					{c.label}
				</button>
			{/each}
		</div>
	{/if}
	<div
		id="spool-filters"
		class="grid-cols-2 gap-2 sm:grid sm:grid-cols-3 lg:grid-cols-6 {open ? 'grid' : 'hidden'}"
	>
		<MultiSelect
			bind:value={
				() => filter.material_family,
				(v) => {
					// One or the other: the drop-down's families, or the exact
					// materials picked in the panels above.
					if (v !== filter.material_family)
						filter = { ...filter, material_family: v, material: undefined };
				}
			}
			choices={families}
			label="Material"
			all={exact.length > 2 ? `${exact.length} materials` : exact.join(', ') || 'All materials'}
			plural="materials"
			class={field}
		/>
		<MultiSelect
			bind:value={filter.brand_id}
			choices={brandChoices}
			label="Brand"
			all="All brands"
			plural="brands"
			class={field}
		/>
		<MultiSelect
			bind:value={() => joinPlaces(filter), (v) => (filter = { ...filter, ...splitPlaces(v) })}
			choices={placeChoices}
			label="Location"
			all="All locations"
			plural="locations"
			class={field}
		/>
		<MultiSelect
			bind:value={filter.status}
			choices={STATUSES}
			label="Status"
			all="Any status"
			plural="statuses"
			class={field}
		/>
		<input
			type="text"
			placeholder="Color"
			bind:value={filter.color}
			class={field}
			aria-label="Color"
		/>
		<MultiSelect
			bind:value={filter.finish}
			choices={FINISHES}
			label="Finish"
			all="All finishes"
			plural="finishes"
			class={field}
		/>
		<select bind:value={sort} class="{field} sm:hidden" aria-label="Sort by">
			{#each SORTS as o (o.value)}<option value={o.value}>Sort: {o.label}</option>{/each}
		</select>
	</div>
	{#if fields.length}
		<div class="grid-cols-2 gap-2 sm:grid sm:grid-cols-4 {open ? 'grid' : 'hidden'}">
			<select
				bind:value={fieldId}
				onchange={() => (fieldValue = '')}
				class={field}
				aria-label="Custom field"
			>
				<option value="">Any custom field</option>
				{#each fields as f (f.id)}<option value={f.id}>{f.name}</option>{/each}
			</select>
			{#if chosen}
				<CustomFieldInput
					bind:value={fieldValue}
					kind={chosen.kind}
					choices={chosen.choices}
					label={chosen.name}
					class={field}
					anyLabel="Any"
				/>
			{/if}
		</div>
	{/if}
	<div class="flex flex-wrap items-center justify-between gap-x-4 gap-y-1 text-sm">
		{#if count != null}
			<span class="text-slate-600 dark:text-slate-300" role="status">
				{count === 1 ? '1 entry' : `${count} entries`}
			</span>
		{/if}
		<label class="inline-flex items-center gap-2 text-slate-600 dark:text-slate-300">
			<input
				type="checkbox"
				bind:checked={filter.include_empty}
				class="size-4 rounded accent-accent-600"
			/>
			Show empty spools
		</label>
		<label class="inline-flex items-center gap-2 text-slate-600 dark:text-slate-300">
			<input
				type="checkbox"
				bind:checked={filter.favorite}
				class="size-4 rounded accent-accent-600"
			/>
			Starred only
		</label>
		<!-- Spools not seen in a stocktake or weighed for your months (Settings › General). -->
		{#if prefs.stocktakeMonths != null || filter.not_checked}
			<label class="inline-flex items-center gap-2 text-slate-600 dark:text-slate-300">
				<input
					type="checkbox"
					bind:checked={filter.not_checked}
					class="size-4 rounded accent-accent-600"
				/>
				{prefs.stocktakeMonths != null
					? `Not checked in ${prefs.stocktakeMonths} months`
					: 'Not checked'}
			</label>
		{/if}
		<span class="mr-auto"></span>
		<select
			bind:value={sort}
			class="field hidden py-1 pr-8 text-xs font-medium text-slate-700 sm:block dark:text-slate-200"
			aria-label="Sort by"
		>
			{#each SORTS as o (o.value)}<option value={o.value}>Sort: {o.label}</option>{/each}
		</select>
		{@render actions?.()}
		<div class="flex rounded-lg ring-1 ring-line-strong" role="group" aria-label="View">
			{#each [{ v: false, label: 'Cards' }, { v: true, label: 'List' }] as o (o.label)}
				<button
					type="button"
					aria-pressed={compact === o.v}
					onclick={() => (compact = o.v)}
					class="px-3 py-1 text-xs font-medium first:rounded-l-lg last:rounded-r-lg {compact === o.v
						? 'toggle-on'
						: 'text-slate-700 dark:text-slate-200'}"
				>
					{o.label}
				</button>
			{/each}
		</div>
		{#if active}
			<button
				type="button"
				class="font-medium text-accent-700 hover:underline dark:text-accent-400"
				onclick={() => {
					hue = '';
					filter = { include_empty: filter.include_empty };
					fieldId = '';
					fieldValue = '';
				}}
			>
				Clear filters
			</button>
		{/if}
	</div>
</div>
