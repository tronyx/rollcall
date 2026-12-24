<script lang="ts">
	import PageTitle from '#lib/components/PageTitle.svelte';
	import Notice from '#lib/components/Notice.svelte';
	import SlicerAccuracyCard from '#lib/components/SlicerAccuracyCard.svelte';
	import { inventoryCard, shareImage } from '#lib/util/shareCard.ts';
	import { resolve } from '$app/paths';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { SlicerAccuracy, UsageGroup, UsageStats } from '#lib/api/types.ts';
	import { onLiveChange } from '#lib/state/live.ts';
	import { costs as listCosts, dateOnly, grams, money } from '#lib/util/format.ts';
	import { powerLine, recordRows } from '#lib/util/records.ts';
	import { failureLabel, successRate } from '#lib/util/failure.ts';
	import { onMount } from 'svelte';

	/** What a ranking card shows beyond its bars. */
	interface RankingOptions {
		/** Names link to their project's prints. */
		link?: boolean;
		/** Show the success rate when some prints failed. */
		rate?: boolean;
		/** Show each row's electricity. */
		power?: boolean;
	}

	const RANGES = [3, 6, 12, 24];
	let months = $state(12);
	let usage = $state<UsageStats | null>(null);
	let accuracy = $state<SlicerAccuracy | null>(null);
	let loading = $state(true);
	let error = $state<string | null>(null);
	// Which month bar the pointer or keyboard is on, for its numbers.
	let hovered = $state<number | null>(null);

	async function load() {
		try {
			// The accuracy card is left out if it can't load; the rest still shows.
			const [u, a] = await Promise.all([
				api.usage(months),
				api.slicerAccuracy(months).catch(() => null)
			]);
			usage = u;
			accuracy = a;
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

	const top = $derived(Math.max(1, ...(usage?.months.map((m) => m.grams + m.other_grams) ?? [])));
	/** Two sets of costs together, per currency. */
	function addCosts(a: Record<string, number>, b: Record<string, number>): Record<string, number> {
		const out: Record<string, number> = { ...a };
		for (const [cur, v] of Object.entries(b)) {
			out[cur] = Math.round(((out[cur] ?? 0) + v) * 100) / 100;
		}
		return out;
	}
	// Where there are exchange rates, the totals come added up in your
	// currency, with only currencies that have no rate apart.
	const home = $derived(usage?.totals.home ?? null);
	/** Amounts in several currencies, yours first. */
	const costs = (c: Record<string, number>) => listCosts(c, home?.currency);
	/** What the prints took and what left spools some other way, per currency. */
	const filamentCosts = $derived(
		home?.filament ?? addCosts(usage?.totals.costs ?? {}, usage?.totals.other_costs ?? {})
	);
	const failedCosts = $derived(home?.failed ?? usage?.totals.failed_costs ?? {});
	const otherCosts = $derived(home?.other ?? usage?.totals.other_costs ?? {});
	/** Filament and electricity together, per currency. */
	const totalCosts = $derived.by(() => {
		if (home) return home.total;
		const out: Record<string, number> = { ...filamentCosts };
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

	const tile = 'stat-tile';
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

{#snippet ranking(
	title: string,
	groups: UsageGroup[],
	empty: string,
	{ link = false, rate = false, power = false }: RankingOptions = {}
)}
	{@const max = Math.max(1, ...groups.map((g) => g.grams + g.other_grams))}
	<section class="card">
		<h2 class="stat-label mb-3">{title}</h2>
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
								{grams(g.grams + g.other_grams)}
								<span class={muted}>
									· {g.prints}
									{g.prints === 1 ? 'print' : 'prints'}{#if rate && g.failed_prints}&nbsp;· {successRate(
											g.prints,
											g.failed_prints
										)}% succeeded{/if}{#if costs(addCosts(g.costs, g.other_costs))}&nbsp;·
										{costs(addCosts(g.costs, g.other_costs))}{/if}
								</span>
							</span>
						</div>
						{#if g.other_grams}
							<p class="text-right {muted}">{grams(g.other_grams)} of it other use</p>
						{/if}
						{#if power && powerLine(g)}
							<p class="text-right {muted}">{powerLine(g)}</p>
						{/if}
						<!-- Printed, then other use, as shares of the longest bar. -->
						<div
							class="mt-1 flex h-2 gap-px overflow-hidden rounded-full bg-slate-100 dark:bg-slate-800"
							aria-hidden="true"
						>
							{#if g.grams}
								<div
									class="h-2 bg-accent-600 dark:bg-accent-500"
									style="width: {Math.max(2, (g.grams / max) * 100)}%"
								></div>
							{/if}
							{#if g.other_grams}
								<div
									class="h-2 bg-slate-400 dark:bg-slate-500"
									style="width: {Math.max(2, (g.other_grams / max) * 100)}%"
								></div>
							{/if}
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
	<PageTitle eyebrow="Your printing" title="Stats" />
	<a
		href={resolve('/activity')}
		class="tap-pad text-sm font-semibold text-accent-700 sm:hidden dark:text-accent-400"
	>
		Activity →
	</a>
	<button
		type="button"
		onclick={shareStock}
		disabled={sharing}
		class="btn-outline font-semibold text-slate-700 dark:text-slate-200"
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
				class="pill-tab whitespace-nowrap {months === r ? 'pill-tab-on' : ''}"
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
	{@const used = t.grams + t.other_grams}
	{@const records = recordRows(usage.records, (id) => resolve('/models/[id]', { id }))}
	<div class="space-y-4">
		{#if t.pending_prints}
			<Notice kind="warning" href={resolve('/prints') + '?pending'}>
				{t.pending_prints === 1 ? '1 print needs' : `${t.pending_prints} prints need`} a spool picked
				before it counts here. Pick →
			</Notice>
		{/if}

		<div class="grid grid-cols-2 gap-2 sm:grid-cols-3 sm:gap-3">
			<div class={tile}>
				<div class="stat-label">Prints</div>
				<div class="stat-value">{t.prints}</div>
				{#if t.hours}
					<div class="mt-0.5 {muted}">{t.hours} h printing</div>
				{/if}
			</div>
			<div class={tile}>
				<div class="stat-label">Filament used</div>
				<div class="stat-value">
					{used >= 1000 ? `${(used / 1000).toFixed(2)} kg` : grams(used)}
				</div>
				{#if t.other_grams}
					<div class="mt-0.5 {muted}">
						{grams(t.grams)} in prints · {grams(t.other_grams)} other use
					</div>
				{/if}
			</div>
			<div class={tile}>
				<div class="stat-label">Failed prints</div>
				<div class="stat-value">{t.failed_prints}</div>
				{#if t.failed_grams}
					<div class="mt-0.5 {muted}">
						{grams(t.failed_grams)} wasted ({failedShare}%){#if costs(failedCosts)}&nbsp;· {costs(
								failedCosts
							)}{/if}
					</div>
				{/if}
			</div>
			<div class={tile}>
				<div class="stat-label">Filament cost</div>
				<div class="stat-value">{costs(filamentCosts) || '–'}</div>
				{#if !costs(filamentCosts) && used}
					<div class="mt-0.5 {muted}">Add purchase prices to spools to see it</div>
				{:else if costs(otherCosts)}
					<div class="mt-0.5 {muted}">{costs(otherCosts)} of it other use</div>
				{/if}
			</div>
			<div class={tile}>
				<div class="stat-label">Electricity cost</div>
				<div class="stat-value">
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
				<div class="stat-label">Total cost</div>
				<div class="stat-value">{costs(totalCosts) || '–'}</div>
				{#if costs(totalCosts)}
					<div class="mt-0.5 {muted}">Filament and electricity</div>
				{/if}
				{#if home}
					<div class="mt-0.5 {muted}" title="At the exchange rates of {dateOnly(home.rates_date)}">
						Includes {home.converted.join(', ')} converted
					</div>
				{/if}
			</div>
		</div>

		{#if t.other_grams}
			<p class="text-sm text-slate-600 dark:text-slate-300">
				<strong>Other use</strong> is filament that left a spool without a logged print: a weigh-in that
				came out lighter, a quick deduct, a new remaining weight, or a scale reading. What a print took
				from the same spool in the same month is not counted twice.
			</p>
		{/if}

		{#if records.length}
			<section class="card">
				<div class="mb-3 flex flex-wrap items-baseline justify-between gap-2">
					<h2 class="stat-label">Records</h2>
					<span class={muted}>Successful prints</span>
				</div>
				<dl class="space-y-2.5">
					{#each records as r (r.label)}
						<!-- The label, with its detail on the right; the name below. -->
						<div class="grid grid-cols-[minmax(0,1fr)_auto] items-baseline gap-x-3 text-sm">
							<dt class={muted}>{r.label}</dt>
							<dd class="text-right tabular-nums">{r.detail}</dd>
							<dd class="col-span-2 min-w-0">
								{#if r.href}
									<a
										href={r.href}
										title={r.name}
										class="block truncate font-medium hover:underline"
									>
										{r.name}
									</a>
								{:else}
									<span title={r.name} class="block truncate font-medium">{r.name}</span>
								{/if}
							</dd>
						</div>
					{/each}
				</dl>
			</section>
		{/if}

		<section class="card">
			<div class="mb-3 flex flex-wrap items-baseline justify-between gap-2">
				<h2 class="stat-label">Filament by month</h2>
				<div class="flex items-center gap-3 text-xs text-slate-600 dark:text-slate-300">
					<span class="flex items-center gap-1.5">
						<span class="size-3 rounded-sm bg-accent-600 dark:bg-accent-500" aria-hidden="true"
						></span> Printed
					</span>
					<span class="flex items-center gap-1.5">
						<span class="hatch size-3 rounded-sm bg-slate-500 dark:bg-slate-400" aria-hidden="true"
						></span> Failed (striped)
					</span>
					<span class="flex items-center gap-1.5">
						<span class="size-3 rounded-sm bg-slate-400 dark:bg-slate-500" aria-hidden="true"
						></span> Other use
					</span>
				</div>
			</div>
			<p class="mb-2 h-5 text-sm tabular-nums" aria-live="polite">
				{#if hovered !== null}
					{@const m = usage.months[hovered]}
					<strong>{monthLabel(m.month, true)}</strong>: {grams(m.grams)} in {m.prints}
					{m.prints === 1 ? 'print' : 'prints'}{#if m.failed_grams}, {grams(m.failed_grams)} failed{/if}{#if m.other_grams},
						{grams(m.other_grams)} other use{/if}{#if costs(addCosts(m.costs, m.other_costs))}&nbsp;·
						{costs(addCosts(m.costs, m.other_costs))}{/if}
				{:else}
					<span class={muted}>Point at a month for its numbers.</span>
				{/if}
			</p>
			<div class="flex h-40 items-end gap-0.5 border-b border-slate-200 dark:border-line-strong">
				{#each usage.months as m, i (m.month)}
					{@const ok = m.grams - m.failed_grams}
					<button
						type="button"
						class="group flex h-full min-w-0 flex-1 flex-col justify-end rounded-t"
						aria-label="{monthLabel(m.month, true)}: {grams(m.grams)} printed, {grams(
							m.failed_grams
						)} failed, {grams(m.other_grams)} other use"
						onmouseenter={() => (hovered = i)}
						onmouseleave={() => (hovered = null)}
						onfocus={() => (hovered = i)}
						onblur={() => (hovered = null)}
					>
						{#if m.other_grams}
							<span
								class="block w-full rounded-t bg-slate-400 group-hover:opacity-80 dark:bg-slate-500 {m.grams
									? 'mb-0.5'
									: ''}"
								style="height: {(m.other_grams / top) * 100}%"
							></span>
						{/if}
						{#if m.failed_grams}
							<span
								class="hatch block w-full bg-slate-500 group-hover:opacity-80 dark:bg-slate-400 {m.other_grams
									? ''
									: 'rounded-t'} {ok ? 'mb-0.5' : ''}"
								style="height: {(m.failed_grams / top) * 100}%"
							></span>
						{/if}
						{#if ok > 0}
							<span
								class="block w-full bg-accent-600 group-hover:opacity-80 dark:bg-accent-500 {m.failed_grams ||
								m.other_grams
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
							<th class="py-1 text-right font-medium">Printed</th>
							<th class="py-1 text-right font-medium">Failed</th>
							<th class="py-1 text-right font-medium">Other use</th>
							<th class="py-1 text-right font-medium">Cost</th>
						</tr>
					</thead>
					<tbody>
						{#each usage.months.toReversed() as m (m.month)}
							<tr class="border-t border-slate-100 dark:border-line-soft">
								<td class="py-1">{monthLabel(m.month, true)}</td>
								<td class="py-1 text-right">{m.prints}</td>
								<td class="py-1 text-right">{grams(m.grams)}</td>
								<td class="py-1 text-right">{grams(m.failed_grams)}</td>
								<td class="py-1 text-right">{grams(m.other_grams)}</td>
								<td class="py-1 text-right">{costs(addCosts(m.costs, m.other_costs)) || '–'}</td>
							</tr>
						{/each}
					</tbody>
				</table>
			</details>
		</section>

		{#if !t.prints && !t.other_grams}
			<div
				class="rounded-2xl border-2 border-dashed border-slate-300 px-4 py-10 text-center dark:border-line-strong"
			>
				<p class="font-medium">No prints in this time yet.</p>
				<p class="mx-auto mt-1 max-w-md text-sm text-slate-500 dark:text-slate-400">
					Prints from a connected printer, the slicer script, or Log print on a spool show up here.
					<a href={resolve('/prints')} class="font-semibold text-accent-700 dark:text-accent-400">
						Go to Prints
					</a>
				</p>
			</div>
		{:else}
			<div class="grid gap-4 md:grid-cols-2">
				{@render ranking('By material', usage.by_material, 'Nothing yet.')}
				{@render ranking('By brand', usage.by_brand, 'Nothing yet.')}
				{@render ranking('By printer', usage.by_printer, 'Nothing yet.', {
					rate: true,
					power: true
				})}
				{@render ranking(
					'Projects',
					usage.top_projects,
					'Put prints in a project on the Prints page to see what each one took.',
					{ link: true }
				)}
				{#if usage.failure_reasons.length}
					{@const most = Math.max(1, ...usage.failure_reasons.map((r) => r.prints))}
					<section class="card">
						<h2 class="stat-label mb-3">Why prints failed</h2>
						<ul class="space-y-2.5">
							{#each usage.failure_reasons as r (r.reason ?? '')}
								<li>
									<div class="flex items-baseline justify-between gap-2 text-sm">
										<span class="min-w-0 truncate font-medium {r.reason ? '' : muted}">
											{failureLabel(r.reason)}
										</span>
										<span class="shrink-0 tabular-nums">
											{r.prints}
											{r.prints === 1 ? 'print' : 'prints'}
											<span class={muted}>· {grams(r.grams)}</span>
										</span>
									</div>
									<div
										class="mt-1 h-2 overflow-hidden rounded-full bg-slate-100 dark:bg-slate-800"
										aria-hidden="true"
									>
										<div
											class="h-2 bg-slate-600 dark:bg-slate-400"
											style="width: {Math.max(2, (r.prints / most) * 100)}%"
										></div>
									</div>
								</li>
							{/each}
						</ul>
						<p class="mt-3 {muted}">Pick a reason under a failed print on the Prints page.</p>
					</section>
				{/if}
			</div>
		{/if}

		{#if accuracy?.rows}
			<SlicerAccuracyCard report={accuracy} />
		{/if}
	</div>
{/if}
