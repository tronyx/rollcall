<script lang="ts">
	import type { InventoryStats } from '#lib/api/types.ts';
	import { kg } from '#lib/util/format.ts';

	let {
		stats,
		lowStockActive,
		onLowStock
	}: { stats: InventoryStats | null; lowStockActive: boolean; onLowStock: () => void } = $props();

	// Spools other people share with you are counted beside yours, never
	// into them: the big numbers are your own.
	const shared = $derived(stats?.shared_spools_in_stock ?? 0);
	const mine = $derived(stats ? stats.spools_in_stock - shared : null);
	const mineKg = $derived(
		stats
			? Math.max(0, Math.round((stats.remaining_kg - stats.shared_remaining_kg) * 100) / 100)
			: null
	);
</script>

<div class="grid grid-cols-3 gap-2 sm:gap-3">
	<div
		class="rounded-xl bg-white p-3 shadow-sm ring-1 ring-slate-200 dark:bg-slate-900 dark:ring-slate-800"
	>
		<div class="text-xs font-medium text-slate-500 dark:text-slate-400">
			{shared ? 'Your spools' : 'Spools'}
		</div>
		<div class="mt-1 text-2xl font-semibold tabular-nums">{mine ?? '–'}</div>
		{#if stats && shared}
			<div class="mt-0.5 text-xs font-medium text-violet-800 dark:text-violet-300">
				+ {shared} shared with you
			</div>
		{:else if stats}
			<div class="mt-0.5 text-xs text-slate-500 dark:text-slate-400">
				{stats.spools_active} open · {stats.spools_sealed} sealed
			</div>
		{/if}
	</div>
	<div
		class="rounded-xl bg-white p-3 shadow-sm ring-1 ring-slate-200 dark:bg-slate-900 dark:ring-slate-800"
	>
		<div class="text-xs font-medium text-slate-500 dark:text-slate-400">
			{shared ? 'On your spools' : 'Remaining'}
		</div>
		<div class="mt-1 text-2xl font-semibold tabular-nums">
			{mineKg !== null ? kg(mineKg) : '–'}
		</div>
		{#if stats && shared}
			<div class="mt-0.5 text-xs font-medium text-violet-800 dark:text-violet-300">
				+ {kg(stats.shared_remaining_kg)} shared
			</div>
		{:else if stats?.spools_drying}
			<div class="mt-0.5 text-xs text-slate-500 dark:text-slate-400">
				{stats.spools_drying} drying
			</div>
		{/if}
	</div>
	<button
		type="button"
		onclick={onLowStock}
		aria-pressed={lowStockActive}
		class="flex flex-col items-start rounded-xl p-3 text-left shadow-sm ring-1 transition hover:shadow-md {lowStockActive
			? 'bg-red-600 text-white ring-red-600'
			: stats?.low_stock_count
				? 'bg-red-50 text-red-900 ring-red-200 dark:bg-red-950 dark:text-red-100 dark:ring-red-900'
				: 'bg-white ring-slate-200 dark:bg-slate-900 dark:ring-slate-800'}"
	>
		<div class="text-xs font-medium opacity-80">Low stock</div>
		<div class="mt-1 text-2xl font-semibold tabular-nums">{stats?.low_stock_count ?? '–'}</div>
		{#if stats}
			<div class="mt-0.5 text-xs opacity-80">
				under {stats.low_stock_threshold_g} g{shared ? ', shared ones too' : ''}
			</div>
		{/if}
	</button>
</div>
