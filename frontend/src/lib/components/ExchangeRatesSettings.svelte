<script lang="ts">
	import { unsaved } from '#lib/state/unsaved.svelte.ts';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { ExchangeRates } from '#lib/api/types.ts';
	import { dateOnly, dateTime } from '#lib/util/format.ts';
	import { onMount } from 'svelte';
	const uid = $props.id();

	let saved = $state<ExchangeRates | null>(null);
	let fetchOn = $state(true);
	// What is typed in each currency's box: '' uses the bank's rate.
	let typed = $state<Record<string, string>>({});

	let busy = $state(false);
	let error = $state<string | null>(null);
	let notice = $state<string | null>(null);

	const message = (e: unknown, fallback: string) => (e instanceof ApiError ? e.message : fallback);

	function show(r: ExchangeRates) {
		saved = r;
		fetchOn = r.fetch;
		typed = Object.fromEntries(r.rates.map((x) => [x.currency, x.manual?.toString() ?? '']));
	}

	onMount(async () => {
		try {
			show(await api.exchangeRates());
		} catch (e) {
			error = message(e, 'Could not load the exchange rates.');
		}
	});

	// The currencies in use, and any with a typed rate. EUR is what every
	// rate is against, so it needs none.
	const rows = $derived.by(() => {
		if (!saved) return [];
		const codes = new Set(saved.in_use);
		for (const r of saved.rates) if (r.manual != null) codes.add(r.currency);
		codes.delete('EUR');
		return [...codes].sort().map((currency) => ({
			currency,
			rate: saved?.rates.find((r) => r.currency === currency) ?? null
		}));
	});

	/** The typed rates that differ from what is saved: a number, or null to take one away. */
	const changes = $derived.by(() => {
		const out: Record<string, number | string | null> = {};
		for (const { currency, rate } of rows) {
			const now = (typed[currency] ?? '').trim();
			const was = rate?.manual?.toString() ?? '';
			if (now === was) continue;
			out[currency] = now === '' ? null : now;
		}
		return out;
	});
	const changed = $derived(!!saved && (fetchOn !== saved.fetch || Object.keys(changes).length > 0));
	unsaved(() => changed, 'the exchange rates');

	// The day of the newest bank rate, and how many days ago that is, so
	// rates that stopped coming are plain to see.
	const bankDate = $derived(
		saved?.rates
			.map((r) => r.fetched_date)
			.filter((d): d is string => !!d)
			.sort()
			.at(-1) ?? null
	);
	const bankAge = $derived.by(() => {
		if (!bankDate) return 0;
		const [y, m, d] = bankDate.split('-').map(Number);
		return Math.floor((Date.now() - new Date(y, m - 1, d).getTime()) / 86_400_000);
	});

	/** Fetches the bank's rates now; typing in progress is kept. */
	async function fetchNow() {
		busy = true;
		error = null;
		notice = null;
		try {
			saved = await api.fetchExchangeRates();
			notice = 'Fetched.';
		} catch (err) {
			error = message(err, 'Could not fetch the rates.');
		} finally {
			busy = false;
		}
	}

	async function save(e: SubmitEvent) {
		e.preventDefault();
		if (!saved) return;
		const manual: Record<string, number | null> = {};
		for (const [currency, v] of Object.entries(changes)) {
			if (v === null) {
				manual[currency] = null;
				continue;
			}
			const n = Number(String(v).replace(',', '.'));
			if (!Number.isFinite(n) || n < 0.000001) {
				error = `The rate for ${currency} must be a number more than 0, at least 0.000001.`;
				return;
			}
			manual[currency] = n;
		}
		busy = true;
		error = null;
		notice = null;
		try {
			show(await api.saveExchangeRates({ fetch: fetchOn, manual }));
			notice = 'Saved.';
		} catch (err) {
			error = message(err, 'Could not save.');
		} finally {
			busy = false;
		}
	}
</script>

<h2 class="font-semibold">Exchange rates</h2>
<p class="mt-1 text-xs text-slate-500 dark:text-slate-400">
	Totals with prices in several currencies, like the Value tile and the Stats page, are added up in
	each account's default currency. Prices you entered never change. Rollcall fetches the European
	Central Bank's rates once a day from api.frankfurter.dev. It sends nothing about you or your
	spools. A rate you type wins over the bank's.
</p>

{#if saved}
	<form onsubmit={save} class="mt-3 space-y-4">
		<label class="flex items-center gap-2 text-sm">
			<input type="checkbox" bind:checked={fetchOn} class="h-4 w-4" />
			Fetch rates once a day
		</label>
		<p class="text-sm">
			{#if bankDate}
				<span class={bankAge > 7 ? 'font-semibold text-amber-700 dark:text-amber-400' : ''}>
					Bank rates from {dateOnly(bankDate)}{bankAge > 7 ? `, ${bankAge} days ago` : ''}.
				</span>
			{:else}
				No bank rates yet.
			{/if}
			<span class="text-xs text-slate-500 dark:text-slate-400">
				{#if saved.fetched_at}
					Last fetched {dateTime(saved.fetched_at)}.
				{/if}
				{#if !fetchOn}
					With the fetch off, the bank rates fetched so far stay in use, with their date. Rates you
					type win.
				{/if}
			</span>
		</p>
		<div>
			<button
				type="button"
				onclick={fetchNow}
				disabled={busy || !saved.fetch}
				class="rounded-lg px-3 py-1.5 text-sm font-medium ring-1 ring-line-strong disabled:opacity-60"
			>
				Fetch now
			</button>
		</div>

		{#if rows.length}
			<table class="w-full text-sm">
				<thead>
					<tr class="text-left text-xs text-slate-500 dark:text-slate-400">
						<th class="py-1 font-medium">1 EUR buys</th>
						<th class="py-1 font-medium">Bank's rate</th>
						<th class="py-1 font-medium">Your rate</th>
					</tr>
				</thead>
				<tbody>
					{#each rows as { currency, rate } (currency)}
						<tr class="border-t border-line">
							<td class="py-1.5 font-medium">{currency}</td>
							<td class="py-1.5 tabular-nums">
								{#if rate?.fetched != null}
									{rate.fetched}
									<span class="text-xs text-slate-500 dark:text-slate-400">
										· {dateOnly(rate.fetched_date)}
									</span>
								{:else}
									<span class="text-slate-500 dark:text-slate-400">None</span>
								{/if}
							</td>
							<td class="py-1.5">
								<label for="{uid}-{currency}" class="sr-only">Your rate for {currency}</label>
								<input
									id="{uid}-{currency}"
									type="text"
									inputmode="decimal"
									autocomplete="off"
									placeholder={rate?.fetched != null ? 'The bank’s' : ''}
									bind:value={typed[currency]}
									class="field w-28"
								/>
							</td>
						</tr>
					{/each}
				</tbody>
			</table>
			<p class="text-xs text-slate-500 dark:text-slate-400">
				Leave your rate empty to use the bank's. A currency with no rate is listed apart in totals.
			</p>
		{/if}

		<div class="flex flex-wrap gap-2">
			<button type="submit" disabled={busy || !changed} class="btn-primary px-3 py-1.5">
				Save
			</button>
		</div>
	</form>
{/if}
<p class="mt-3 text-xs text-slate-500 dark:text-slate-400">
	Exchange rates: Frankfurter (frankfurter.dev)
</p>
{#if notice}<p class="mt-2 text-sm text-emerald-700 dark:text-emerald-400" role="status">
		{notice}
	</p>{/if}
{#if error}<p class="mt-2 text-sm text-red-600 dark:text-red-400" role="alert">{error}</p>{/if}
