<script lang="ts">
	// Whose spools show: all you can see, yours, or the ones other people
	// share with you.
	let {
		whose = $bindable(),
		mine,
		shared
	}: {
		whose: '' | 'mine' | 'shared';
		/** How many are yours, and how many are shared with you. */
		mine: number;
		shared: number;
	} = $props();
</script>

<div class="flex gap-1" role="group" aria-label="Whose spools">
	{#each [{ v: '', label: 'All' }, { v: 'mine', label: `Yours ${mine}` }, { v: 'shared', label: `Shared with you ${shared}` }] as const as o (o.v)}
		<button
			type="button"
			aria-pressed={whose === o.v}
			onclick={() => (whose = o.v)}
			class="rounded-lg px-3 py-1 text-xs font-medium whitespace-nowrap ring-1 ring-slate-300 dark:ring-slate-700 {whose ===
			o.v
				? 'bg-slate-900 text-white dark:bg-slate-100 dark:text-slate-900'
				: 'text-slate-700 dark:text-slate-200'}"
		>
			{o.label}
		</button>
	{/each}
</div>
