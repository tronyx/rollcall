<script lang="ts">
	// In "Add spool": says so when the filament being typed is one you already
	// have, and offers to buy that one again instead of filling in the rest.
	import { api } from '#lib/api/client.ts';
	import type { Spool } from '#lib/api/types.ts';
	import { grams } from '#lib/util/format.ts';
	import { sameFilament } from '#lib/util/spoolList.ts';
	import { onMount } from 'svelte';
	import Notice from './Notice.svelte';

	let {
		brand,
		material,
		product,
		color,
		onBuyAgain
	}: {
		brand: string;
		material: string;
		product: string;
		color: string;
		/** Takes the spool to copy; the form is left behind. */
		onBuyAgain: (s: Spool) => void;
	} = $props();

	let spools = $state<Spool[]>([]);
	onMount(() => {
		api
			.spools({ include_empty: true })
			.then((all) => (spools = all))
			// Without the list there is no hint, and the form works as before.
			.catch(() => {});
	});

	const found = $derived(
		sameFilament(spools, {
			brand_name: brand,
			material_code: material,
			product_name: product,
			color_name: color
		})
	);
	const inStock = $derived(found.filter((s) => s.status !== 'empty' && s.status !== 'archived'));
	const left = $derived(inStock.reduce((g, s) => g + s.remaining_weight_g, 0));
	const count = $derived(inStock.reduce((n, s) => n + s.spool_count, 0));
</script>

{#if found.length}
	<Notice kind="info">
		<p>
			You already have this filament{#if count}: {count}
				{count === 1 ? 'spool' : 'spools'} with {grams(left)} left{:else}, though every spool of it
				is used up{/if}. Saving adds another spool of it.
		</p>
		<button
			type="button"
			class="tap-pad mt-1 block text-left text-sm font-semibold text-orange-700 hover:underline dark:text-orange-400"
			onclick={() => onBuyAgain(found[0])}
		>
			Add spool(s) to it instead
		</button>
		<p class="text-xs">That only asks how many, the price, the date and the weight.</p>
	</Notice>
{/if}
