<script lang="ts">
	import { api, ApiError } from '#lib/api/client.ts';

	let file = $state<File | null>(null);
	let fileInput = $state<HTMLInputElement | null>(null);
	let busy = $state(false);
	let error = $state<string | null>(null);
	let notice = $state<string | null>(null);

	async function importFile() {
		if (!file) return;
		busy = true;
		error = null;
		notice = null;
		try {
			const { created } = await api.importSpools(file);
			notice = `Added ${created} ${created === 1 ? 'spool' : 'spools'}.`;
			file = null;
			if (fileInput) fileInput.value = '';
		} catch (e) {
			error = e instanceof ApiError ? e.message : 'Could not import the file.';
		} finally {
			busy = false;
		}
	}

	const button =
		'inline-block rounded-lg px-3 py-1.5 text-sm font-medium ring-1 ring-slate-300 hover:bg-slate-50 disabled:opacity-50 dark:ring-slate-700 dark:hover:bg-slate-800';
	const primary =
		'rounded-lg bg-orange-700 px-3 py-1.5 text-sm font-semibold text-white disabled:opacity-50';
</script>

<h2 class="font-semibold">Spreadsheet</h2>
<p class="mt-1 text-xs text-slate-500 dark:text-slate-400">
	Your spools as a CSV file, for Excel, Numbers or Google Sheets. Spools shared with you aren't
	included.
</p>
<div class="mt-3">
	<a href={api.spoolsCsvUrl()} download class={button}>Download spools (CSV)</a>
</div>

<h3 class="mt-4 text-sm font-semibold">For HueForge</h3>
<p class="mt-1 text-xs text-slate-500 dark:text-slate-400">
	Your filaments in HueForge's filament library layout, to load into HueForge. Only filaments with a
	color and a TD value are in it, and not two-color ones; the ones you have in stock are marked as
	owned.
</p>
<div class="mt-2">
	<a href={api.hueforgeCsvUrl()} download class={button}>Download for HueForge (CSV)</a>
</div>

<div class="mt-4 rounded-xl bg-slate-50 p-3 dark:bg-slate-800/50">
	<label class="block">
		<span class="block text-xs font-medium text-slate-600 dark:text-slate-300">
			Add spools from a CSV file
		</span>
		<input
			bind:this={fileInput}
			type="file"
			accept=".csv,text/csv"
			onchange={(e) => {
				file = (e.currentTarget as HTMLInputElement).files?.[0] ?? null;
				error = null;
				notice = null;
			}}
			class="mt-1 block w-full text-sm file:mr-3 file:rounded-lg file:border-0 file:bg-white file:px-3 file:py-1.5 file:text-sm file:font-medium file:ring-1 file:ring-slate-300 dark:file:bg-slate-800 dark:file:text-slate-100 dark:file:ring-slate-700"
		/>
	</label>
	<p class="mt-2 text-xs text-slate-500 dark:text-slate-400">
		Use the same columns as the download. Each row needs <code>brand</code>,
		<code>material</code>, <code>color</code> and <code>initial_weight_g</code>; the rest can be
		empty. Locations you don't have yet are created. If any row has a problem, nothing is added.
	</p>
	{#if file}
		<button type="button" class="{primary} mt-2" disabled={busy} onclick={importFile}>
			{busy ? 'Adding…' : `Add the spools in ${file.name}`}
		</button>
	{/if}
</div>
{#if notice}<p class="mt-2 text-sm text-emerald-700 dark:text-emerald-400" role="status">
		{notice}
	</p>{/if}
{#if error}<p class="mt-2 text-sm break-words text-red-600 dark:text-red-400" role="alert">
		{error}
	</p>{/if}
