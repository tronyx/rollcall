<script lang="ts">
	// Which dryer a new spool goes into to dry, and in which of its slots.
	// The temperature and time come from the filament's drying values.
	import { onMount } from 'svelte';
	import { api } from '#lib/api/client.ts';
	import type { Dryer } from '#lib/api/types.ts';
	import { freeSlots } from '#lib/util/dryers.ts';

	let {
		dryerId = $bindable(''),
		slot = $bindable(null),
		full = $bindable(false)
	}: {
		/** The dryer, or '' for none said. */
		dryerId: string;
		/** The slot, or null for the next free one. */
		slot: number | null;
		/** Out: the dryer picked has no free slot. */
		full?: boolean;
	} = $props();

	let dryers = $state<Dryer[]>([]);
	const uid = $props.id();

	onMount(() => {
		api
			.dryers()
			.then((all) => {
				dryers = all;
				// With one dryer there is nothing to choose.
				if (!dryerId && all.length === 1) dryerId = all[0].id;
			})
			.catch(() => (dryers = []));
	});

	const dryer = $derived(dryers.find((d) => d.id === dryerId) ?? null);
	const taken = $derived(new Set(dryer?.drying.map((s) => s.slot) ?? []));
	const free = $derived(dryer ? freeSlots(dryer) : []);
	$effect(() => {
		full = !!dryer && free.length === 0;
	});
	// A slot that isn't free in the dryer picked goes back to the next free one.
	$effect(() => {
		if (slot != null && !free.includes(slot)) slot = null;
	});
</script>

{#if dryers.length}
	<div class="grid grid-cols-2 gap-3">
		<label>
			<span class="field-label">Dryer</span>
			<select bind:value={dryerId} class="field mt-1 w-full">
				<option value="">Not said</option>
				{#each dryers as d (d.id)}<option value={d.id}>{d.name}</option>{/each}
			</select>
		</label>
		{#if dryer}
			<label>
				<span class="field-label">Dryer slot</span>
				<select bind:value={slot} class="field mt-1 w-full" aria-describedby="{uid}-full">
					<option value={null}>{free.length ? 'Next free slot' : 'No free slot'}</option>
					{#each { length: dryer.slots }, i (i)}
						<option value={i + 1} disabled={taken.has(i + 1)}>
							Slot {i + 1}{taken.has(i + 1) ? ' (in use)' : ''}
						</option>
					{/each}
				</select>
			</label>
		{/if}
	</div>
	{#if dryer && !free.length}
		<p id="{uid}-full" class="text-xs text-amber-800 dark:text-amber-300" role="status">
			Every slot of {dryer.name} is in use. Pick another dryer, or end a run first.
		</p>
	{/if}
{:else}
	<p class="text-xs text-slate-500 dark:text-slate-400">
		Add your dryer under Dryers on the Printers page (+ Add dryer) to pick it here.
	</p>
{/if}
