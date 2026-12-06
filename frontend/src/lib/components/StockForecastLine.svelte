<script lang="ts">
	// One line under a filament's reorder rule: how long what's left lasts at
	// the pace it's used, and whether running out puts it on the reorder list.
	import { onMount } from 'svelte';
	import { api } from '#lib/api/client.ts';
	import { onLiveChange } from '#lib/state/live.ts';
	import type { ReorderOutlook } from '#lib/api/types.ts';
	import { forecastWords } from '#lib/util/care.ts';

	let {
		filamentId,
		stamp = null
	}: {
		filamentId: string;
		/** Anything that changes when the stock does, to read the forecast again. */
		stamp?: unknown;
	} = $props();

	let outlook = $state<ReorderOutlook | null>(null);
	let busy = $state(false);

	function load() {
		api
			.reorderOutlook()
			.then((o) => (outlook = o))
			.catch(() => {});
	}

	// What the stamp and the filament are, not the spool they are read from:
	// the same stock doesn't ask for the forecast again.
	const shown = $derived(`${filamentId}|${String(stamp)}`);
	$effect(() => {
		void shown;
		load();
	});

	// The days to look ahead, or a filament skipped, changed somewhere else.
	onMount(() => onLiveChange(['reorder'], load));

	const mine = $derived(outlook?.filaments.find((f) => f.filament_id === filamentId) ?? null);
	const soon = $derived(
		!!mine && !!outlook && outlook.days_ahead > 0 && mine.days_left <= outlook.days_ahead
	);

	async function setSkipped(skip: boolean) {
		busy = true;
		try {
			await api.skipReorder(filamentId, skip);
			outlook = await api.reorderOutlook();
		} catch {
			// The line stays as it was: nothing changed.
		} finally {
			busy = false;
		}
	}
</script>

{#if mine && outlook}
	<p
		class="mt-1 text-xs {soon && !mine.skipped
			? 'font-medium text-amber-800 dark:text-amber-300'
			: 'text-slate-500 dark:text-slate-400'}"
	>
		{forecastWords(mine).replace(/^./, (c) => c.toUpperCase())}{soon && !mine.skipped
			? ': time to reorder'
			: ''}.
		{#if outlook.days_ahead > 0}
			<button
				type="button"
				data-write
				disabled={busy}
				class="font-semibold text-orange-700 underline-offset-2 hover:underline disabled:opacity-50 dark:text-orange-400"
				onclick={() => setSkipped(!mine.skipped)}
			>
				{mine.skipped ? 'Suggest it again when it runs low' : "Don't suggest this one"}
			</button>
		{/if}
	</p>
{/if}
