<script lang="ts">
	// The tax report: a period's sales and tax, one table per currency, with
	// the orders worth a look before filing and a CSV of every sale and
	// credit note. The sums are the server's (GET /orders/tax-report).
	import Notice from '#lib/components/Notice.svelte';
	import PageTitle from '#lib/components/PageTitle.svelte';
	import SalesTabs from '#lib/components/shop/SalesTabs.svelte';
	import { resolve } from '$app/paths';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { TaxReport } from '#lib/api/types.ts';
	import { dateOnly, localToday, money } from '#lib/util/format.ts';
	import {
		checkLabel,
		period,
		shift,
		taxReportCsv,
		untaxedLabel,
		type PeriodKind
	} from '#lib/util/taxReport.ts';

	let kind = $state<PeriodKind | 'dates'>('month');
	let from = $state(period('month', localToday()).from);
	let to = $state(period('month', localToday()).to);
	let report = $state<TaxReport | null>(null);
	let error = $state<string | null>(null);
	let asked = 0;

	async function load(f: string, t: string) {
		const mine = ++asked;
		error = null;
		try {
			const r = await api.taxReport(f, t);
			if (mine === asked) report = r;
		} catch (e) {
			if (mine === asked) error = e instanceof ApiError ? e.message : 'Could not load the report.';
		}
	}
	$effect(() => {
		if (from && to) void load(from, to);
	});

	function pick(k: PeriodKind | 'dates') {
		kind = k;
		if (k !== 'dates') ({ from, to } = period(k, from));
	}
	function step(by: number) {
		if (kind === 'dates') return;
		({ from, to } = period(kind, shift(kind, from, by)));
	}

	function download() {
		if (!report) return;
		const blob = new Blob([taxReportCsv(report)], { type: 'text/csv' });
		const url = URL.createObjectURL(blob);
		const a = document.createElement('a');
		a.href = url;
		a.download = `Tax report ${from} to ${to}.csv`;
		a.click();
		URL.revokeObjectURL(url);
	}

	const pct = (n: number) => `${+Number(n).toFixed(6)}%`;
	const muted = 'text-xs text-slate-500 dark:text-slate-400';
	const th = 'py-1.5 pr-3 text-left font-semibold';
	const td = 'py-1.5 pr-3';
	const num = 'py-1.5 text-right tabular-nums';
</script>

<svelte:head><title>Tax report · Rollcall</title></svelte:head>

<header class="mb-2 flex flex-wrap items-end justify-between gap-3">
	<PageTitle eyebrow="Shop" title="Tax report" />
	<button
		type="button"
		class="btn-outline"
		disabled={!report?.currencies.length}
		onclick={download}
	>
		Download CSV
	</button>
</header>
<SalesTabs on="tax" />

<div class="mb-4 flex flex-wrap items-end gap-2">
	<label class="block">
		<span class="field-label">Period</span>
		<select
			class="field mt-1"
			value={kind}
			onchange={(e) => pick((e.currentTarget as HTMLSelectElement).value as PeriodKind | 'dates')}
		>
			<option value="month">Month</option>
			<option value="quarter">Quarter</option>
			<option value="year">Year</option>
			<option value="dates">Dates</option>
		</select>
	</label>
	{#if kind === 'dates'}
		<label class="block">
			<span class="field-label">From</span>
			<input type="date" class="field mt-1" bind:value={from} />
		</label>
		<label class="block">
			<span class="field-label">To</span>
			<input type="date" class="field mt-1" bind:value={to} />
		</label>
	{:else}
		<button type="button" class="btn-outline" onclick={() => step(-1)}>Before</button>
		<button type="button" class="btn-outline" onclick={() => step(1)}>After</button>
	{/if}
	<p class="pb-2 text-sm">{dateOnly(from)} to {dateOnly(to)}</p>
</div>

<div class="mb-4">
	<Notice kind="info">
		Rollcall adds up tax with the rates and choices you enter. It doesn't know if they're right for
		you, and it isn't tax advice. Check them with your tax authority or an accountant before you
		file. Sales count on the day they were ordered, credit notes on their own day. Keep the CSV you
		file with: changing an old order changes its period.
	</Notice>
</div>

{#if error}<div class="mb-3"><Notice kind="error">{error}</Notice></div>{/if}

{#if !report}
	{#if !error}<p class="py-12 text-center text-slate-500 dark:text-slate-400">Loading…</p>{/if}
{:else if !report.currencies.length}
	<p class="py-12 text-center text-slate-500 dark:text-slate-400">
		No sales or credit notes in this period.
	</p>
{:else}
	<div class="space-y-6">
		{#each report.currencies as c (c.currency)}
			{@const m = (n: number) => money(n, c.currency)}
			<!-- Taken off: with a minus, unless there's nothing. -->
			{@const less = (n: number) => (n ? `−${m(n)}` : m(0))}
			{@const s = c.summary}
			<section class="space-y-4" aria-label={c.currency}>
				{#if report.currencies.length > 1}<h2 class="text-lg font-semibold">{c.currency}</h2>{/if}
				<div class="card">
					<h3 class="mb-2 font-semibold">Summary</h3>
					<dl class="max-w-md space-y-1 text-sm">
						<div class="flex justify-between">
							<dt>All sales, before tax ({s.orders} {s.orders === 1 ? 'order' : 'orders'})</dt>
							<dd class="tabular-nums">{m(s.sales)}</dd>
						</div>
						<div class="flex justify-between {muted}">
							<dt>Of it, shipping</dt>
							<dd class="tabular-nums">{m(s.shipping)}</dd>
						</div>
						<div class="flex justify-between">
							<dt>Less marketplace sales</dt>
							<dd class="tabular-nums">{less(s.marketplace_sales)}</dd>
						</div>
						<div class="flex justify-between">
							<dt>Less sales with no tax</dt>
							<dd class="tabular-nums">{less(s.untaxed_sales)}</dd>
						</div>
						<div
							class="flex justify-between border-t border-slate-200 pt-1 dark:border-line-strong"
						>
							<dt>Taxed sales</dt>
							<dd class="tabular-nums">{m(s.taxed_sales)}</dd>
						</div>
						<div class="flex justify-between">
							<dt>Tax collected</dt>
							<dd class="tabular-nums">{m(s.tax_collected)}</dd>
						</div>
						{#if s.tax_refunded || s.credited_sales}
							<div class="flex justify-between">
								<dt>Tax refunded on credit notes ({m(s.credited_sales)} of sales)</dt>
								<dd class="tabular-nums">{less(s.tax_refunded)}</dd>
							</div>
						{/if}
						<div
							class="flex justify-between border-t border-slate-200 pt-1 font-semibold dark:border-line-strong"
						>
							<dt>Tax you collected, to pay</dt>
							<dd class="tabular-nums">{m(s.tax_to_pay)}</dd>
						</div>
					</dl>
				</div>

				{#if c.places.length}
					<div class="card overflow-x-auto">
						<h3 class="mb-2 font-semibold">By place and tax</h3>
						<table class="w-full text-sm">
							<thead>
								<tr class="border-b border-slate-200 dark:border-line-strong">
									<th class={th}>Place</th>
									<th class={th}>Tax</th>
									<th class="{th} text-right">Taxed</th>
									<th class="{th} text-right">Tax</th>
									<th class="py-1.5 text-right font-semibold">Refunded</th>
								</tr>
							</thead>
							<tbody>
								{#each c.places as p, n (n)}
									<tr class="border-b border-slate-100 dark:border-line">
										<td class={td}>
											{[p.region, p.country].filter(Boolean).join(', ') || 'Not known'}
										</td>
										<td class={td}>{p.name}{p.rate != null ? ` (${pct(p.rate)})` : ''}</td>
										<td class="{num} pr-3">{m(p.taxed)}</td>
										<td class="{num} pr-3">{m(p.tax)}</td>
										<td class={num}>{p.refunded ? `−${m(p.refunded)}` : ''}</td>
									</tr>
								{/each}
							</tbody>
						</table>
					</div>
				{/if}

				{#if c.untaxed.length}
					<div class="card">
						<h3 class="mb-2 font-semibold">No tax</h3>
						<ul class="space-y-2 text-sm">
							{#each c.untaxed as u (u.reason)}
								<li>
									<div class="flex justify-between gap-2">
										<span>{untaxedLabel(u.reason)} ({u.orders})</span>
										<span class="tabular-nums">{m(u.sales)}</span>
									</div>
									{#if u.notes.length}<p class={muted}>{u.notes.join(' · ')}</p>{/if}
								</li>
							{/each}
						</ul>
					</div>
				{/if}

				{#if c.marketplaces.length}
					<div class="card">
						<h3 class="mb-2 font-semibold">Tax a marketplace collected</h3>
						<ul class="space-y-2 text-sm">
							{#each c.marketplaces as mk (mk.source)}
								<li>
									<div class="flex justify-between gap-2">
										<span>{mk.source} ({mk.orders})</span>
										<span class="tabular-nums">{m(mk.sales)} · tax {m(mk.tax)}</span>
									</div>
									<p class={muted}>{mk.source} says it collected this tax. Keep its own report.</p>
								</li>
							{/each}
						</ul>
					</div>
				{/if}

				{#if c.checks.length}
					<div class="card">
						<h3 class="mb-2 font-semibold">Check these</h3>
						<ul class="space-y-1 text-sm">
							{#each c.checks as k (k.order_id + k.why)}
								<li>
									<a href={resolve('/shop/orders/[id]', { id: k.order_id })} class="link-action">
										Order #{k.number}
									</a>
									<span class={muted}> · {checkLabel(k.why)}</span>
								</li>
							{/each}
						</ul>
					</div>
				{/if}
			</section>
		{/each}
	</div>
{/if}
