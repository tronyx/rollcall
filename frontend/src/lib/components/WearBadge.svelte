<script lang="ts">
	// On an equipment card: what the item has been through on its printer,
	// and a badge when it has reached a limit you set.
	import type { Wear } from '#lib/api/types.ts';
	import { wearLine, wearNearest } from '#lib/util/care.ts';

	let { wear }: { wear: Wear } = $props();

	const nearest = $derived(wearNearest(wear));
</script>

{#if wear.due || wear.prints > 0 || nearest !== null}
	<p class="mt-2 flex flex-wrap items-center gap-x-2 gap-y-1 text-xs">
		{#if wear.due}
			<span
				class="rounded-full bg-amber-100 px-2 py-0.5 font-semibold text-amber-900 dark:bg-amber-950 dark:text-amber-100"
				title={wear.due_reason ?? undefined}
			>
				Due for replacement
			</span>
		{/if}
		<span class="text-slate-600 tabular-nums dark:text-slate-300">{wearLine(wear)}</span>
		{#if !wear.due && nearest !== null}
			<span class="text-slate-500 tabular-nums dark:text-slate-400">{nearest}% of its limit</span>
		{/if}
	</p>
	{#if nearest !== null}
		<div
			class="mt-1 h-1 overflow-hidden rounded-full bg-slate-200 dark:bg-slate-800"
			aria-hidden="true"
		>
			<div
				class="h-full rounded-full {wear.due ? 'bg-amber-500' : 'bg-orange-600'}"
				style:width="{nearest}%"
			></div>
		</div>
	{/if}
{/if}
