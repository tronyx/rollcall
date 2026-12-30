<script lang="ts">
	// Adds customers from a file: another shop's export, or any CSV or JSON
	// file whose columns are matched up here. The server says who is there
	// already before anything is saved.
	import Modal from '#lib/components/Modal.svelte';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { CustomersImported } from '#lib/api/types.ts';
	import { unsaved } from '#lib/state/unsaved.svelte.ts';
	import {
		CUSTOMER_COLUMNS,
		guessCustomerColumns,
		toCustomers,
		type CustomerColumn,
		type CustomerMap
	} from '#lib/util/customerImport.ts';
	import { readFile } from '#lib/util/tableFile.ts';

	let {
		open = $bindable(false),
		onimported
	}: {
		open: boolean;
		/** After customers were added. */
		onimported?: () => void;
	} = $props();

	let fileInput = $state<HTMLInputElement | null>(null);
	let headers = $state<string[]>([]);
	let source = $state<Record<string, string>[]>([]);
	let mapping = $state<CustomerMap>({});
	let found = $state<CustomersImported | null>(null);
	let busy = $state(false);
	let error = $state<string | null>(null);
	let notice = $state<string | null>(null);
	// Only the newest check counts: an older one may answer after it.
	let checks = 0;

	const read = $derived(toCustomers(source, mapping));
	const preview = $derived(read.customers.slice(0, 5));

	unsaved(() => open && source.length > 0 && !busy, 'the file import');

	async function choose(f: File | null) {
		reset(false);
		notice = null;
		if (!f) return;
		try {
			const file = readFile(f.name, await f.text());
			headers = file.headers;
			source = file.rows;
			mapping = guessCustomerColumns(file.headers);
		} catch {
			error = "That file isn't CSV or JSON Rollcall can read.";
			return;
		}
		if (!source.length) error = 'That file has no rows.';
		else await check();
	}

	/** Asks the server who would be added, saving nothing. */
	async function check() {
		const mine = ++checks;
		found = null;
		error = null;
		if (!read.customers.length) return;
		try {
			const said = await api.importCustomers(read.customers, true);
			if (mine === checks) found = said;
		} catch (e) {
			if (mine === checks) error = e instanceof ApiError ? e.message : 'Could not check the file.';
		}
	}

	function match(column: CustomerColumn, header: string) {
		mapping = { ...mapping, [column]: header || undefined };
		check();
	}

	async function add() {
		busy = true;
		error = null;
		try {
			const { created } = await api.importCustomers(read.customers, false);
			reset();
			notice = `Added ${created} ${created === 1 ? 'customer' : 'customers'}.`;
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
		found = null;
		error = null;
		if (input && fileInput) fileInput.value = '';
	}

	function close() {
		open = false;
		reset();
		notice = null;
	}

	function place(c: (typeof read.customers)[number]) {
		const a = c.addresses?.[0];
		return a ? [a.line1, a.city, a.region].filter(Boolean).join(', ') : '';
	}
</script>

<Modal bind:open title="Import customers from a file" width="2xl" onclose={close}>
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
		An export from another shop or address book, or your own spreadsheet with a heading row. Nothing
		is saved until you press Add. If any row has a problem, no one is added.
	</p>
	{#if source.length}
		<fieldset class="mt-3">
			<legend class="text-sm">
				<span class="font-semibold">{source.length} {source.length === 1 ? 'row' : 'rows'}.</span>
				Check which of the file's columns is which.
			</legend>
			<div class="mt-2 grid gap-x-6 gap-y-2 sm:grid-cols-2">
				{#each CUSTOMER_COLUMNS as m (m.column)}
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
		{#if preview.length}
			<div class="mt-3 overflow-x-auto">
				<table class="w-full text-left text-xs">
					<caption class="sr-only">The first customers in the file, as Rollcall reads them</caption>
					<thead class="text-slate-500 dark:text-slate-400">
						<tr>
							<th class="py-1 pr-2 font-medium">Name</th>
							<th class="py-1 pr-2 font-medium">Company</th>
							<th class="py-1 pr-2 font-medium">Email</th>
							<th class="py-1 pr-2 font-medium">Phone</th>
							<th class="py-1 pr-2 font-medium">Address</th>
						</tr>
					</thead>
					<tbody>
						{#each preview as c, i (i)}
							<tr class="border-t border-slate-200 dark:border-line-strong">
								<td class="py-1 pr-2">{c.name}</td>
								<td class="py-1 pr-2">{c.company ?? '—'}</td>
								<td class="py-1 pr-2">{c.email ?? '—'}</td>
								<td class="py-1 pr-2">{c.phone ?? '—'}</td>
								<td class="py-1 pr-2">{place(c) || '—'}</td>
							</tr>
						{/each}
					</tbody>
				</table>
				{#if read.customers.length > preview.length}
					<p class="mt-1 text-xs text-slate-500 dark:text-slate-400">
						And {read.customers.length - preview.length} more.
					</p>
				{/if}
			</div>
		{:else}
			<p class="mt-3 text-sm text-amber-700 dark:text-amber-400">
				No row has a name, a company or an email. Match one of those columns above.
			</p>
		{/if}
		{#if preview.length && read.nameless}
			<p class="mt-2 text-sm text-amber-700 dark:text-amber-400">
				{read.nameless}
				{read.nameless === 1 ? 'row has' : 'rows have'} no name, company or email, and will be left out.
			</p>
		{/if}
		{#if read.streetless}
			<p class="mt-2 text-sm text-amber-700 dark:text-amber-400">
				{read.streetless}
				{read.streetless === 1 ? 'address has' : 'addresses have'} no street, and will be left out. The
				customer is still added.
			</p>
		{/if}
		{#if found?.skipped.length}
			<details class="mt-2 text-sm">
				<summary class="cursor-pointer">
					{found.skipped.length}
					{found.skipped.length === 1 ? 'is' : 'are'} already there and will be left out
				</summary>
				<ul class="mt-1 max-h-40 list-disc overflow-y-auto pl-5">
					{#each found.skipped as s (s.row)}
						<li>
							{s.name}: the same {s.on === 'phone' ? 'name and phone' : s.on}{s.customer_id
								? ''
								: ' as one earlier in the file'}
						</li>
					{/each}
				</ul>
			</details>
		{/if}
		<div class="mt-3 flex flex-wrap gap-2">
			<button
				type="button"
				class="btn-primary px-3 py-1.5"
				disabled={busy || !found?.created}
				onclick={add}
			>
				{#if busy}Adding…{:else if found}Add {found.created}
					{found.created === 1 ? 'customer' : 'customers'}{:else}Add customers{/if}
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
