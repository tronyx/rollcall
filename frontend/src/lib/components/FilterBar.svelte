<script lang="ts">
	import { inTreeOrder, locationLabel } from '#lib/util/locations.ts';
	import type { Brand, CustomField, Location, Material, SpoolFilter } from '#lib/api/types.ts';
	import CustomFieldInput from './CustomFieldInput.svelte';
	import ColorSwatch from './ColorSwatch.svelte';
	import { scrollFade } from '#lib/actions/scrollFade.ts';
	import {
		COLOR_FAMILIES,
		filtering,
		SORTS,
		type ColorFamily,
		type SpoolSort
	} from '#lib/util/spoolList.ts';
	import { FINISHES } from '#lib/util/finish.ts';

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

	const families = $derived([...new Set(materials.map((m) => m.family))]);
	const active = $derived(filtering(filter) || !!hue);
	const chips = $derived(COLOR_FAMILIES.filter((f) => hues.includes(f.id) || f.id === hue));
	// How many of the drop-downs are set, for the phone's Filters button.
	const set = $derived(
		[
			filter.material_family,
			filter.brand_id,
			filter.location_id,
			filter.color,
			filter.finish,
			filter.fields
		].filter(Boolean).length
	);
	// On a phone the drop-downs fold away so the spools show first.
	let open = $state(false);
	const field =
		'w-full rounded-lg border-0 bg-white px-3 py-2 text-sm shadow-sm ring-1 ring-slate-200 focus:ring-2 focus:ring-orange-500 dark:bg-slate-900 dark:ring-slate-700';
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
			class="shrink-0 rounded-lg px-3 text-sm font-semibold text-slate-700 ring-1 ring-slate-300 sm:hidden dark:text-slate-200 dark:ring-slate-700"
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
						? 'bg-orange-50 text-orange-900 ring-orange-400 dark:bg-orange-950/60 dark:text-orange-100 dark:ring-orange-600'
						: 'text-slate-700 ring-slate-300 hover:bg-slate-50 dark:text-slate-200 dark:ring-slate-700 dark:hover:bg-slate-800'}"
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
		<select bind:value={filter.material_family} class={field} aria-label="Material">
			<option value={undefined}>All materials</option>
			{#each families as f (f)}<option value={f}>{f}</option>{/each}
		</select>
		<select bind:value={filter.brand_id} class={field} aria-label="Brand">
			<option value={undefined}>All brands</option>
			{#each brands as b (b.id)}<option value={b.id}>{b.name}</option>{/each}
		</select>
		<select bind:value={filter.location_id} class={field} aria-label="Location">
			<option value={undefined}>All locations</option>
			{#each inTreeOrder(locations) as { location: l } (l.id)}<option value={l.id}>
					{locationLabel(l, locations)}
				</option>{/each}
		</select>
		<input
			type="text"
			placeholder="Color"
			bind:value={filter.color}
			class={field}
			aria-label="Color"
		/>
		<select bind:value={filter.finish} class={field} aria-label="Finish">
			<option value={undefined}>All finishes</option>
			{#each FINISHES as f (f.value)}<option value={f.value}>{f.label}</option>{/each}
		</select>
		<select bind:value={sort} class={field} aria-label="Sort by">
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
				class="size-4 rounded accent-orange-600"
			/>
			Show empty spools
		</label>
		<label class="inline-flex items-center gap-2 text-slate-600 dark:text-slate-300">
			<input
				type="checkbox"
				bind:checked={filter.favorite}
				class="size-4 rounded accent-orange-600"
			/>
			Starred only
		</label>
		<span class="mr-auto"></span>
		{@render actions?.()}
		<div
			class="flex rounded-lg ring-1 ring-slate-300 dark:ring-slate-700"
			role="group"
			aria-label="View"
		>
			{#each [{ v: false, label: 'Cards' }, { v: true, label: 'List' }] as o (o.label)}
				<button
					type="button"
					aria-pressed={compact === o.v}
					onclick={() => (compact = o.v)}
					class="px-3 py-1 text-xs font-medium first:rounded-l-lg last:rounded-r-lg {compact === o.v
						? 'bg-slate-900 text-white dark:bg-slate-100 dark:text-slate-900'
						: 'text-slate-700 dark:text-slate-200'}"
				>
					{o.label}
				</button>
			{/each}
		</div>
		{#if active}
			<button
				type="button"
				class="font-medium text-orange-700 hover:underline dark:text-orange-400"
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
