<script lang="ts" module>
	import { api } from '#lib/api/client.ts';
	import type { ReusableSpool } from '#lib/api/types.ts';

	// Loaded once per page load, for every form that asks.
	let cache: Promise<ReusableSpool[]> | null = null;
	function load(): Promise<ReusableSpool[]> {
		cache ??= api.reusableSpools().catch(() => {
			cache = null;
			return [];
		});
		return cache;
	}
</script>

<script lang="ts">
	import { resolve } from '$app/paths';
	import { session } from '#lib/state/session.svelte.ts';
	import { onMount } from 'svelte';
	import Help from './Help.svelte';
	const uid = $props.id();

	// For a refill: which reusable spool it goes on. Picking one fills in the
	// spool weight from the list in Settings › Reusable spools.
	let {
		weight = $bindable()
	}: {
		/** The refill's spool weight, in grams. */
		weight: number | null;
	} = $props();

	let spools = $state<ReusableSpool[]>([]);
	let picked = $state('');

	onMount(async () => {
		spools = await load();
		// Show the one this refill already weighs as, when only one does.
		const same = spools.filter((s) => weight != null && Number(s.weight_g) === Number(weight));
		if (same.length === 1) picked = same[0].id;
	});

	function pick(id: string) {
		picked = id;
		const s = spools.find((x) => x.id === id);
		if (s) weight = Number(s.weight_g);
	}
</script>

<div class="col-span-2">
	<span class="flex items-center gap-1">
		<label for="{uid}-spool-reusable" class="field-label">Reusable spool it goes on</label>
		<Help id="spool.reusable" label="Reusable spool" />
	</span>
	<select
		id="{uid}-spool-reusable"
		class="field mt-1 w-full"
		value={picked}
		onchange={(e) => pick(e.currentTarget.value)}
		disabled={!spools.length}
	>
		<option value="">
			{spools.length ? 'Other, or weigh it yourself' : 'None in the list yet'}
		</option>
		{#each spools as s (s.id)}
			<option value={s.id}>{s.name} · {Number(s.weight_g)} g</option>
		{/each}
	</select>
	<span class="mt-1 block text-xs text-slate-500 dark:text-slate-400">
		Fills in the spool weight below. Weights are typical and can change when a maker changes its
		spools.
		{#if session.user?.is_admin}
			<a
				href="{resolve('/settings')}#reusable-spools"
				class="font-semibold text-orange-700 dark:text-orange-400"
			>
				Edit the list
			</a>
		{:else if !spools.length}
			An admin adds reusable spools under Settings › Reusable spools.
		{/if}
	</span>
</div>
