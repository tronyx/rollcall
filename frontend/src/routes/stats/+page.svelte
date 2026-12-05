<script lang="ts">
	import Notice from '#lib/components/Notice.svelte';
	import { inventoryCard, shareImage } from '#lib/util/shareCard.ts';
	import { resolve } from '$app/paths';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { UsageGroup, UsageStats } from '#lib/api/types.ts';
	import { onLiveChange } from '#lib/state/live.ts';
	import { costs, grams, money } from '#lib/util/format.ts';
	import { onMount } from 'svelte';

	const RANGES = [3, 6, 12, 24];
	let months = $state(12);
	let usage = $state<UsageStats | null>(null);
	let loading = $state(true);
	let error = $state<string | null>(null);
	// Which month bar the pointer or keyboard is on, for its numbers.
	let hovered = $state<number | null>(null);

	async function load() {
		try {
			usage = await api.usage(months);
			error = null;
		} catch (e) {
			error = e instanceof ApiError ? e.message : 'Could not load the stats.';
		} finally {
			loading = false;
		}
	}

	onMount(() => onLiveChange(['prints', 'spools', 'projects'], load));
	$effect(() => {
		void months;
		load();
	});

	const top = $derived(Math.max(1, ...(usage?.months.map((m) => m.grams) ?? [])));
	/** Filament and electricity together, per currency. */
	const totalCosts = $derived.by(() => {
		const out: Record<string, number> = { ...(usage?.totals.costs ?? {}) };
		const t = usage?.totals;
		if (t?.power_cost != null && t.power_currency) {
			out[t.power_currency] = Math.round(((out[t.power_currency] ?? 0) + t.power_cost) * 100) / 100;
		}
		return out;
	});
	const failedShare = $derived(
		usage && usage.totals.grams > 0
			? Math.round((usage.totals.failed_grams / usage.totals.grams) * 100)
			: 0
	);

	/** "Nov" or "Nov 2025" when the range spans years. */
	function monthLabel(m: string, long = false): string {
		const [y, mo] = m.split('-').map(Number);
		const d = new Date(y, mo - 1, 1);
		return d.toLocaleDateString(
			undefined,
			long ? { month: 'long', year: 'numeric' } : { month: 'short' }
		);
	}

	const card =
		'rounded-2xl bg-white p-4 shadow-sm ring-1 ring-slate-200 dark:bg-slate-900 dark:ring-slate-800';
	const tile =
		'rounded-xl bg-white p-3 shadow-sm ring-1 ring-slate-200 dark:bg-slate-900 dark:ring-slate-800';
	const muted = 'text-xs text-slate-500 dark:text-slate-400';

	// An image of your whole stock, to post or send.
	let sharing = $state(false);
	let shareNote = $state<string | null>(null);
	async function shareStock() {
		sharing = true;
		shareNote = null;
		try {
			const blob = await inventoryCard(await api.spools());
			const how = await shareImage(blob, 'my-filament.png', 'My filament');
			if (how === 'saved') shareNote = 'Saved the image.';
		} catch (e) {
			shareNote = e instanceof Error ? e.message : 'Could not make the image.';
		} finally {
			sharing = false;
		}
	}
</script>

<svelte:head>
	<title>Stats · Rollcall</title>
</svelte:head>

{#snippet ranking(title: string, groups: UsageGroup[], empty: string, link = false)}
	{@const max = Math.max(1, ...groups.map((g) => g.grams))}
	<section class={card}>
		<h2 class="mb-3 font-semibold">{title}</h2>
		{#if groups.length}
			<ul class="space-y-2.5">
				{#each groups as g (g.name + g.id)}
					<li>
						<div class="flex items-baseline justify-between gap-2 text-sm">
							{#if link && g.id}
								<a
									href={resolve('/prints') + `?project=${g.id}`}
									class="min-w-0 truncate font-medium hover:underline"
								>
									{g.name}
								</a>
							{:else}
								<span class="min-w-0 truncate font-medium">{g.name}</span>
							{/if}
							<span class="shrink-0 tabular-nums">
								{grams(g.grams)}
								<span class={muted}>
									· {g.prints}
									{g.prints === 1 ? 'print' : 'prints'}{#if costs(g.costs)}&nbsp;· {costs(
											g.costs
										)}{/if}
								</span>
							</span>
						</div>
						<div class="mt-1 h-2 rounded-full bg-slate-100 dark:bg-slate-800" aria-hidden="true">
							<div
								class="h-2 rounded-full bg-orange-600 dark:bg-orange-500"
								style="width: {Math.max(2, (g.grams / max) * 100)}%"
							></div>
						</div>
					</li>
				{/each}
			</ul>
		{:else}
			<p class="text-sm text-slate-500 dark:text-slate-400">{empty}</p>
		{/if}
	</section>
{/snippet}

<header class="mb-4 flex flex-wrap items-center justify-between gap-3">
	<h1 class="text-xl font-bold tracking-tight">Stats</h1>
	<a
		href={resolve('/activity')}
		class="tap-pad text-sm font-semibold text-orange-700 sm:hidden dark:text-orange-400"
	>
		Activity →
	</a>
	<button
		type="button"
		onclick={shareStock}
		disabled={sharing}
		class="rounded-lg px-3 py-1.5 text-sm font-semibold text-slate-700 ring-1 ring-slate-300 hover:bg-slate-50 disabled:opacity-50 dark:text-slate-200 dark:ring-slate-700 dark:hover:bg-slate-800"
	>
		{sharing ? 'Making image…' : 'Share your stock'}
	</button>
	{#if shareNote}<span class="text-sm text-slate-600 dark:text-slate-300" role="status">
			{shareNote}
		</span>{/if}
	<div class="flex gap-1" role="group" aria-label="How far back">
		{#each RANGES as r (r)}
			<button
				type="button"
				aria-pressed={months === r}
				onclick={() => (months = r)}
				class="rounded-full px-3 py-1.5 text-sm font-medium whitespace-nowrap {months === r
					? 'bg-orange-700 text-white'
					: 'text-slate-700 ring-1 ring-slate-300 hover:bg-slate-50 dark:text-slate-200 dark:ring-slate-700 dark:hover:bg-slate-800'}"
			>
				{r}&nbsp;<span class="sm:hidden">mo</span><span class="hidden sm:inline">months</span>
			</button>
		{/each}
	</div>
</header>

{#if error}
	<Notice kind="error" class="mb-4">
		{error}
	</Notice>
{/if}

{#if loading && !usage}
	<p class="py-12 text-center text-slate-500 dark:text-slate-400">Loading…</p>
{:else if usage}
	{@const t = usage.totals}
	<div class="space-y-4">
		{#if t.pending_prints}
			<Notice kind="warning" href={resolve('/prints') + '?pending'}>
				{t.pending_prints === 1 ? '1 print needs' : `${t.pending_prints} prints need`} a spool picked
				before it counts here. Pick →
			</Notice>
		{/if}

		<div class="grid grid-cols-2 gap-2 sm:grid-cols-3 sm:gap-3">
			<div class={tile}>
				<div class="text-xs font-medium text-slate-500 dark:text-slate-400">Prints</div>
				<div class="mt-1 text-2xl font-semibold tabular-nums">{t.prints}</div>
				{#if t.hours}
					<div class="mt-0.5 {muted}">{t.hours} h printing</div>
				{/if}
			</div>
			<div class={tile}>
				<div class="text-xs font-medium text-slate-500 dark:text-slate-400">Filament used</div>
				<div class="mt-1 text-2xl font-semibold tabular-nums">
					{t.grams >= 1000 ? `${(t.grams / 1000).toFixed(2)} kg` : grams(t.grams)}
				</div>
			</div>
			<div class={tile}>
				<div class="text-xs font-medium text-slate-500 dark:text-slate-400">Failed prints</div>
				<div class="mt-1 text-2xl font-semibold tabular-nums">{t.failed_prints}</div>
				{#if t.failed_grams}
					<div class="mt-0.5 {muted}">
						{grams(t.failed_grams)} wasted ({failedShare}%){#if costs(t.failed_costs)}&nbsp;· {costs(
								t.failed_costs
							)}{/if}
					</div>
				{/if}
			</div>
			<div class={tile}>
				<div class="text-xs font-medium text-slate-500 dark:text-slate-400">Filament cost</div>
				<div class="mt-1 text-2xl font-semibold tabular-nums">{costs(t.costs) || '–'}</div>
				{#if !costs(t.costs) && t.grams}
					<div class="mt-0.5 {muted}">Add purchase prices to spools to see it</div>
				{/if}
			</div>
			<div class={tile}>
				<div class="text-xs font-medium text-slate-500 dark:text-slate-400">Electricity cost</div>
				<div class="mt-1 text-2xl font-semibold tabular-nums">
					{t.power_cost != null && t.power_currency ? money(t.power_cost, t.power_currency) : '–'}
				</div>
				{#if t.power_cost != null && t.power_currency}
					<div class="mt-0.5 {muted}">Over {t.hours} h</div>
				{:else}
					<div class="mt-0.5 {muted}">
						<a href={resolve('/settings')} class="tap-pad underline">Set a rate per kWh</a> and your printers'
						watts to see it
					</div>
				{/if}
			</div>
			<div class={tile}>
				<div class="text-xs font-medium text-slate-500 dark:text-slate-400">Total cost</div>
				<div class="mt-1 text-2xl font-semibold tabular-nums">{costs(totalCosts) || '–'}</div>
				{#if costs(totalCosts)}
					<div class="mt-0.5 {muted}">Filament and electricity</div>
				{/if}
			</div>
		</div>

		<section class={card}>
			<div class="mb-3 flex flex-wrap items-baseline justify-between gap-2">
				<h2 class="font-semibold">Filament by month</h2>
				<div class="flex items-center gap-3 text-xs text-slate-600 dark:text-slate-300">
					<span class="flex items-center gap-1.5">
						<span class="size-3 rounded-sm bg-orange-600 dark:bg-orange-500" aria-hidden="true"
						></span> Printed
					</span>
					<span class="flex items-center gap-1.5">
						<span class="hatch size-3 rounded-sm bg-slate-500 dark:bg-slate-400" aria-hidden="true"
						></span> Failed (striped)
					</span>
				</div>
			</div>
			<p class="mb-2 h-5 text-sm tabular-nums" aria-live="polite">
				{#if hovered !== null}
					{@const m = usage.months[hovered]}
					<strong>{monthLabel(m.month, true)}</strong>: {grams(m.grams)} in {m.prints}
					{m.prints === 1 ? 'print' : 'prints'}{#if m.failed_grams}, {grams(m.failed_grams)} failed{/if}{#if costs(m.costs)}&nbsp;·
						{costs(m.costs)}{/if}
				{:else}
					<span class={muted}>Point at a month for its numbers.</span>
				{/if}
			</p>
			<div class="flex h-40 items-end gap-0.5 border-b border-slate-200 dark:border-slate-700">
				{#each usage.months as m, i (m.month)}
					{@const ok = m.grams - m.failed_grams}
					<button
						type="button"
						class="group flex h-full min-w-0 flex-1 flex-col justify-end rounded-t"
						aria-label="{monthLabel(m.month, true)}: {grams(m.grams)}, {grams(
							m.failed_grams
						)} failed"
						onmouseenter={() => (hovered = i)}
						onmouseleave={() => (hovered = null)}
						onfocus={() => (hovered = i)}
						onblur={() => (hovered = null)}
					>
						{#if m.failed_grams}
							<span
								class="hatch block w-full rounded-t bg-slate-500 group-hover:opacity-80 dark:bg-slate-400 {ok
									? 'mb-0.5'
									: ''}"
								style="height: {(m.failed_grams / top) * 100}%"
							></span>
						{/if}
						{#if ok > 0}
							<span
								class="block w-full bg-orange-600 group-hover:opacity-80 dark:bg-orange-500 {m.failed_grams
									? ''
									: 'rounded-t'}"
								style="height: {(ok / top) * 100}%"
							></span>
						{/if}
					</button>
				{/each}
			</div>
			<div class="mt-1 flex gap-0.5 {muted}" aria-hidden="true">
				{#each usage.months as m, i (m.month)}
					<span class="min-w-0 flex-1 truncate text-center">
						{usage.months.length <= 12 || i % 3 === 0 ? monthLabel(m.month) : ''}
					</span>
				{/each}
			</div>
			<details class="mt-3 text-sm">
				<summary class="tap-pad cursor-pointer {muted}">Show as a table</summary>
				<table class="mt-2 w-full text-left tabular-nums">
					<thead class={muted}>
						<tr>
							<th class="py-1 font-medium">Month</th>
							<th class="py-1 text-right font-medium">Prints</th>
							<th class="py-1 text-right font-medium">Used</th>
							<th class="py-1 text-right font-medium">Failed</th>
							<th class="py-1 text-right font-medium">Cost</th>
						</tr>
					</thead>
					<tbody>
						{#each usage.months.toReversed() as m (m.month)}
							<tr class="border-t border-slate-100 dark:border-slate-800">
								<td class="py-1">{monthLabel(m.month, true)}</td>
								<td class="py-1 text-right">{m.prints}</td>
								<td class="py-1 text-right">{grams(m.grams)}</td>
								<td class="py-1 text-right">{grams(m.failed_grams)}</td>
								<td class="py-1 text-right">{costs(m.costs) || '–'}</td>
							</tr>
						{/each}
					</tbody>
				</table>
			</details>
		</section>

		{#if !t.prints}
			<div
				class="rounded-2xl border-2 border-dashed border-slate-300 px-4 py-10 text-center dark:border-slate-700"
			>
				<p class="font-medium">No prints in this time yet.</p>
				<p class="mx-auto mt-1 max-w-md text-sm text-slate-500 dark:text-slate-400">
					Prints from a connected printer, the slicer script, or Log print on a spool show up here.
					<a href={resolve('/prints')} class="font-semibold text-orange-700 dark:text-orange-400">
						Go to Prints
					</a>
				</p>
			</div>
		{:else}
			<div class="grid gap-4 md:grid-cols-2">
				{@render ranking('By material', usage.by_material, 'Nothing yet.')}
				{@render ranking('By brand', usage.by_brand, 'Nothing yet.')}
				{@render ranking('By printer', usage.by_printer, 'Nothing yet.')}
				{@render ranking(
					'Projects',
					usage.top_projects,
					'Put prints in a project on the Prints page to see what each one took.',
					true
				)}
			</div>
		{/if}
	</div>
{/if}
