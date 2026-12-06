<script lang="ts">
	// What narrows the equipment list: the category tabs, a search, the brand
	// and the printer.
	import { scrollFade } from '#lib/actions/scrollFade.ts';
	import type { Brand, EquipmentCategory, EquipmentFilter, Printer } from '#lib/api/types.ts';

	type Counts = { all: number; equipment: number; accessory: number };

	let {
		filter = $bindable(),
		counts,
		brands,
		printers
	}: {
		filter: EquipmentFilter;
		/** How many items each tab holds, with the other filters as they are. */
		counts: Counts;
		/** The brands that have an item. */
		brands: Brand[];
		printers: Printer[];
	} = $props();

	const tabs: { id: EquipmentCategory | ''; label: string; count: keyof Counts }[] = [
		{ id: '', label: 'All', count: 'all' },
		{ id: 'equipment', label: 'Equipment', count: 'equipment' },
		{ id: 'accessory', label: 'Accessories', count: 'accessory' }
	];
</script>

<div class="mb-4 space-y-3">
	<div class="scroll-fade-x flex gap-1 p-0.5" role="group" aria-label="Category" use:scrollFade>
		{#each tabs as t (t.id)}
			<button
				type="button"
				aria-pressed={filter.category === t.id}
				onclick={() => (filter.category = t.id)}
				class="rounded-full px-3 py-1.5 text-sm font-medium whitespace-nowrap {filter.category ===
				t.id
					? 'bg-orange-700 text-white'
					: 'text-slate-700 ring-1 ring-slate-300 hover:bg-slate-50 dark:text-slate-200 dark:ring-slate-700 dark:hover:bg-slate-800'}"
			>
				{t.label} <span class="tabular-nums">{counts[t.count]}</span>
			</button>
		{/each}
	</div>
	<div class="flex flex-wrap items-center gap-2">
		<input
			type="search"
			data-shortcut="search"
			bind:value={filter.q}
			placeholder="Search name, kind, model, notes…"
			aria-label="Search equipment"
			class="field min-w-0 basis-full sm:max-w-xs sm:flex-1 sm:basis-auto"
		/>
		<select bind:value={filter.brand_id} aria-label="Brand" class="field">
			<option value="">All brands</option>
			{#each brands as b (b.id)}<option value={b.id}>{b.name}</option>{/each}
		</select>
		<select bind:value={filter.printer} aria-label="Printer" class="field">
			<option value="">All printers</option>
			{#each printers as p (p.id)}<option value={p.id}>For {p.name}</option>{/each}
			<option value="none">Not tied to a printer</option>
		</select>
		<label class="flex items-center gap-2 text-sm text-slate-600 dark:text-slate-300">
			<input
				type="checkbox"
				bind:checked={filter.include_retired}
				class="size-4 accent-orange-600"
			/>
			Show retired
		</label>
	</div>
</div>
