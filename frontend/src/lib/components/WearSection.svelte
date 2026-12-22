<script lang="ts">
	// In an item's dialog: what it has printed while on its printer, the
	// limits after which it should be replaced, and starting over when it was.
	import { changed, unsaved } from '#lib/state/unsaved.svelte.ts';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { Equipment, Wear } from '#lib/api/types.ts';
	import { wearLine } from '#lib/util/care.ts';
	import { dateTime, dayOf, fromLocalInput, toLocalInput } from '#lib/util/format.ts';
	import ConfirmInline from './ConfirmInline.svelte';
	import { untrack } from 'svelte';
	import Help from './Help.svelte';
	const uid = $props.id();

	let {
		item,
		wear,
		onchanged
	}: {
		item: Equipment;
		/** Undefined for an item that has never been on a printer and has no limits. */
		wear: Wear | undefined;
		onchanged: (w: Wear) => void;
	} = $props();

	let hours = $state<number | null>(null);
	let total = $state<number | null>(null);
	let abrasive = $state<number | null>(null);
	let since = $state('');
	let busy = $state(false);
	let saved = $state(false);
	let confirming = $state(false);
	let error = $state<string | null>(null);

	// The form follows what is saved: on opening, and after each save.
	$effect(() => {
		const w = wear;
		untrack(() => {
			hours = w?.replace_after_hours ?? null;
			total = w?.replace_after_g ?? null;
			abrasive = w?.replace_after_abrasive_g ?? null;
			since = w?.installed_since ? toLocalInput(w.installed_since) : '';
		});
	});

	unsaved(
		() =>
			changed(
				{ hours, total, abrasive, since },
				{
					hours: wear?.replace_after_hours ?? null,
					total: wear?.replace_after_g ?? null,
					abrasive: wear?.replace_after_abrasive_g ?? null,
					since: wear?.installed_since ? toLocalInput(wear.installed_since) : ''
				}
			),
		'the wear limits'
	);

	const num = (v: number | null) => (v == null || String(v).trim() === '' ? null : Number(v));

	async function save(e: SubmitEvent) {
		e.preventDefault();
		busy = true;
		saved = false;
		error = null;
		try {
			const moved = !!wear?.installed_since && since !== toLocalInput(wear.installed_since);
			onchanged(
				await api.saveWear(item.id, {
					replace_after_hours: num(hours),
					replace_after_g: num(total),
					replace_after_abrasive_g: num(abrasive),
					...(moved && since ? { installed_since: fromLocalInput(since) } : {})
				})
			);
			saved = true;
		} catch (err) {
			error = err instanceof ApiError ? err.message : "Couldn't save the limits.";
		} finally {
			busy = false;
		}
	}

	async function reset() {
		confirming = false;
		busy = true;
		error = null;
		try {
			onchanged(await api.resetWear(item.id));
		} catch (err) {
			error = err instanceof ApiError ? err.message : "Couldn't reset the counters.";
		} finally {
			busy = false;
		}
	}

	const hint = 'text-xs text-slate-500 dark:text-slate-400';
</script>

<h3 class="font-semibold">Wear</h3>
{#if !wear?.periods.length}
	<p class="mt-1 text-sm text-slate-600 dark:text-slate-400">
		Nothing counted yet. Pick a printer above and mark this item as on it, and Rollcall counts the
		hours and grams of every print logged for that printer from then on.
	</p>
{:else}
	<p class="mt-1 text-sm">
		<span class="font-medium tabular-nums">{wearLine(wear)}</span>
		{#if wear.prints}
			<span class={hint}>
				over {wear.prints === 1 ? '1 print' : `${wear.prints} prints`}
			</span>
		{/if}
	</p>
	<p class={hint}>
		{#if wear.reset_at}
			Counted since it was replaced on {dayOf(wear.reset_at)}.
		{:else if wear.installed_since}
			Counted since it went on the printer.
		{:else}
			Not on a printer now. What it printed before still counts.
		{/if}
	</p>
	{#if wear.due}
		<p class="mt-2 text-sm font-medium text-amber-800 dark:text-amber-300">
			Due for replacement: {wear.due_reason}.
		</p>
	{/if}
{/if}

<form onsubmit={save} class="mt-3 grid grid-cols-2 gap-3 sm:grid-cols-3">
	<div>
		<span class="flex items-center gap-1">
			<label for="{uid}-wear-hours" class="field-label">Replace after (hours)</label>
			<Help id="wear.hours" label="Replace after" />
		</span>
		<input
			id="{uid}-wear-hours"
			type="number"
			inputmode="decimal"
			min="0.1"
			step="0.1"
			placeholder="No limit"
			bind:value={hours}
			class="field mt-1 w-full"
		/>
	</div>
	<label>
		<span class="field-label">Replace after (g)</span>
		<input
			type="number"
			inputmode="decimal"
			min="1"
			step="1"
			placeholder="No limit"
			bind:value={total}
			class="field mt-1 w-full"
		/>
	</label>
	<div class="col-span-2 sm:col-span-1">
		<span class="flex items-center gap-1">
			<label for="{uid}-wear-abrasive" class="field-label">Replace after (g of abrasive)</label>
			<Help id="wear.abrasive" label="Replace after, abrasive" />
		</span>
		<input
			id="{uid}-wear-abrasive"
			type="number"
			inputmode="decimal"
			min="1"
			step="1"
			placeholder="No limit"
			bind:value={abrasive}
			class="field mt-1 w-full"
		/>
	</div>
	{#if wear?.installed_since}
		<div class="col-span-2">
			<span class="flex items-center gap-1">
				<label for="{uid}-wear-since" class="field-label">On the printer since</label>
				<Help id="wear.since" label="On the printer since" />
			</span>
			<input
				id="{uid}-wear-since"
				type="datetime-local"
				bind:value={since}
				class="field mt-1 w-full"
				required
			/>
		</div>
	{/if}
	<div class="col-span-2 flex flex-wrap items-center gap-3 sm:col-span-3">
		<button type="submit" disabled={busy} class="btn-primary"> Save limits </button>
		{#if saved}
			<span class="text-sm text-emerald-700 dark:text-emerald-400" role="status">Saved.</span>
		{/if}
		{#if wear?.periods.length}
			{#if confirming}
				<ConfirmInline
					message="Start counting from zero?"
					confirm="Reset"
					cancel="Cancel"
					{busy}
					onconfirm={reset}
					oncancel={() => (confirming = false)}
				/>
			{:else}
				<button
					type="button"
					disabled={busy}
					class="ml-auto text-sm font-semibold text-accent-700 disabled:opacity-50 dark:text-accent-400"
					onclick={() => (confirming = true)}
				>
					Replaced it: reset counters
				</button>
			{/if}
		{/if}
	</div>
</form>
<p class="mt-2 {hint}">
	Abrasive filament (carbon or glass fibre, glow, metal filled) is counted on its own, since it
	wears a brass nozzle much faster. When a limit is reached the item gets a "Due for replacement"
	badge, and you're told once if you turned on that notification.
</p>
{#if error}<p class="mt-2 text-sm text-red-600 dark:text-red-400" role="alert">{error}</p>{/if}

{#if wear && wear.periods.length > 1}
	<details class="mt-2 text-sm">
		<summary class="cursor-pointer {hint}">Where it has been</summary>
		<ul class="mt-1 space-y-0.5 {hint}">
			{#each wear.periods as p (p.installed_at)}
				<li>
					{p.printer_name}: {dateTime(p.installed_at)} to {p.removed_at
						? dateTime(p.removed_at)
						: 'now'}
				</li>
			{/each}
		</ul>
	</details>
{/if}
