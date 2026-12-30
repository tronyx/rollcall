<script lang="ts">
	// The orders and the money of a period as CSV, for a spreadsheet or
	// whoever does the books.
	import { api } from '#lib/api/client.ts';
	import { localToday } from '#lib/util/format.ts';
	import { period } from '#lib/util/taxReport.ts';

	// This year, until other days are picked.
	const year = period('year', localToday());
	let from = $state(year.from);
	let to = $state(year.to);
	// As the server has it: at most five years.
	const problem = $derived.by(() => {
		if (!from || !to) return 'Pick both dates.';
		if (from > to) return 'The period ends before it starts.';
		if (Date.parse(to) - Date.parse(from) > 366 * 5 * 86_400_000)
			return 'Pick at most five years at a time.';
		return null;
	});
	const muted = 'text-xs text-slate-500 dark:text-slate-400';
</script>

<section class="card mt-4" aria-labelledby="downloads">
	<h2 id="downloads" class="mb-3 font-semibold">Download for a spreadsheet</h2>
	<div class="flex flex-wrap gap-2">
		<label class="block">
			<span class="field-label">From</span>
			<input type="date" class="field mt-1" bind:value={from} />
		</label>
		<label class="block">
			<span class="field-label">To</span>
			<input type="date" class="field mt-1" bind:value={to} />
		</label>
	</div>
	{#if problem}
		<p class="mt-3 text-sm text-red-700 dark:text-red-300" role="alert">{problem}</p>
	{:else}
		<div class="mt-3 grid gap-3 sm:grid-cols-2">
			<div>
				<a href={api.ordersCsvUrl(from, to)} download class="btn-outline">Orders CSV</a>
				<p class="mt-1.5 {muted}">
					Orders placed in these dates, a row for each item, with their costs and profit. Quotes and
					cancelled orders are left out.
				</p>
			</div>
			<div>
				<a href={api.paymentsCsvUrl(from, to)} download class="btn-outline">Payments CSV</a>
				<p class="mt-1.5 {muted}">
					Payments and refunds made in these dates, with the fee on each. Voided ones are left out.
				</p>
			</div>
		</div>
	{/if}
</section>
