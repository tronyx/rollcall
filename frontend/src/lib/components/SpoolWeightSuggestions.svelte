<script lang="ts" module>
	import { api } from '#lib/api/client.ts';
	import type { KnownSpool } from '#lib/api/types.ts';

	// Loaded once per page load, for every form that asks.
	let cache: Promise<KnownSpool[]> | null = null;
	function load(): Promise<KnownSpool[]> {
		cache ??= api.spoolWeights().catch(() => {
			cache = null;
			return [];
		});
		return cache;
	}
</script>

<script lang="ts">
	import { weightsForBrand } from '#lib/util/spoolWeights.ts';
	import { onMount } from 'svelte';

	// For a regular spool: empty weights other people measured for this
	// brand's spools (from spoolz), to fill in the spool weight with a tap.
	let {
		weight = $bindable(),
		brand,
		material = ''
	}: {
		/** The spool's empty weight, in grams. */
		weight: number | null;
		brand: string;
		material?: string;
	} = $props();

	let known = $state<KnownSpool[]>([]);
	onMount(async () => {
		known = await load();
	});

	const matches = $derived(weightsForBrand(known, brand, material));
</script>

{#if matches.length}
	<div class="col-span-2 text-xs text-slate-600 dark:text-slate-300">
		<p>Empty weights measured for {brand.trim()} spools:</p>
		<div class="mt-1 flex flex-wrap gap-1.5">
			{#each matches as k (k.name)}
				<button
					type="button"
					onclick={() => (weight = Number(k.weight_g))}
					class="rounded-full px-2.5 py-1 ring-1 ring-slate-300 hover:bg-slate-100 dark:ring-line-strong dark:hover:bg-slate-800 {Number(
						weight
					) === Number(k.weight_g)
						? 'bg-orange-50 ring-orange-400 dark:bg-slate-800 dark:ring-orange-500'
						: ''}"
				>
					{k.name} · {Number(k.weight_g)} g
				</button>
			{/each}
		</div>
		<p class="mt-1 text-slate-500 dark:text-slate-400">
			From <a
				href="https://github.com/jtrmal/spoolz"
				target="_blank"
				rel="noopener noreferrer"
				class="underline"
			>
				spoolz
			</a>. Makers change their spools now and then, so weigh one of yours to be sure.
		</p>
	</div>
{/if}
