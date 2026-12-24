<script lang="ts">
	// What you paid for this filament before, from your own spools of it: a
	// line per currency and a row per purchase, to tell when a reorder is a good
	// deal. Currencies are never converted.
	import { onMount } from 'svelte';
	import { resolve } from '$app/paths';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { FilamentPrices, PricePoint } from '#lib/api/types.ts';
	import { onLiveChange } from '#lib/state/live.ts';
	import { dateOnly, money } from '#lib/util/format.ts';
	import { SvelteMap } from 'svelte/reactivity';

	let {
		filamentId,
		card,
		spoolId = '',
		stamp = ''
	}: {
		filamentId: string;
		card: string;
		/** The spool whose page this is: its purchase is marked, not linked. */
		spoolId?: string;
		/** Changes when the spool shown is saved, to read the prices again. */
		stamp?: string;
	} = $props();

	let prices = $state<FilamentPrices | null>(null);
	let loadError = $state<string | null>(null);
	// The newest purchases only, until asked for all.
	const FIRST = 10;
	let showAll = $state(false);
	const shown = $derived(showAll ? (prices?.points ?? []) : (prices?.points ?? []).slice(0, FIRST));

	async function load(id: string) {
		loadError = null;
		try {
			const got = await api.filamentPrices(id);
			if (id === filamentId) prices = got;
		} catch (e) {
			loadError = e instanceof ApiError ? e.message : 'Could not load the prices paid.';
		}
	}

	$effect(() => {
		void stamp;
		load(filamentId);
	});

	// A spool priced, or a price changed, in another tab.
	onMount(() => onLiveChange(['spools', 'filaments'], () => load(filamentId)));

	/** Where each purchase sits on a chart 100 wide and 30 tall, oldest on the left, by date. */
	function place(points: PricePoint[]): { p: PricePoint; x: number; y: number }[] {
		const old = [...points].reverse();
		if (old.length < 2) return [];
		const days = old.map((p) => Date.parse(p.date));
		const first = days[0];
		const spanDays = days[days.length - 1] - first;
		const values = old.map((p) => p.price_per_kg);
		const lo = Math.min(...values);
		const span = Math.max(...values) - lo;
		return old.map((p, i) => ({
			p,
			x: spanDays > 0 ? ((days[i] - first) / spanDays) * 100 : (i / (old.length - 1)) * 100,
			// All one price: a flat line across the middle.
			y: span > 0 ? 28 - ((p.price_per_kg - lo) / span) * 26 : 15
		}));
	}

	/** "Mar 12, 2026: $19.99 per kg", what a dot says. */
	const says = (p: PricePoint) =>
		`${dateOnly(p.date)}: ${money(p.price_per_kg, p.currency)} per kg${p.lowest ? ' (lowest)' : ''}`;

	const charts = $derived(
		(prices?.currencies ?? []).map((c) => {
			const dots = place((prices?.points ?? []).filter((p) => p.currency === c.currency));
			return {
				...c,
				dots,
				// "0,28 50,10 100,2"
				line: dots.map((d) => `${d.x.toFixed(2)},${d.y.toFixed(2)}`).join(' ')
			};
		})
	);

	// The dot pointed at, else the one focused, else the one tapped: its date
	// and price show under its chart. Held by spool id and looked up in the
	// prices shown, so a reload never shows a price that was changed.
	let hovered = $state<string | null>(null);
	let focused = $state<string | null>(null);
	let tapped = $state<string | null>(null);
	const active = $derived.by(() => {
		const id = hovered ?? focused ?? tapped;
		return id ? (prices?.points.find((p) => p.spool_id === id) ?? null) : null;
	});

	// One Tab stop per chart: the arrow keys move between its dots. By
	// currency, the dot that takes the focus (the newest, to start with).
	const roving = new SvelteMap<string, number>();
	const stop = (currency: string, count: number) =>
		Math.min(roving.get(currency) ?? count - 1, count - 1);

	function key(e: KeyboardEvent, currency: string, i: number, count: number) {
		const to =
			e.key === 'ArrowRight' || e.key === 'ArrowUp'
				? Math.min(i + 1, count - 1)
				: e.key === 'ArrowLeft' || e.key === 'ArrowDown'
					? Math.max(i - 1, 0)
					: e.key === 'Home'
						? 0
						: e.key === 'End'
							? count - 1
							: null;
		if (to === null) return;
		e.preventDefault();
		roving.set(currency, to);
		const group = (e.currentTarget as HTMLElement).parentElement;
		group?.querySelectorAll<HTMLButtonElement>('button[data-dot]')[to]?.focus();
	}
</script>

<section class={card}>
	<h2 class="mb-2 font-semibold">Prices paid</h2>
	{#if loadError}
		<p class="text-sm text-red-600 dark:text-red-400">{loadError}</p>
	{:else if !prices}
		<p class="text-sm text-slate-500 dark:text-slate-400">Loading…</p>
	{:else if !prices.points.length}
		<p class="text-sm text-slate-600 dark:text-slate-400">No prices yet.</p>
	{:else}
		<p class="mb-2 text-xs text-slate-500 dark:text-slate-400">
			From your spools of this filament, used up ones too. Free spools and gifts are left out. The
			average is by weight: all you paid over all the kilos you bought.
		</p>
		<div class="space-y-3">
			{#each charts as c (c.currency)}
				<div>
					<p class="text-sm">
						<span class="font-medium">{c.currency}</span>
						<span class="text-slate-600 dark:text-slate-400">
							· Lowest {money(c.lowest, c.currency)} · Average (by weight) {money(
								c.average,
								c.currency
							)} · Latest
							{money(c.latest, c.currency)}
						</span>
					</p>
					{#if c.line}
						<!-- The dots are buttons over the line, so they stay round however wide the
							 chart is drawn. The chart is one Tab stop; the arrow keys go from dot to dot. -->
						<div
							class="relative my-2 h-12"
							role="group"
							aria-label="Purchases in {c.currency}, oldest first"
						>
							<svg
								viewBox="0 0 100 30"
								preserveAspectRatio="none"
								class="h-full w-full text-accent-600 dark:text-accent-400"
								role="img"
								aria-label="Price per kg over time in {c.currency}, from {money(
									c.lowest,
									c.currency
								)} to the latest {money(c.latest, c.currency)}"
							>
								<polyline
									points={c.line}
									fill="none"
									stroke="currentColor"
									stroke-width="2"
									vector-effect="non-scaling-stroke"
								/>
							</svg>
							{#each c.dots as d, i (d.p.spool_id)}
								<!-- A 24 px button, easy to tap, around a 12 px dot. -->
								<button
									type="button"
									data-dot
									class="group absolute flex size-6 -translate-x-1/2 -translate-y-1/2 items-center justify-center rounded-full"
									style="left: {d.x}%; top: {(d.y / 30) * 100}%"
									tabindex={i === stop(c.currency, c.dots.length) ? 0 : -1}
									aria-label={says(d.p)}
									data-lowest={d.p.lowest || undefined}
									onpointerenter={() => (hovered = d.p.spool_id)}
									onpointerleave={() => (hovered = null)}
									onfocus={() => {
										focused = d.p.spool_id;
										roving.set(c.currency, i);
									}}
									onblur={() => {
										focused = null;
										tapped = null;
									}}
									onclick={() => (tapped = d.p.spool_id)}
									onkeydown={(e) => key(e, c.currency, i, c.dots.length)}
								>
									<span
										class="size-3 rounded-full ring-2 ring-white transition-transform group-hover:scale-150 group-focus-visible:scale-150 motion-reduce:transition-none dark:ring-slate-900 {d
											.p.lowest
											? 'bg-emerald-500 dark:bg-emerald-400'
											: 'bg-accent-600 dark:bg-accent-400'}"
									></span>
								</button>
							{/each}
						</div>
						<p class="min-h-4 text-xs text-slate-600 tabular-nums dark:text-slate-400">
							{#if active && active.currency === c.currency}
								{says(active)}
							{:else}
								<span class="text-slate-500 dark:text-slate-400">
									Point at or tap a dot for its date and price. With a keyboard, Tab to the chart
									and use the arrow keys.
								</span>
							{/if}
						</p>
					{/if}
				</div>
			{/each}
		</div>
		<div class="mt-3 overflow-x-auto">
			<table class="w-full text-sm">
				<thead>
					<tr class="text-left text-xs text-slate-500 dark:text-slate-400">
						<th class="py-1 pr-2 font-medium">Date</th>
						<th class="py-1 pr-2 font-medium">Price/kg</th>
						<th class="py-1 pr-2 font-medium">Paid</th>
						<th class="py-1 font-medium">Discounted</th>
					</tr>
				</thead>
				<tbody class="divide-y divide-slate-100 dark:divide-line-soft">
					{#each shown as p (p.spool_id)}
						<tr class="align-top">
							<td class="py-1.5 pr-2">
								{#if spoolId && p.spool_ids.includes(spoolId)}
									{dateOnly(p.date)}
									<span class="block text-xs font-medium">This spool</span>
								{:else}
									<a href={resolve('/spools/[id]', { id: p.spool_id })} class="link-action">
										{dateOnly(p.date)}
									</a>
								{/if}
								{#if p.undated}
									<span class="block text-xs text-slate-500 dark:text-slate-400">
										Added (no purchase date)
									</span>
								{/if}
								{#if p.vendor}
									<span class="block text-xs text-slate-500 dark:text-slate-400">{p.vendor}</span>
								{/if}
							</td>
							<td class="py-1.5 pr-2 tabular-nums">
								{money(p.price_per_kg, p.currency)}
								{#if p.lowest}
									<span
										class="ml-1 rounded-full bg-emerald-100 px-1.5 py-0.5 text-xs font-medium text-emerald-800 dark:bg-emerald-900/40 dark:text-emerald-300"
									>
										Lowest
									</span>
								{/if}
							</td>
							<td class="py-1.5 pr-2 tabular-nums">
								{money(p.price_paid, p.currency)}
								{#if p.spool_count > 1}
									<span class="block text-xs text-slate-500 dark:text-slate-400">
										for {p.spool_count} rolls
									</span>
								{/if}
							</td>
							<td class="py-1.5">
								{#if p.discounted}
									Yes{#if p.discount_note}
										<span class="block text-xs text-slate-500 dark:text-slate-400">
											{p.discount_note}
										</span>
									{/if}
								{:else}
									<span class="text-slate-400">—</span>
								{/if}
							</td>
						</tr>
					{/each}
				</tbody>
			</table>
		</div>
		{#if !showAll && prices.points.length > FIRST}
			<button type="button" class="mt-2 text-sm link-action" onclick={() => (showAll = true)}>
				Show all {prices.points.length}
			</button>
		{/if}
	{/if}
</section>
