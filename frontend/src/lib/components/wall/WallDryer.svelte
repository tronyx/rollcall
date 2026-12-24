<script lang="ts">
	// A dryer on the wall view, in the printer cards' look: what's in each
	// slot, how long it has been drying and how long is left.
	import { resolve } from '$app/paths';
	import type { Dryer, DryingSession, Spool } from '#lib/api/types.ts';
	import ColorSwatch from '#lib/components/ColorSwatch.svelte';
	import {
		dryingFor,
		dryingPct,
		dryingRuns,
		inUseLine,
		isDone,
		slotRows,
		wallLeft
	} from '#lib/util/dryers.ts';
	import { grams } from '#lib/util/format.ts';
	import { spoolLabel } from '#lib/util/prints.ts';

	let {
		dryer,
		spools,
		now,
		wide = false
	}: {
		dryer: Dryer;
		/** The spools drying, for their grams left; one not among them shows by its name alone. */
		spools: Spool[];
		/** The clock the countdowns go by. */
		now: Date;
		/** The card has the row to itself, so its slots can spread out. */
		wide?: boolean;
	} = $props();

	const rows = $derived(slotRows(dryer));
	const runs = $derived(dryingRuns(dryer.drying));
	// When every spool shares one timing, it shows once for the dryer.
	const one = $derived(runs.length === 1 ? runs[0] : null);
	const done = $derived(dryer.drying.some((s) => isDone(s, now)));
	const byId = $derived(new Map(spools.map((s) => [s.id, s])));

	/** "Slot 2", or "In the dryer" for a run without a slot. */
	const place = (slot: number | null) => (slot != null ? `Slot ${slot}` : 'In the dryer');
</script>

<!-- `where`: the slot it is in, when it shows in the slot's tile, whose own background the bar's track has to stand out from. -->
{#snippet timing(s: DryingSession, where: string | null)}
	{@const over = isDone(s, now)}
	{@const pct = dryingPct(s, now)}
	<p data-testid="dryer-run" class="text-sm text-slate-300">
		{#if s.temperature_c != null}
			<span class="tabular-nums">{s.temperature_c}°C</span>{' · '}
		{/if}{dryingFor(s.started_at, now)}{' · '}<span
			class={over ? 'font-semibold text-emerald-300' : 'tabular-nums'}
		>
			{wallLeft(s.ends_at, now)}
		</span>
	</p>
	{#if pct != null}
		<div
			class="mt-2 h-1.5 rounded-full {where ? 'bg-slate-700' : 'bg-slate-800'}"
			role="progressbar"
			aria-label={['Drying progress', dryer.name, where].filter(Boolean).join(', ')}
			aria-valuetext={wallLeft(s.ends_at, now)}
			aria-valuenow={pct}
			aria-valuemin="0"
			aria-valuemax="100"
		>
			<div
				class="h-1.5 rounded-full {over ? 'bg-emerald-500' : 'bg-accent-500'}"
				style="width: {pct}%"
			></div>
		</div>
	{/if}
{/snippet}

<section
	class="rounded-2xl bg-slate-900 p-4 sm:p-5 {done
		? 'ring-2 ring-emerald-500'
		: 'ring-1 ring-slate-800'}"
>
	<div class="mb-3 flex flex-wrap items-baseline justify-between gap-2">
		<div class="min-w-0">
			<h3 class="text-lg font-semibold sm:text-xl">{dryer.name}</h3>
			{#if dryer.model && dryer.model !== dryer.name}
				<p class="text-sm text-slate-400">{dryer.model}</p>
			{/if}
		</div>
		<p class="flex items-center gap-2 text-sm text-slate-300">
			{#if done}
				<span class="rounded-full bg-emerald-950 px-2.5 py-0.5 font-semibold text-emerald-200">
					Done
				</span>
			{/if}
			{inUseLine(dryer)}
		</p>
	</div>

	{#if !dryer.drying.length}
		<p class="text-sm text-slate-400">Nothing drying.</p>
	{:else}
		{#if one}
			<div class="mb-4">{@render timing(one, null)}</div>
		{/if}
		<ul class="grid grid-cols-2 gap-3 sm:grid-cols-4 {wide ? 'lg:grid-cols-6' : ''}">
			{#each rows as { slot, session }, i (slot ?? `run-${i}`)}
				{@const s = session ? byId.get(session.spool_id) : undefined}
				<li class="flex min-w-0 flex-col rounded-xl bg-slate-800/70 p-3">
					<div class="mb-2 flex items-center gap-2">
						<ColorSwatch
							of={s ?? session ?? { color_hex: null }}
							size="custom"
							class="size-8"
							surface="dark"
						/>
						<span class="text-xs leading-tight text-slate-400">{place(slot)}</span>
					</div>
					{#if session}
						{#if s}
							<a
								href={resolve('/spools/[id]', { id: s.id })}
								class="line-clamp-2 text-sm leading-snug font-medium hover:underline"
							>
								{spoolLabel(s)}
							</a>
						{:else}
							<!-- A spool you can't read (no longer shared): its page would say not found. -->
							<p class="line-clamp-2 text-sm leading-snug font-medium">{session.spool_name}</p>
						{/if}
						<div class="mt-auto">
							{#if s}
								<p
									class="pt-2 text-2xl font-semibold tabular-nums {s.is_low_stock
										? 'text-red-400'
										: ''}"
								>
									{grams(s.remaining_weight_g)}
								</p>
							{/if}
							{#if !one}
								<div class="pt-2">{@render timing(session, place(slot))}</div>
							{/if}
						</div>
					{:else}
						<p class="text-sm text-slate-400">Empty</p>
					{/if}
				</li>
			{/each}
		</ul>
	{/if}
</section>
