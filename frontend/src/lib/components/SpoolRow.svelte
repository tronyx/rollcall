<script lang="ts">
	import { resolve } from '$app/paths';
	import type { Spool } from '#lib/api/types.ts';
	import { grams, levelColor, money, valueLeft } from '#lib/util/format.ts';
	import ColorSwatch from './ColorSwatch.svelte';

	let { spool }: { spool: Spool } = $props();
	const pct = $derived(Math.min(100, Math.max(0, spool.remaining_pct)));
	const worth = $derived(valueLeft(spool));
</script>

<!-- One spool as a dense row, for long lists. -->
<li
	class="relative flex items-center gap-3 px-3 py-2"
	class:opacity-60={spool.status === 'empty' || spool.status === 'archived'}
>
	<ColorSwatch
		hex={spool.color_hex}
		secondary={spool.color_hex_secondary}
		label="{spool.color_name} swatch"
		size="sm"
	/>
	<div class="min-w-0 flex-1">
		<p class="flex items-center gap-2 truncate text-sm font-semibold">
			<a
				href={resolve('/spools/[id]', { id: spool.id })}
				class="truncate after:absolute after:inset-0 hover:underline"
			>
				{spool.color_name}
			</a>
			{#if spool.needs_drying}
				<span
					class="rounded-full bg-amber-100 px-1.5 text-[11px] font-medium text-amber-900 dark:bg-amber-950 dark:text-amber-200"
				>
					dry
				</span>
			{/if}
			{#if spool.is_low_stock && spool.remaining_weight_g > 0}
				<span
					class="rounded-full bg-red-100 px-1.5 text-[11px] font-medium text-red-800 dark:bg-red-950 dark:text-red-200"
				>
					low
				</span>
			{/if}
		</p>
		<p class="truncate text-xs text-slate-500 dark:text-slate-400">
			{spool.brand_name} · {spool.material_code}{spool.location_name
				? ` · ${spool.location_name}`
				: ''}{spool.label_code ? ` · #${spool.label_code}` : ''}
		</p>
	</div>
	<div class="w-24 shrink-0 text-right">
		<p
			class="text-sm font-semibold tabular-nums {spool.is_low_stock
				? 'text-red-600 dark:text-red-400'
				: ''}"
		>
			{grams(spool.remaining_weight_g)}
		</p>
		<div
			class="mt-1 h-1.5 overflow-hidden rounded-full bg-slate-100 dark:bg-slate-800"
			aria-hidden="true"
		>
			<div
				class="h-full rounded-full {levelColor(pct, spool.is_low_stock)}"
				style:width="{pct}%"
			></div>
		</div>
		{#if worth != null}
			<p class="mt-0.5 text-[11px] text-slate-500 tabular-nums dark:text-slate-400">
				{money(worth, spool.currency)}
			</p>
		{/if}
	</div>
</li>
