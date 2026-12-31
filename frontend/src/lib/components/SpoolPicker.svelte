<script lang="ts">
	// A spool picker you can type in: the list narrows to the spools whose
	// brand, material, color, label or location match every word typed.
	import type { Spool } from '#lib/api/types.ts';
	import { grams } from '#lib/util/format.ts';
	import ColorSwatch from './ColorSwatch.svelte';
	import Combobox from './Combobox.svelte';
	import { spoolLabel, spoolWhere } from '#lib/util/prints.ts';
	import { dayOf } from '#lib/util/format.ts';
	import { searchSpools } from '#lib/util/spoolSearch.ts';

	let {
		spools,
		value,
		onpick,
		label,
		none = null,
		disabled = false,
		class: cls = ''
	}: {
		/** The choices, best first. */
		spools: Spool[];
		value: string | null | undefined;
		onpick: (id: string | null) => void;
		/** What the field is for, for screen readers. */
		label: string;
		/** When set, an option with this text picks no spool. */
		none?: string | null;
		disabled?: boolean;
		class?: string;
	} = $props();

	const current = $derived(value ? spools.find((s) => s.id === value) : undefined);
	// Spools that read the same in every way shown (two blacks on one shelf
	// with the same left) also say what tells them apart: when they were
	// added, if that differs, else "id" and the end of their id (rolls split from one
	// pack keep the pack's day). A label code needs no help: it's in the name,
	// so spools with different codes never read the same. By spool id.
	const twins = $derived.by(() => {
		const groups = new Map<string, Spool[]>();
		const key = (s: Spool) => `${spoolLabel(s)}|${spoolWhere(s)}|${grams(s.remaining_weight_g)}`;
		for (const s of spools) groups.set(key(s), [...(groups.get(key(s)) ?? []), s]);
		const apart = new Map<string, string>();
		for (const group of groups.values()) {
			if (group.length < 2) continue;
			const days = group.map((s) => dayOf(s.created_at));
			const byDay = new Set(days).size === days.length;
			group.forEach((s, i) => apart.set(s.id, byDay ? `added ${days[i]}` : `id ${s.id.slice(-4)}`));
		}
		return apart;
	});
	// The picked spool, with what tells it from its twins, so you see which one it is.
	const shown = $derived(
		current
			? [spoolLabel(current), twins.get(current.id), grams(current.remaining_weight_g)]
					.filter(Boolean)
					.join(' · ')
			: (none ?? 'Pick a spool')
	);
</script>

<Combobox
	items={spools}
	id={(s) => s.id}
	search={searchSpools}
	{value}
	{onpick}
	{label}
	{shown}
	searching="Type to search spools…"
	{none}
	nothing={(q) => `No spool matches "${q}".`}
	{disabled}
	class={cls}
>
	{#snippet option(spool: Spool)}
		<ColorSwatch of={spool} size="sm" />
		<span class="min-w-0 flex-1">
			<!-- Wraps on a phone: the color at the end is what tells spools apart. -->
			<span class="line-clamp-2">
				{spoolLabel(spool)}{spool.is_abrasive ? ' (abrasive)' : ''}
			</span>
			<!-- What tells it from another spool of the same filament. What tells
				 twins apart comes first, where a narrow list can't cut it off. -->
			<span class="flex text-xs text-slate-600 dark:text-slate-400">
				{#if twins.has(spool.id)}
					<span class="shrink-0 font-medium">{twins.get(spool.id)}&nbsp;·&nbsp;</span>
				{/if}
				<span class="min-w-0 truncate">{spoolWhere(spool)}</span>
			</span>
		</span>
		<span class="shrink-0 text-xs font-medium text-slate-700 tabular-nums dark:text-slate-300">
			{grams(spool.remaining_weight_g)}
		</span>
	{/snippet}
</Combobox>
