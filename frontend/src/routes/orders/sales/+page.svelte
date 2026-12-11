<script lang="ts">
	// What your orders came to: sold, made, best sellers, customers and where
	// they sold, over a range of months.
	import Notice from '#lib/components/Notice.svelte';
	import { resolve } from '$app/paths';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { Order } from '#lib/api/types.ts';
	import { onLiveChange } from '#lib/state/live.ts';
	import { money } from '#lib/util/format.ts';
	import { orderStats, type Sale } from '#lib/util/orderStats.ts';
	import { onMount } from 'svelte';

	const RANGES = [3, 6, 12, 24, 0];
	let months = $state(12);
	let orders = $state<Order[] | null>(null);
	let error = $state<string | null>(null);
	let hovered = $state<number | null>(null);

	async function load() {
		try {
			orders = await api.orders({});
		} catch (e) {
			error = e instanceof ApiError ? e.message : 'Could not load your orders.';
		}
	}
	onMount(() => {
		void load();
		return onLiveChange(['orders'], () => void load());
	});

	const s = $derived(orders ? orderStats(orders, months) : null);
	const top = $derived(Math.max(1, ...(s?.months.map((m) => m.amount) ?? [])));
	const m$ = (n: number) => money(n, s?.currency ?? 'USD');

	/** "Nov" or "November 2025". */
	function monthLabel(m: string, long = false): string {
		const [y, mo] = m.split('-').map(Number);
		return new Date(y, mo - 1, 1).toLocaleDateString(
			undefined,
			long ? { month: 'long', year: 'numeric' } : { month: 'short' }
		);
	}

	const tile =
		'rounded-xl bg-white p-3 shadow-sm ring-1 ring-slate-200 dark:bg-slate-900 dark:ring-slate-800';
	const muted = 'text-xs text-slate-500 dark:text-slate-400';
</script>

<svelte:head><title>Sales · Rollcall</title></svelte:head>

{#snippet ranking(title: string, rows: Sale[], by: 'amount' | 'pieces', empty: string)}
	{@const max = Math.max(1, ...rows.map((r) => r[by]))}
	<section class="card">
		<h2 class="mb-3 font-semibold">{title}</h2>
		{#if rows.length}
			<ul class="space-y-2.5">
				{#each rows.slice(0, 10) as r (r.key)}
					<li>
						<div class="flex items-baseline justify-between gap-2 text-sm">
							<span class="min-w-0 truncate font-medium">{r.label}</span>
							<span class="shrink-0 tabular-nums">
								{by === 'pieces' ? `${r.pieces} sold` : m$(r.amount)}
								<span class={muted}>
									· {by === 'pieces' ? m$(r.amount) : `${r.pieces} pcs`} · {r.orders}
									{r.orders === 1 ? 'order' : 'orders'}
								</span>
							</span>
						</div>
						<div
							class="mt-1 h-2 overflow-hidden rounded-full bg-slate-100 dark:bg-slate-800"
							aria-hidden="true"
						>
							<div
								class="h-2 rounded-full bg-orange-600 dark:bg-orange-500"
								style="width: {Math.max(2, (r[by] / max) * 100)}%"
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

<p class="mb-2 text-sm">
	<a href={resolve('/orders')} class="link-action tap-pad inline-block">← Orders</a>
</p>
<header class="mb-4 flex flex-wrap items-center justify-between gap-3">
	<h1 class="text-xl font-bold tracking-tight">Sales</h1>
	<div class="flex flex-wrap gap-1" role="group" aria-label="How far back">
		{#each RANGES as r (r)}
			<button
				type="button"
				aria-pressed={months === r}
				onclick={() => (months = r)}
				class="rounded-full px-3 py-1.5 text-sm font-medium whitespace-nowrap {months === r
					? 'bg-orange-700 text-white'
					: 'text-slate-700 ring-1 ring-slate-300 hover:bg-slate-50 dark:text-slate-200 dark:ring-slate-700 dark:hover:bg-slate-800'}"
			>
				{#if r}{r}&nbsp;<span class="sm:hidden">mo</span><span class="hidden sm:inline">
						months
					</span>{:else}All{/if}
			</button>
		{/each}
	</div>
</header>

{#if error}<div class="mb-3"><Notice kind="error">{error}</Notice></div>{/if}

{#if !s}
	{#if !error}<p class="py-12 text-center text-slate-500 dark:text-slate-400">Loading…</p>{/if}
{:else}
	<div class="space-y-4">
		<div class="grid grid-cols-2 gap-2 sm:grid-cols-3 sm:gap-3">
			<div class={tile}>
				<div class="text-xs font-medium text-slate-500 dark:text-slate-400">Sold</div>
				<div class="mt-1 text-2xl font-semibold tabular-nums">{m$(s.sold)}</div>
				<div class="mt-0.5 {muted}">
					{s.orders}
					{s.orders === 1 ? 'order' : 'orders'}{#if s.unpaid}, {m$(s.unpaid)} not paid yet{/if}
				</div>
			</div>
			<div class={tile}>
				<div class="text-xs font-medium text-slate-500 dark:text-slate-400">Profit</div>
				<div class="mt-1 text-2xl font-semibold tabular-nums">
					{s.madeOrders ? m$(s.made) : '–'}
				</div>
				<div class="mt-0.5 {muted}">
					{#if s.madeOrders}
						on {s.madeOrders} of {s.orders}
						{s.orders === 1 ? 'order' : 'orders'}, the ones with prints counted, after filament and
						power
					{:else}
						Count prints toward orders to see it
					{/if}
				</div>
			</div>
			<div class={tile}>
				<div class="text-xs font-medium text-slate-500 dark:text-slate-400">Pieces sold</div>
				<div class="mt-1 text-2xl font-semibold tabular-nums">{s.pieces}</div>
				<div class="mt-0.5 {muted}">items {m$(s.items)} after discounts</div>
			</div>
			<div class={tile}>
				<div class="text-xs font-medium text-slate-500 dark:text-slate-400">Average order</div>
				<div class="mt-1 text-2xl font-semibold tabular-nums">{m$(s.average)}</div>
				<div class="mt-0.5 {muted}">shipping and tax included</div>
			</div>
			<a href="{resolve('/orders')}?view=open" class="{tile} hover:shadow-md">
				<div class="text-xs font-medium text-slate-500 dark:text-slate-400">Open now</div>
				<div class="mt-1 text-2xl font-semibold tabular-nums">{s.open}</div>
				<div class="mt-0.5 {muted}">confirmed, printing or ready</div>
			</a>
			<a href="{resolve('/orders')}?view=quotes" class="{tile} hover:shadow-md">
				<div class="text-xs font-medium text-slate-500 dark:text-slate-400">Quotes waiting</div>
				<div class="mt-1 text-2xl font-semibold tabular-nums">{s.quotes}</div>
				<div class="mt-0.5 {muted}">{s.quotes ? `worth ${m$(s.quoteValue)}` : 'none out'}</div>
			</a>
		</div>

		{#if Object.keys(s.others).length}
			<p class="text-sm text-slate-600 dark:text-slate-300">
				Amounts are in {s.currency}. Orders in
				{Object.entries(s.others)
					.map(([c, n]) => `${c} (${n})`)
					.join(', ')} are counted but not added in.
			</p>
		{/if}

		<section class="card">
			<h2 class="mb-1 font-semibold">Sold by month</h2>
			<p class="mb-2 h-5 text-sm tabular-nums" aria-live="polite">
				{#if hovered !== null}
					{@const m = s.months[hovered]}
					<strong>{monthLabel(m.month, true)}</strong>: {m$(m.amount)} from {m.orders}
					{m.orders === 1 ? 'order' : 'orders'}
				{:else}
					<span class={muted}>Point at a month for its numbers.</span>
				{/if}
			</p>
			<div class="flex h-40 items-end gap-0.5 border-b border-slate-200 dark:border-slate-700">
				{#each s.months as m, i (m.month)}
					<button
						type="button"
						class="group flex h-full min-w-0 flex-1 flex-col justify-end rounded-t"
						aria-label="{monthLabel(m.month, true)}: {m$(m.amount)} from {m.orders} orders"
						onmouseenter={() => (hovered = i)}
						onmouseleave={() => (hovered = null)}
						onfocus={() => (hovered = i)}
						onblur={() => (hovered = null)}
					>
						{#if m.amount > 0}
							<span
								class="block w-full rounded-t bg-orange-600 group-hover:opacity-80 dark:bg-orange-500"
								style="height: {(m.amount / top) * 100}%"
							></span>
						{/if}
					</button>
				{/each}
			</div>
			<div class="mt-1 flex gap-0.5 {muted}" aria-hidden="true">
				{#each s.months as m, i (m.month)}
					<span class="min-w-0 flex-1 truncate text-center">
						{s.months.length <= 12 || i % 3 === 0 ? monthLabel(m.month) : ''}
					</span>
				{/each}
			</div>
			<details class="mt-3 text-sm">
				<summary class="tap-pad cursor-pointer {muted}">Show as a table</summary>
				<table class="mt-2 w-full text-left tabular-nums">
					<thead class={muted}>
						<tr>
							<th class="py-1 font-medium">Month</th>
							<th class="py-1 text-right font-medium">Orders</th>
							<th class="py-1 text-right font-medium">Sold</th>
						</tr>
					</thead>
					<tbody>
						{#each s.months.toReversed() as m (m.month)}
							<tr class="border-t border-slate-100 dark:border-slate-800">
								<td class="py-1">{monthLabel(m.month, true)}</td>
								<td class="py-1 text-right">{m.orders}</td>
								<td class="py-1 text-right">{m$(m.amount)}</td>
							</tr>
						{/each}
					</tbody>
				</table>
			</details>
		</section>

		{#if !s.orders}
			<div
				class="rounded-2xl border-2 border-dashed border-slate-300 px-4 py-10 text-center dark:border-slate-700"
			>
				<p class="font-medium">No orders sold in this time yet.</p>
				<p class="mx-auto mt-1 max-w-md text-sm text-slate-500 dark:text-slate-400">
					An order counts once it's confirmed. Quotes and cancelled orders are left out.
				</p>
			</div>
		{:else}
			<div class="grid gap-4 md:grid-cols-2">
				{@render ranking('Best sellers', s.byItem, 'pieces', 'Nothing yet.')}
				{@render ranking('Top customers', s.byCustomer, 'amount', 'Nothing yet.')}
				{@render ranking('Where it sold', s.bySource, 'amount', 'Nothing yet.')}
			</div>
		{/if}
	</div>
{/if}
