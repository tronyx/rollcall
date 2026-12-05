<script lang="ts">
	// How far ahead the reorder list warns, and how long what you're using
	// lasts at the pace you use it. Yours alone, like the reorder list.
	import { api, ApiError } from '#lib/api/client.ts';
	import type { ReorderOutlook, StockForecast } from '#lib/api/types.ts';
	import { forecastWords } from '#lib/util/care.ts';
	import ColorSwatch from './ColorSwatch.svelte';
	import { onMount } from 'svelte';

	let outlook = $state<ReorderOutlook | null>(null);
	let days = $state<number | null>(14);
	let busy = $state(false);
	let saved = $state(false);
	let error = $state<string | null>(null);

	async function load() {
		outlook = await api.reorderOutlook().catch(() => outlook);
	}

	onMount(async () => {
		await load();
		if (outlook) days = outlook.days_ahead;
	});

	async function save(e: SubmitEvent) {
		e.preventDefault();
		busy = true;
		saved = false;
		error = null;
		try {
			const r = await api.setReorderDaysAhead(Math.round(Number(days) || 0));
			days = r.days_ahead;
			saved = true;
			await load();
		} catch (err) {
			error = err instanceof ApiError ? err.message : "Couldn't save it.";
		} finally {
			busy = false;
		}
	}

	async function setSkipped(f: StockForecast, skip: boolean) {
		busy = true;
		error = null;
		try {
			await api.skipReorder(f.filament_id, skip);
			await load();
		} catch (err) {
			error = err instanceof ApiError ? err.message : "Couldn't change it.";
		} finally {
			busy = false;
		}
	}

	const input =
		'mt-1 w-full rounded-lg border-0 bg-white px-3 py-2 text-sm shadow-sm ring-1 ring-slate-300 focus:ring-2 focus:ring-orange-500 dark:bg-slate-800 dark:ring-slate-700';
	const label = 'block text-xs font-medium text-slate-600 dark:text-slate-300';
	const hint = 'text-xs text-slate-500 dark:text-slate-400';
	const link = 'tap-pad shrink-0 text-sm font-semibold text-orange-700 dark:text-orange-400';
</script>

<h2 class="mb-2 font-semibold">Reorder suggestions</h2>
<form onsubmit={save} class="flex flex-wrap items-end gap-3">
	<label class="w-56">
		<span class={label}>Warn me this many days ahead</span>
		<input
			type="number"
			inputmode="numeric"
			min="0"
			max="365"
			step="1"
			required
			bind:value={days}
			class={input}
		/>
	</label>
	<button
		type="submit"
		disabled={busy}
		class="rounded-lg bg-orange-700 px-4 py-2 text-sm font-semibold text-white disabled:opacity-50"
	>
		Save
	</button>
	{#if saved}
		<span class="py-2 text-sm text-emerald-700 dark:text-emerald-400" role="status">Saved.</span>
	{/if}
</form>
<p class="mt-2 {hint}">
	Rollcall works out how many grams a day you use of each filament from the last 30 and 90 days,
	with the last 30 counting double. A filament that would run out within this many days goes on the
	reorder list on the Spools page, next to the ones with fewer spools left than you keep. Set it to
	0 to go by the spool count only.
</p>
{#if error}<p class="mt-2 text-sm text-red-600 dark:text-red-400" role="alert">{error}</p>{/if}

{#if outlook?.filaments.length}
	<h3 class="mt-4 text-sm font-semibold">What you're using</h3>
	<ul class="mt-1 divide-y divide-slate-100 dark:divide-slate-800">
		{#each outlook.filaments as f (f.filament_id)}
			<li class="flex flex-wrap items-center gap-x-2 gap-y-0.5 py-2 text-sm">
				<ColorSwatch hex={f.color_hex} size="xs" />
				<span class="min-w-0 flex-1 truncate">{f.name}</span>
				<button
					type="button"
					class={link}
					disabled={busy}
					aria-pressed={!f.skipped}
					onclick={() => setSkipped(f, !f.skipped)}
				>
					{f.skipped ? 'Suggest again' : "Don't suggest"}
				</button>
				<span class="w-full pl-6 {hint}">
					{forecastWords(f)}{f.skipped ? ' · not suggested' : ''}
				</span>
			</li>
		{/each}
	</ul>
	{#if outlook.materials.length}
		<p class="mt-2 {hint}">
			All colours together:
			{#each outlook.materials as m, i (m.material_code)}
				{i ? '; ' : ''}{m.material_code}
				{forecastWords(m)}
			{/each}.
		</p>
	{/if}
{:else if outlook}
	<p class="mt-3 {hint}">
		Nothing to forecast yet. Once prints or weigh-ins take filament off a spool, how long it lasts
		shows here.
	</p>
{/if}
