<script lang="ts">
	// Adds spools from a file: Rollcall's own CSV, an export from Spoolman or
	// OctoPrint's SpoolManager, or any CSV or JSON file whose columns are
	// matched up here. Opened from Add spool and the empty inventory.
	import Modal from '#lib/components/Modal.svelte';
	import { unsaved } from '#lib/state/unsaved.svelte.ts';
	import { api, ApiError } from '#lib/api/client.ts';
	import {
		convert,
		detect,
		FORMAT_NAMES,
		guessMapping,
		MAPPABLE,
		missing,
		REQUIRED,
		toCsv,
		type Column,
		type Format
	} from '#lib/util/spoolImport.ts';
	import { readFile } from '#lib/util/tableFile.ts';

	let {
		open = $bindable(false),
		onImported
	}: {
		open: boolean;
		/** After spools were added, with how many. */
		onImported?: (created: number) => void;
	} = $props();

	let file = $state<File | null>(null);
	let fileInput = $state<HTMLInputElement | null>(null);
	let busy = $state(false);
	let error = $state<string | null>(null);
	let notice = $state<string | null>(null);
	// The file as read, which app it came from, and which of its columns
	// is which, for a file from somewhere else.
	let headers = $state<string[]>([]);
	let source = $state<Record<string, string>[]>([]);
	let format = $state<Format>('rollcall');
	let mapping = $state<Partial<Record<Column, string>>>({});

	const rows = $derived(convert(format, source, mapping));
	const lacking = $derived(rows.filter((r) => missing(r).length).length);
	const preview = $derived(rows.slice(0, 5));

	async function choose(f: File | null) {
		file = f;
		error = null;
		notice = null;
		headers = [];
		source = [];
		if (!f) return;
		try {
			const read = readFile(f.name, await f.text());
			headers = read.headers;
			source = read.rows;
			format = detect(read.headers);
			mapping = format === 'other' ? guessMapping(read.headers) : {};
		} catch {
			error = "That file isn't CSV or JSON Rollcall can read.";
			file = null;
		}
	}

	unsaved(() => open && !!file && !busy, 'the file import');

	function close() {
		open = false;
		reset();
		error = null;
		notice = null;
	}

	function reset() {
		file = null;
		headers = [];
		source = [];
		if (fileInput) fileInput.value = '';
	}

	async function importFile() {
		if (!file) return;
		busy = true;
		error = null;
		notice = null;
		try {
			// Rollcall's own file goes as it is; others go as Rollcall's
			// columns. Either way the server checks every row.
			const body = format === 'rollcall' ? file : new Blob([toCsv(rows)], { type: 'text/csv' });
			const { created } = await api.importSpools(body);
			notice = `Added ${created} ${created === 1 ? 'spool' : 'spools'}.`;
			reset();
			onImported?.(created);
		} catch (e) {
			error = e instanceof ApiError ? e.message : 'Could not import the file.';
		} finally {
			busy = false;
		}
	}
</script>

<Modal bind:open title="Import spools from a file" width="2xl" onclose={close}>
	<div>
		<label class="block">
			<span class="field-label">CSV or JSON file</span>
			<input
				bind:this={fileInput}
				type="file"
				accept=".csv,.json,text/csv,application/json"
				onchange={(e) => choose((e.currentTarget as HTMLInputElement).files?.[0] ?? null)}
				class="mt-1 block w-full text-sm file:mr-3 file:rounded-lg file:border-0 file:bg-white file:px-3 file:py-1.5 file:text-sm file:font-medium file:ring-1 file:ring-line-strong dark:file:bg-slate-800 dark:file:text-slate-100"
			/>
		</label>
		<p class="mt-2 text-xs text-slate-500 dark:text-slate-400">
			A Spoolman export (CSV or JSON), an export from OctoPrint's SpoolManager, a spools CSV
			downloaded from Rollcall, or any other CSV or JSON file, whose columns you match up here.
			Locations you don't have yet are created. If any row has a problem, nothing is added.
		</p>
		{#if file && source.length}
			<p class="mt-3 text-sm" role="status">
				<span class="font-semibold">{FORMAT_NAMES[format]}</span>, with {source.length}
				{source.length === 1 ? 'row' : 'rows'}.
			</p>
			{#if format === 'other'}
				<fieldset class="mt-2">
					<legend class="text-xs text-slate-500 dark:text-slate-400">
						Which of the file's columns is which. Brand, material, color name and filament weight
						new are needed.
					</legend>
					<div class="mt-2 grid gap-2 sm:grid-cols-2">
						{#each MAPPABLE as m (m.column)}
							<label class="flex items-center justify-between gap-2 text-sm">
								<span>
									{m.label}{#if REQUIRED.includes(m.column)}<span
											class="text-red-600 dark:text-red-400"
											aria-label="needed"
										>
											*
										</span>{/if}
								</span>
								<select
									class="field w-44 py-1"
									value={mapping[m.column] ?? ''}
									onchange={(e) =>
										(mapping = {
											...mapping,
											[m.column]: (e.currentTarget as HTMLSelectElement).value || undefined
										})}
								>
									<option value="">Not in the file</option>
									{#each headers as h (h)}<option value={h}>{h}</option>{/each}
								</select>
							</label>
						{/each}
					</div>
				</fieldset>
			{/if}
			{#if format !== 'rollcall' && preview.length}
				<div class="mt-3 overflow-x-auto">
					<table class="w-full text-left text-xs">
						<caption class="sr-only">The first spools in the file, as Rollcall reads them</caption>
						<thead class="text-slate-500 dark:text-slate-400">
							<tr>
								<th class="py-1 pr-2 font-medium">Brand</th>
								<th class="py-1 pr-2 font-medium">Material</th>
								<th class="py-1 pr-2 font-medium">Color</th>
								<th class="py-1 pr-2 font-medium">Weight</th>
								<th class="py-1 pr-2 font-medium">Status</th>
							</tr>
						</thead>
						<tbody>
							{#each preview as r, i (i)}
								<tr class="border-t border-slate-200 dark:border-line-strong">
									<td class="py-1 pr-2">{r.brand ?? '—'}</td>
									<td class="py-1 pr-2">{r.material ?? '—'}</td>
									<td class="py-1 pr-2">
										<span class="inline-flex items-center gap-1.5">
											{#if r.color_hex}<span
													class="size-3 rounded-full ring-1 ring-black/10"
													style:background-color={r.color_hex}
													aria-hidden="true"
												></span>{/if}
											{r.color ?? '—'}
										</span>
									</td>
									<td class="py-1 pr-2">
										{#if r.initial_weight_g}{r.remaining_weight_g ?? r.initial_weight_g} of {r.initial_weight_g}
											g{:else}—{/if}
									</td>
									<td class="py-1 pr-2">{r.status ?? 'sealed'}</td>
								</tr>
							{/each}
						</tbody>
					</table>
					{#if rows.length > preview.length}
						<p class="mt-1 text-xs text-slate-500 dark:text-slate-400">
							And {rows.length - preview.length} more.
						</p>
					{/if}
				</div>
			{/if}
			{#if format !== 'rollcall' && lacking}
				<p class="mt-2 text-sm text-amber-700 dark:text-amber-400">
					{lacking} of {rows.length}
					{rows.length === 1 ? 'spool lacks' : 'spools lack'} a brand, material, color or weight.
					{format === 'other'
						? 'Match those columns above, or fill them in in the file.'
						: 'Fill them in in the file.'}
				</p>
			{/if}
			<div class="mt-2 flex flex-wrap gap-2">
				<button
					type="button"
					class="btn-primary px-3 py-1.5"
					disabled={busy || !rows.length || (format !== 'rollcall' && lacking > 0)}
					onclick={importFile}
				>
					{busy
						? 'Adding…'
						: format === 'rollcall'
							? `Add the spools in ${file.name}`
							: `Add ${rows.length} ${rows.length === 1 ? 'spool' : 'spools'}`}
				</button>
				<button type="button" class="btn-outline px-3 py-1.5" disabled={busy} onclick={reset}>
					Cancel
				</button>
			</div>
		{/if}
	</div>
	{#if notice}<p class="mt-2 text-sm text-emerald-700 dark:text-emerald-400" role="status">
			{notice}
		</p>{/if}
	{#if error}<p class="mt-2 text-sm break-words text-red-600 dark:text-red-400" role="alert">
			{error}
		</p>{/if}
	{#if notice && !file}
		<div class="mt-3 flex justify-end">
			<button type="button" class="btn-primary px-3 py-1.5" onclick={close}>Done</button>
		</div>
	{/if}
</Modal>
