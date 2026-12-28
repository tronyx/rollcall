<script lang="ts">
	// What one printer slot holds, for the slot pop-up: the printer's view of
	// the filament and the Rollcall spool picked for the slot. Read-only.
	import { resolve } from '$app/paths';
	import ColorSwatch from '#lib/components/ColorSwatch.svelte';
	import SpoolRing from './SpoolRing.svelte';
	import type { AmsUnit, Spool, Tray } from '#lib/api/types.ts';
	import { grams } from '#lib/util/format.ts';
	import { isEmptyTray, trayLabel } from '#lib/util/printerLive.ts';
	import { amsAir } from '#lib/util/printerSlots.ts';
	import { spoolLabel } from '#lib/util/prints.ts';

	let {
		tray,
		index = 0,
		unit,
		spool
	}: {
		tray: Tray;
		/** Its place in the printer's row, for a slot the printer gives no name. */
		index?: number;
		/** The AMS unit it is in, where the printer reports one. */
		unit: AmsUnit | null;
		/** The Rollcall spool picked for the slot, if any. */
		spool: Spool | null;
	} = $props();

	const empty = $derived(isEmptyTray(tray));
	const air = $derived(unit ? amsAir(unit) : '');
	// A tag is long; its ends are enough to tell it.
	const tag = $derived(
		tray.tag && tray.tag.length > 8 ? `${tray.tag.slice(0, 4)}…${tray.tag.slice(-2)}` : tray.tag
	);
</script>

<div class="flex items-center gap-3">
	<SpoolRing
		color={empty ? null : (tray.color_hex ?? '')}
		remain={tray.remain_pct}
		size="lg"
		label={trayLabel(tray, index)}
	/>
	<div class="min-w-0">
		<p class="text-base font-semibold">{empty ? 'Empty' : (tray.filament_type ?? 'Filament')}</p>
		{#if !empty}
			<p class="text-xs text-slate-600 dark:text-slate-400">
				{tray.remain_pct != null
					? `${tray.remain_pct}% left, by the printer`
					: "The printer doesn't know how much is left."}
			</p>
		{/if}
	</div>
</div>

<dl class="mt-3 divide-y divide-line text-sm">
	{#if !empty}
		{#if tray.name}
			<div class="flex justify-between gap-3 py-2">
				<dt class="text-slate-600 dark:text-slate-400">Filament</dt>
				<dd class="text-right font-semibold">{tray.name}</dd>
			</div>
		{/if}
		{#if tray.color_hex}
			<div class="flex justify-between gap-3 py-2">
				<dt class="text-slate-600 dark:text-slate-400">Color</dt>
				<dd class="inline-flex items-center gap-1.5 font-mono font-semibold">
					<ColorSwatch hex={tray.color_hex} size="xs" />{tray.color_hex}
				</dd>
			</div>
		{/if}
		<div class="flex justify-between gap-3 py-2">
			<dt class="shrink-0 text-slate-600 dark:text-slate-400">Rollcall spool</dt>
			<dd class="min-w-0 text-right font-semibold">
				{#if spool}
					<a href={resolve('/spools/[id]', { id: spool.id })} class="link-action">
						{spoolLabel(spool)}
					</a>
					<span class="block text-xs font-normal text-slate-600 tabular-nums dark:text-slate-400">
						{grams(spool.remaining_weight_g)} left
					</span>
				{:else}
					<span class="font-normal text-slate-600 dark:text-slate-400">None picked</span>
				{/if}
			</dd>
		</div>
		{#if tag}
			<div class="flex justify-between gap-3 py-2">
				<dt class="text-slate-600 dark:text-slate-400">Tag</dt>
				<dd class="font-mono font-semibold" title={tray.tag}>{tag}</dd>
			</div>
		{/if}
	{/if}
	{#if unit}
		<div class="flex justify-between gap-3 py-2">
			<dt class="text-slate-600 dark:text-slate-400">Unit</dt>
			<dd class="text-right font-semibold">{unit.label}{air ? ` · ${air}` : ''}</dd>
		</div>
	{/if}
</dl>
