<script lang="ts">
	// The top of the spool's card: what it is, and how much is left.
	import type { Spool } from '#lib/api/types.ts';
	import ColorSwatch from '#lib/components/ColorSwatch.svelte';
	import FavoriteButton from '#lib/components/FavoriteButton.svelte';
	import MenuIcon from '#lib/components/MenuIcon.svelte';
	import { grams, levelColor, metres, netWeight, spoolsLeft } from '#lib/util/format.ts';
	import { spoolPlace } from '#lib/util/shelf.ts';

	let {
		spool,
		canEdit,
		onchanged
	}: {
		spool: Spool;
		canEdit: boolean;
		/** The spool after its star was set or cleared. */
		onchanged: (spool: Spool) => void;
	} = $props();

	const pct = $derived(Math.min(100, Math.max(0, spool.remaining_pct)));

	const statusStyles: Record<Spool['status'], string> = {
		active: 'bg-emerald-100 text-emerald-800 dark:bg-emerald-900/60 dark:text-emerald-200',
		sealed: 'bg-sky-100 text-sky-800 dark:bg-sky-900/60 dark:text-sky-200',
		drying: 'bg-amber-100 text-amber-800 dark:bg-amber-900/60 dark:text-amber-200',
		empty: 'bg-slate-200 text-slate-600 dark:bg-slate-800 dark:text-slate-300',
		archived: 'bg-slate-200 text-slate-600 dark:bg-slate-800 dark:text-slate-300'
	};
</script>

<header class="flex items-start gap-4">
	<ColorSwatch of={spool} label="{spool.color_name} swatch" />
	<div class="min-w-0 flex-1">
		<p class="eyebrow">Spool</p>
		<div class="mt-1 flex flex-wrap items-center gap-2">
			<h1 class="text-2xl font-extrabold tracking-tight sm:text-3xl">{spool.color_name}</h1>
			{#if canEdit}<FavoriteButton {spool} onChanged={onchanged} />{/if}
			<span class="rounded-full px-2 py-0.5 text-xs font-medium {statusStyles[spool.status]}">
				{spool.status}
			</span>
			{#if spool.is_low_stock && spool.remaining_weight_g > 0}
				<span
					class="rounded-full bg-red-100 px-2 py-0.5 text-xs font-medium text-red-800 dark:bg-red-900/60 dark:text-red-200"
				>
					low
				</span>
			{/if}
			{#if spool.needs_drying}
				<span
					class="rounded-full bg-amber-100 px-2 py-0.5 text-xs font-medium text-amber-900 dark:bg-amber-950 dark:text-amber-200"
				>
					needs drying
				</span>
			{/if}
			{#if spool.is_abrasive}
				<span
					class="rounded-full px-2 py-0.5 text-xs font-medium text-slate-700 ring-1 ring-slate-400 dark:text-slate-200 dark:ring-slate-500"
					title="Abrasive: needs a hardened nozzle"
				>
					abrasive
				</span>
			{/if}
		</div>
		<p class="text-sm text-slate-600 dark:text-slate-400">
			{spool.brand_name} · {spool.material_code}{spool.product_name
				? ` · ${spool.product_name}`
				: ''} · {spool.diameter_mm} mm
		</p>
		<p class="mt-0.5 flex flex-wrap gap-x-3 text-xs text-slate-500 dark:text-slate-400">
			{#if spoolPlace(spool) && !canEdit}<span class="inline-flex items-center gap-1">
					<MenuIcon name="pin" class="size-3.5" /><span class="sr-only">Location:</span>
					{spoolPlace(spool)}
				</span>{/if}
			{#if spool.owner_username}<span>
					{spool.owner_username}'s spool{canEdit
						? ', shared with you to edit'
						: ', shared with you to view'}
				</span>{/if}
			{#if spool.label_code}<span class="font-mono">#{spool.label_code}</span>{/if}
		</p>
	</div>
</header>

<div class="mt-4">
	<div class="flex items-baseline justify-between">
		<span
			class="font-mono text-3xl font-bold tracking-tight tabular-nums {spool.is_low_stock
				? 'text-red-600 dark:text-red-400'
				: ''}"
		>
			{grams(spool.remaining_weight_g)}
		</span>
		<span class="text-sm text-slate-500 tabular-nums dark:text-slate-400">
			{#if spoolsLeft(spool)}{spoolsLeft(spool)} ·{/if}
			of {netWeight(spool)} · {pct}%{spool.remaining_length_m != null
				? ` · ${metres(spool.remaining_length_m)} left`
				: ''}
		</span>
	</div>
	<div
		class="mt-2 h-3 overflow-hidden rounded-full bg-slate-100 dark:bg-slate-800"
		role="progressbar"
		aria-valuenow={pct}
		aria-valuemin={0}
		aria-valuemax={100}
		aria-label="Filament remaining"
		aria-valuetext="{pct}%{spool.is_low_stock ? ', low stock' : ''}"
	>
		<div
			class="h-full rounded-full transition-all {levelColor(pct, spool.is_low_stock)}"
			style:width="{pct}%"
		></div>
	</div>
</div>
