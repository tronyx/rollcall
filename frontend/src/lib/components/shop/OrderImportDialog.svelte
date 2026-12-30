<script lang="ts">
	// Adds orders from a file: another shop's export, or any CSV or JSON
	// file whose columns are matched up here. The server says which are
	// there already before anything is saved.
	import Modal from '#lib/components/Modal.svelte';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { OrdersImported, OrderStatus } from '#lib/api/types.ts';
	import { unsaved } from '#lib/state/unsaved.svelte.ts';
	import { dateOnly, money } from '#lib/util/format.ts';
	import {
		dayComesFirst,
		guessOrderColumns,
		guessSource,
		ORDER_COLUMNS,
		orderTotal,
		toOrders,
		type OrderColumn,
		type OrderMap
	} from '#lib/util/orderImport.ts';
	import { statusOf } from '#lib/util/orders.ts';
	import { readFile } from '#lib/util/tableFile.ts';

	let {
		open = $bindable(false),
		onimported
	}: {
		open: boolean;
		/** After orders were added. */
		onimported?: () => void;
	} = $props();

	let fileInput = $state<HTMLInputElement | null>(null);
	let headers = $state<string[]>([]);
	let source = $state<Record<string, string>[]>([]);
	let mapping = $state<OrderMap>({});
	/** Where the orders are from, which tells them apart next time. */
	let from = $state('');
	/** What an order is whose file doesn't say. */
	let otherwise = $state<OrderStatus>('confirmed');
	/** Picked when the dates could be read both ways. */
	let dayFirst = $state(false);
	let found = $state<OrdersImported | null>(null);
	let busy = $state(false);
	let error = $state<string | null>(null);
	let notice = $state<string | null>(null);
	// Only the newest check counts: an older one may answer after it.
	let checks = 0;

	const way = $derived(dayComesFirst(source, mapping));
	const read = $derived(toOrders(source, mapping, { dayFirst: way ?? dayFirst, otherwise }));
	const preview = $derived(read.orders.slice(0, 5));

	unsaved(() => open && source.length > 0 && !busy, 'the file import');

	async function choose(f: File | null) {
		reset(false);
		notice = null;
		if (!f) return;
		try {
			const file = readFile(f.name, await f.text());
			headers = file.headers;
			source = file.rows;
			mapping = guessOrderColumns(file.headers, file.rows);
			from = guessSource(file.headers);
		} catch {
			error = "That file isn't CSV or JSON Rollcall can read.";
			return;
		}
		if (!source.length) error = 'That file has no rows.';
		else await check();
	}

	/** Asks the server which would be added, saving nothing. */
	async function check() {
		const mine = ++checks;
		found = null;
		error = null;
		if (!read.orders.length || read.problems.length || !from.trim()) return;
		try {
			const said = await api.importOrders(from.trim(), read.orders, true);
			if (mine === checks) found = said;
		} catch (e) {
			if (mine === checks) error = e instanceof ApiError ? e.message : 'Could not check the file.';
		}
	}

	function match(column: OrderColumn, header: string) {
		mapping = { ...mapping, [column]: header || undefined };
		check();
	}

	const count = (n: number, one: string, many = `${one}s`) => `${n} ${n === 1 ? one : many}`;

	async function add() {
		busy = true;
		error = null;
		try {
			const said = await api.importOrders(from.trim(), read.orders, false);
			reset();
			notice = said.new_customers
				? `Added ${count(said.created, 'order')} and ${count(said.new_customers, 'customer')}.`
				: `Added ${count(said.created, 'order')}.`;
			onimported?.();
		} catch (e) {
			error = e instanceof ApiError ? e.message : 'Could not import the file.';
		} finally {
			busy = false;
		}
	}

	function reset(input = true) {
		checks++;
		headers = [];
		source = [];
		mapping = {};
		from = '';
		found = null;
		error = null;
		if (input && fileInput) fileInput.value = '';
	}

	function close() {
		open = false;
		reset();
		notice = null;
	}

	/** What it comes to, in the file's currency when it says one. */
	function sum(o: (typeof read.orders)[number]) {
		const currency = o.currency?.toUpperCase() ?? '';
		const total = orderTotal(o);
		return /^[A-Z]{3}$/.test(currency) ? money(total, currency) : total.toFixed(2);
	}
</script>

<Modal bind:open title="Import orders from a file" width="2xl" onclose={close}>
	<label class="block">
		<span class="field-label">CSV or JSON file</span>
		<input
			bind:this={fileInput}
			type="file"
			accept=".csv,.json,text/csv,application/json"
			onchange={(e) => choose(e.currentTarget.files?.[0] ?? null)}
			class="mt-1 block w-full text-sm file:mr-3 file:rounded-lg file:border-0 file:bg-white file:px-3 file:py-1.5 file:text-sm file:font-medium file:ring-1 file:ring-line-strong dark:file:bg-slate-800 dark:file:text-slate-100"
		/>
	</label>
	<p class="mt-2 text-xs text-slate-500 dark:text-slate-400">
		An export from another shop, or your own spreadsheet with a heading row. Rows with the same
		order number are one order with several items. Nothing is saved until you press Add. If any
		order has a problem, none is added.
	</p>
	{#if source.length}
		<div class="mt-3 grid gap-x-6 gap-y-3 sm:grid-cols-2">
			<label class="block text-sm">
				<span class="field-label">Where they're from</span>
				<input
					class="field mt-1 w-full"
					maxlength="200"
					placeholder="Shopify, Square, craft fair…"
					disabled={busy}
					bind:value={from}
					oninput={() => (found = null)}
					onchange={check}
				/>
				<span class="mt-1 block text-xs text-slate-500 dark:text-slate-400">
					Use the same name each time: an order already imported from there is left out.
				</span>
			</label>
			<label class="block text-sm">
				<span class="field-label">Status when the file doesn't say</span>
				<select class="field mt-1 w-full" disabled={busy} bind:value={otherwise} onchange={check}>
					{#each ['confirmed', 'shipped', 'completed', 'quote'] as const as s (s)}
						<option value={s}>{statusOf(s).label}</option>
					{/each}
				</select>
			</label>
			{#if way === null}
				<label class="block text-sm">
					<span class="field-label">Dates like 02/10/2026 are</span>
					<select
						class="field mt-1 w-full"
						disabled={busy}
						value={dayFirst ? 'day' : 'month'}
						onchange={(e) => {
							dayFirst = e.currentTarget.value === 'day';
							check();
						}}
					>
						<option value="month">February 10 (month first)</option>
						<option value="day">October 2 (day first)</option>
					</select>
				</label>
			{/if}
		</div>
		<p class="mt-4 text-sm">
			<span class="font-semibold">{count(source.length, 'row')}.</span>
			Check which of the file's columns is which.
		</p>
		{#each ORDER_COLUMNS as g (g.title)}
			<fieldset class="mt-3">
				<legend class="text-sm font-semibold">{g.title}</legend>
				<div class="mt-2 grid gap-x-6 gap-y-2 sm:grid-cols-2">
					{#each g.columns as m (m.column)}
						<label class="flex items-center justify-between gap-2 text-sm">
							<span>{m.label}</span>
							<select
								class="field w-44 py-1"
								disabled={busy}
								value={mapping[m.column] ?? ''}
								onchange={(e) => match(m.column, e.currentTarget.value)}
							>
								<option value="">Not in the file</option>
								{#each headers as h (h)}<option value={h}>{h}</option>{/each}
							</select>
						</label>
					{/each}
				</div>
			</fieldset>
		{/each}
		{#if preview.length}
			<div class="mt-4 overflow-x-auto">
				<table class="w-full text-left text-xs">
					<caption class="sr-only">The first orders in the file, as Rollcall reads them</caption>
					<thead class="text-slate-500 dark:text-slate-400">
						<tr>
							<th class="py-1 pr-2 font-medium">Number</th>
							<th class="py-1 pr-2 font-medium">Ordered</th>
							<th class="py-1 pr-2 font-medium">Customer</th>
							<th class="py-1 pr-2 font-medium">Items</th>
							<th class="py-1 pr-2 font-medium">Status</th>
							<th class="py-1 pr-2 font-medium">Paid</th>
							<th class="py-1 text-right font-medium">Total</th>
						</tr>
					</thead>
					<tbody>
						{#each preview as o, i (i)}
							<tr class="border-t border-slate-200 dark:border-line-strong">
								<td class="py-1 pr-2">{o.number ?? '—'}</td>
								<td class="py-1 pr-2 whitespace-nowrap">
									{o.ordered_on ? dateOnly(o.ordered_on) : 'Today'}
								</td>
								<td class="py-1 pr-2">{o.customer?.name ?? '—'}</td>
								<td class="py-1 pr-2">
									{o.items
										.map((l) =>
											l.quantity === 1 ? l.description : `${l.quantity} × ${l.description}`
										)
										.join(', ')}
								</td>
								<td class="py-1 pr-2">{statusOf(o.status ?? 'confirmed').label}</td>
								<td class="py-1 pr-2">{o.paid ? 'Yes' : 'No'}</td>
								<td class="py-1 text-right tabular-nums">{sum(o)}</td>
							</tr>
						{/each}
					</tbody>
				</table>
				{#if read.orders.length > preview.length}
					<p class="mt-1 text-xs text-slate-500 dark:text-slate-400">
						And {read.orders.length - preview.length} more.
					</p>
				{/if}
			</div>
		{:else}
			<p class="mt-3 text-sm text-amber-700 dark:text-amber-400">
				No row has an item or a total. Match one of those columns above.
			</p>
		{/if}
		<div class="mt-3 grid gap-2 text-sm text-amber-700 empty:hidden dark:text-amber-400">
			{#if preview.length && read.itemless}
				<p>
					{read.itemless === 1
						? '1 order has no items, and will be left out.'
						: `${read.itemless} orders have no items, and will be left out.`}
				</p>
			{/if}
			{#if read.unknown.length}
				<p>
					Rollcall doesn't know what {read.unknown
						.slice(0, 5)
						.map((w) => `“${w}”`)
						.join(', ')} means. As a status it becomes {statusOf(otherwise).label}, and under Paid
					it's taken as not paid.
				</p>
			{/if}
			{#if read.partly}
				<p>
					{read.partly === 1
						? '1 order was partly paid or partly refunded.'
						: `${read.partly} orders were partly paid or partly refunded.`}
					Partly refunded comes in as paid in full, and partly paid as not paid. Correct the payments
					on the order afterward.
				</p>
			{/if}
			{#if read.mismatched.length}
				<details>
					<summary class="cursor-pointer">
						{read.mismatched.length === 1
							? '1 order comes to a different total than the file says'
							: `${read.mismatched.length} orders come to a different total than the file says`}
					</summary>
					{#if read.taxInPrices}
						<p class="mt-1">
							Some prices seem to have the tax in them already. If so, set Tax to “Not in the file”.
						</p>
					{/if}
					<ul class="mt-1 max-h-40 list-disc overflow-y-auto pl-5">
						{#each read.mismatched as m, i (i)}
							<li>{m.number}: {m.ours.toFixed(2)}, and {m.theirs.toFixed(2)} in the file</li>
						{/each}
					</ul>
				</details>
			{/if}
			{#if preview.length && read.unnumbered}
				<p>
					{read.unnumbered === 1
						? '1 order has no number, so importing this file again would add it again.'
						: `${read.unnumbered} orders have no number, so importing this file again would add them again.`}
				</p>
			{/if}
		</div>
		{#if read.problems.length}
			<div class="mt-3 text-sm text-red-600 dark:text-red-400" role="alert">
				<p>Nothing can be added until these are right in the file, or their column is unmatched:</p>
				<ul class="mt-1 list-disc pl-5 break-words">
					{#each read.problems.slice(0, 5) as p, i (i)}<li>{p}</li>{/each}
				</ul>
				{#if read.problems.length > 5}<p>And {read.problems.length - 5} more.</p>{/if}
			</div>
		{:else if preview.length && !from.trim()}
			<p class="mt-3 text-sm">Say where the orders are from to go on.</p>
		{/if}
		{#if found?.skipped.length}
			<details class="mt-2 text-sm">
				<summary class="cursor-pointer">
					{found.skipped.length}
					{found.skipped.length === 1 ? 'is' : 'are'} already there and will be left out
				</summary>
				<ul class="mt-1 max-h-40 list-disc overflow-y-auto pl-5">
					{#each found.skipped as s (s.row)}<li>{s.number}</li>{/each}
				</ul>
			</details>
		{/if}
		{#if found?.new_customers}
			<p class="mt-2 text-sm">
				{found.new_customers === 1
					? '1 new customer will be added with them.'
					: `${found.new_customers} new customers will be added with them.`}
			</p>
		{/if}
		<div class="mt-3 flex flex-wrap gap-2">
			<button
				type="button"
				class="btn-primary px-3 py-1.5"
				disabled={busy || !found?.created}
				onclick={add}
			>
				{#if busy}Adding…{:else if found}Add {count(found.created, 'order')}{:else}Add orders{/if}
			</button>
			<button type="button" class="btn-outline px-3 py-1.5" disabled={busy} onclick={() => reset()}>
				Cancel
			</button>
		</div>
	{/if}
	{#if notice}
		<p class="mt-2 text-sm text-emerald-700 dark:text-emerald-400" role="status">{notice}</p>
		<div class="mt-3 flex justify-end">
			<button type="button" class="btn-primary px-3 py-1.5" onclick={close}>Done</button>
		</div>
	{/if}
	{#if error}
		<p class="mt-2 text-sm break-words text-red-600 dark:text-red-400" role="alert">{error}</p>
	{/if}
</Modal>
