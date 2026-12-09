<script lang="ts">
	import type { AcquisitionKind } from '#lib/api/types.ts';
	import { STORES, storeSuggestions } from '#lib/util/stores.ts';
	import { onMount } from 'svelte';

	// How something was acquired: shared by spools and equipment forms. Sits
	// inside a two-column grid.
	let {
		acquisition = $bindable(),
		date = $bindable(),
		from = $bindable(),
		price = $bindable(),
		discounted = $bindable(),
		discountNote = $bindable(),
		count = 1
	}: {
		acquisition: AcquisitionKind;
		date: string;
		from: string;
		price: number | null;
		discounted: boolean;
		discountNote: string;
		/** Spools in the entry: the price is for all of them. */
		count?: number;
	} = $props();

	// Stores to pick from: the ones you've typed before, then popular ones.
	// Any other name can be typed in.
	const uid = $props.id();
	let stores = $state<string[]>([...STORES]);
	onMount(() => {
		storeSuggestions().then((s) => (stores = s));
	});
</script>

<label>
	<span class="field-label">Acquired</span>
	<select bind:value={acquisition} class="field mt-1 w-full">
		<option value="bought">Bought</option>
		<option value="gift">Gift</option>
		<option value="other">Other</option>
	</select>
</label>
<label>
	<span class="field-label">On</span>
	<input type="date" bind:value={date} class="field mt-1 w-full" />
</label>
<label>
	<span class="field-label">From</span>
	<input
		type="text"
		bind:value={from}
		list={acquisition === 'gift' ? undefined : `stores-${uid}`}
		autocomplete="off"
		placeholder={acquisition === 'gift' ? 'Who gave it' : 'Store or person'}
		class="field mt-1 w-full"
	/>
	<datalist id="stores-{uid}">
		{#each stores as store (store)}<option value={store}></option>{/each}
	</datalist>
</label>
<label>
	<span class="field-label">Price{count > 1 ? `, all ${count}` : ''}, if known</span>
	<input
		type="number"
		inputmode="decimal"
		min="0"
		step="0.01"
		bind:value={price}
		class="field mt-1 w-full"
	/>
</label>
<label class="col-span-2 flex items-center gap-2 text-sm">
	<input type="checkbox" bind:checked={discounted} class="size-4 accent-orange-600" />
	Bought at a discount
</label>
{#if discounted}
	<label class="col-span-2">
		<span class="field-label">Discount</span>
		<input
			type="text"
			bind:value={discountNote}
			placeholder="Black Friday, 30% off"
			class="field mt-1 w-full"
		/>
	</label>
{/if}
