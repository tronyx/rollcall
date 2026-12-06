<script lang="ts">
	import { estimateNote } from '#lib/util/printerSlots.ts';
	import type { PrintSlot } from '#lib/api/types.ts';

	/**
	 * The hint under a grams field that a printer's estimate filled in: where
	 * the number comes from, and that it's yours to check.
	 */
	let { slot }: { slot: PrintSlot } = $props();
	const note = $derived(estimateNote(slot));
</script>

{#if note}
	<span class="mt-1 flex items-start gap-1.5 text-xs text-slate-600 dark:text-slate-300">
		<span
			class="shrink-0 rounded-full bg-sky-100 px-2 py-0.5 font-medium text-sky-800 dark:bg-sky-950 dark:text-sky-200"
		>
			estimate
		</span>
		<span>{note}</span>
	</span>
{/if}
