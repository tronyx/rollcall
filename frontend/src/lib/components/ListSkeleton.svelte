<script lang="ts">
	let {
		label = 'Loading…',
		rows = false,
		count = 3
	}: {
		/** What a screen reader hears while the list loads. */
		label?: string;
		/** Rows in one card, for lists; otherwise a grid of cards. */
		rows?: boolean;
		count?: number;
	} = $props();

	const bar = 'rounded bg-slate-200 dark:bg-slate-800';
	const places = $derived(Array.from({ length: count }, (_, i) => i));
</script>

<!-- Grey shapes where a list is about to be, in place of a line of text. -->
<div role="status">
	<span class="sr-only">{label}</span>
	{#if rows}
		<div
			class="animate-pulse divide-y divide-slate-100 rounded-2xl bg-white shadow-sm ring-1 ring-slate-200 dark:divide-slate-800 dark:bg-slate-900 dark:ring-slate-800"
			aria-hidden="true"
		>
			{#each places as i (i)}
				<div class="flex items-center gap-3 px-4 py-3">
					<div class="size-6 shrink-0 rounded-full bg-slate-200 dark:bg-slate-800"></div>
					<div class="flex-1 space-y-2">
						<div class="{bar} h-3 w-1/2"></div>
						<div class="{bar} h-3 w-1/3"></div>
					</div>
				</div>
			{/each}
		</div>
	{:else}
		<div
			class="grid animate-pulse grid-cols-1 gap-3 sm:grid-cols-2 lg:grid-cols-3"
			aria-hidden="true"
		>
			{#each places as i (i)}
				<div
					class="rounded-2xl bg-white p-4 shadow-sm ring-1 ring-slate-200 dark:bg-slate-900 dark:ring-slate-800"
				>
					<div class="flex items-start gap-3">
						<div class="size-12 shrink-0 rounded-full bg-slate-200 dark:bg-slate-800"></div>
						<div class="flex-1 space-y-2 pt-1">
							<div class="{bar} h-4 w-2/3"></div>
							<div class="{bar} h-3 w-1/2"></div>
						</div>
					</div>
					<div class="{bar} mt-5 h-2 w-full"></div>
					<div class="{bar} mt-4 h-9 w-full rounded-lg"></div>
				</div>
			{/each}
		</div>
	{/if}
</div>
