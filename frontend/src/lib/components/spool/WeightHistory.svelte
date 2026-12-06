<script lang="ts">
	// Every change to the spool's weight, newest first. The newest can be undone.
	import type { WeightEvent } from '#lib/api/types.ts';
	import { HISTORY_LIMIT } from '#lib/state/spoolView.svelte.ts';
	import { changesSpoolCount, dateTime, eventLabel, grams, signedGrams } from '#lib/util/format.ts';

	let {
		events,
		loaded,
		canUndo,
		busy,
		onundo
	}: {
		events: WeightEvent[];
		/** False while the first load is still on its way. */
		loaded: boolean;
		canUndo: boolean;
		busy: boolean;
		onundo: (event: WeightEvent) => void;
	} = $props();

	// Long histories fold, so the spool's details stay close on a phone.
	let allHistory = $state(false);
	const HISTORY_SHOWN = 8;
</script>

<section class="card">
	<h2 class="mb-2 font-semibold">Weight history</h2>
	{#if !loaded && events.length === 0}
		<p class="text-sm text-slate-500 dark:text-slate-400">Loading…</p>
	{:else if events.length === 0}
		<p class="text-sm text-slate-500 dark:text-slate-400">No changes yet.</p>
	{:else}
		<ul class="divide-y divide-slate-100 text-sm dark:divide-slate-800">
			{#each allHistory ? events : events.slice(0, HISTORY_SHOWN) as ev, i (ev.id)}
				<li class="flex items-center gap-3 py-2">
					<div class="min-w-0 flex-1">
						<p class="font-medium">
							{eventLabel(ev.kind)}{ev.print_name ? ` · ${ev.print_name}` : ''}
						</p>
						<p class="text-xs text-slate-500 dark:text-slate-400">
							{dateTime(ev.created_at)}{ev.gross_reading_g != null
								? ` · scale ${grams(ev.gross_reading_g)}`
								: ''}{ev.note ? ` · ${ev.note}` : ''}
						</p>
					</div>
					<div class="text-right tabular-nums">
						<p
							class="font-semibold {ev.delta_g < 0
								? 'text-red-600 dark:text-red-400'
								: ev.delta_g > 0
									? 'text-emerald-700 dark:text-emerald-400'
									: ''}"
						>
							{signedGrams(ev.delta_g)}
						</p>
						<p class="text-xs text-slate-500 dark:text-slate-400">
							→ {grams(ev.weight_after_g)}
						</p>
					</div>
					{#if canUndo && i === 0 && ev.kind !== 'initial' && ev.delta_g !== 0 && !changesSpoolCount(ev)}
						<button
							type="button"
							class="-my-1 rounded px-2 py-1 link-action"
							disabled={busy}
							onclick={() => onundo(ev)}
						>
							Undo
						</button>
					{/if}
				</li>
			{/each}
		</ul>
		{#if !allHistory && events.length > HISTORY_SHOWN}
			<button
				type="button"
				class="mt-2 text-sm font-semibold text-orange-700 hover:underline dark:text-orange-400"
				onclick={() => (allHistory = true)}
			>
				Show all {events.length} changes
			</button>
		{/if}
		{#if allHistory && events.length === HISTORY_LIMIT}
			<p class="mt-2 text-xs text-slate-500 dark:text-slate-400">
				Showing the latest {HISTORY_LIMIT} changes.
			</p>
		{/if}
	{/if}
</section>
