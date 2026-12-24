<script lang="ts">
	// Logging a print by hand, without a slicer's file: a name and one row
	// for each filament it used (the spool and the grams). All the rows are
	// taken together or not at all, and a spool isn't used up without a word.
	import { unsaved } from '#lib/state/unsaved.svelte.ts';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { Print, Spool } from '#lib/api/types.ts';
	import { checkDeduct, maxDeduct } from '#lib/util/deduct.ts';
	import { grams } from '#lib/util/format.ts';
	import { lotWarning, mixedLots, spoolLabel, spoolsToLogFrom } from '#lib/util/prints.ts';
	import Modal from './Modal.svelte';
	import Notice from './Notice.svelte';
	import SpoolPicker from './SpoolPicker.svelte';

	let {
		open = $bindable(false),
		spoolId = null,
		onLogged
	}: {
		open: boolean;
		/** The spool the first row starts with, when opened from one. */
		spoolId?: string | null;
		onLogged: (p: Print) => void;
	} = $props();

	type Row = { key: number; spool: string | null; grams: number | null };
	let nextKey = 0;
	const row = (spool: string | null = null): Row => ({ key: nextKey++, spool, grams: null });

	let spools = $state<Spool[] | null>(null);
	let loadError = $state<string | null>(null);
	let name = $state('');
	let rows = $state<Row[]>([row()]);
	let busy = $state(false);
	let error = $state<string | null>(null);
	// Asked "use them up?" and waiting for the answer.
	let asking = $state(false);

	$effect(() => {
		if (!open) return;
		name = '';
		rows = [row(spoolId), ...(spoolId ? [row()] : [])];
		error = null;
		loadError = null;
		asking = false;
		spools = null;
		api
			.spools()
			.then((all) => (spools = spoolsToLogFrom(all)))
			.catch((e) => {
				loadError = e instanceof ApiError ? e.message : 'Could not load your spools.';
			});
	});

	unsaved(
		() => open && (!!name.trim() || rows.some((r) => r.grams != null && r.grams > 0)),
		'the print'
	);

	const byId = $derived(new Map((spools ?? []).map((s) => [s.id, s])));
	// The rows that are filled in; an empty row is just left out.
	const filled = $derived(
		rows.filter((r) => r.spool && r.grams != null && !Number.isNaN(r.grams) && r.grams > 0)
	);
	const half = $derived(
		rows.some((r) => (!!r.spool || (r.grams != null && r.grams > 0)) && !filled.includes(r))
	);
	/** What a row would do to its spool. */
	function check(r: Row) {
		const s = r.spool ? byId.get(r.spool) : undefined;
		if (!s || r.grams == null || Number.isNaN(r.grams) || r.grams <= 0) return 'ok';
		return checkDeduct(s, r.grams);
	}
	const emptying = $derived(filled.filter((r) => check(r) === 'empties'));
	const impossible = $derived(filled.some((r) => check(r) === 'impossible'));
	const total = $derived(filled.reduce((g, r) => g + (r.grams ?? 0), 0));
	// Spools of one filament from different lots: only a warning.
	const lots = $derived(
		lotWarning(mixedLots(rows.map((r) => (r.spool ? byId.get(r.spool) : undefined))))
	);
	// A spool gives to one row only.
	const taken = (r: Row) => new Set(rows.filter((x) => x !== r && x.spool).map((x) => x.spool));

	async function send(allowEmpty: boolean) {
		busy = true;
		error = null;
		try {
			const print = await api.logPrintByHand({
				name: name.trim() || undefined,
				filaments: filled.map((r) => ({ spool_id: r.spool!, grams: r.grams! })),
				allow_empty: allowEmpty
			});
			onLogged(print);
			open = false;
		} catch (e) {
			if (e instanceof ApiError && e.code === 'would_empty') {
				// A spool holds less than this page knew: show what's there now, and ask.
				asking = true;
				spools = await api
					.spools()
					.then(spoolsToLogFrom)
					.catch(() => spools);
			} else error = e instanceof ApiError ? e.message : 'Could not log the print.';
		} finally {
			busy = false;
		}
	}

	function submit(e: SubmitEvent) {
		e.preventDefault();
		if (!filled.length || half || impossible) return;
		if (emptying.length && !asking) {
			asking = true;
			return;
		}
		send(asking);
	}
</script>

<Modal bind:open title="Log a print">
	{#if loadError}
		<Notice kind="error">{loadError}</Notice>
	{:else if spools === null}
		<p class="py-6 text-center text-sm text-slate-500 dark:text-slate-400" role="status">
			Loading your spools…
		</p>
	{:else if spools.length === 0}
		<p class="py-4 text-sm text-slate-600 dark:text-slate-300">
			There's no spool with filament on it to log a print from.
		</p>
	{:else}
		<form onsubmit={submit} class="space-y-4">
			<label class="block">
				<span class="field-label">Print name (optional)</span>
				<input type="text" bind:value={name} maxlength="200" class="field w-full mt-1" />
			</label>
			<fieldset class="space-y-3">
				<legend class="field-label">Filament it used</legend>
				{#each rows as r, i (r.key)}
					{@const s = r.spool ? byId.get(r.spool) : undefined}
					{@const state = check(r)}
					<div
						class="rounded-xl bg-white p-3 ring-1 ring-slate-200 dark:bg-slate-800/60 dark:ring-line-strong"
					>
						<div class="flex flex-wrap items-end gap-2">
							<div class="min-w-0 flex-1 basis-56">
								<SpoolPicker
									spools={spools.filter((x) => !taken(r).has(x.id))}
									value={r.spool}
									onpick={(id) => {
										r.spool = id;
										asking = false;
									}}
									label="Spool for filament {i + 1}"
								/>
							</div>
							<label class="w-28">
								<span class="sr-only">Grams used from filament {i + 1}</span>
								<input
									type="number"
									inputmode="decimal"
									min="0.01"
									max={s ? maxDeduct(s) : undefined}
									step="0.01"
									placeholder="grams"
									bind:value={r.grams}
									oninput={() => (asking = false)}
									class="field w-full"
								/>
							</label>
							{#if rows.length > 1}
								<button
									type="button"
									class="rounded-lg px-2 py-2 text-sm font-semibold text-slate-600 hover:bg-slate-100 dark:text-slate-300 dark:hover:bg-slate-700"
									aria-label="Remove filament {i + 1}"
									onclick={() => {
										rows = rows.filter((x) => x !== r);
										asking = false;
									}}
								>
									Remove
								</button>
							{/if}
						</div>
						{#if s && state === 'impossible'}
							<p class="mt-1.5 text-xs font-medium text-red-700 dark:text-red-400" role="alert">
								That's more than this spool ever held ({grams(s.initial_weight_g)}). Check the
								number.
							</p>
						{:else if s && state === 'empties'}
							<p class="mt-1.5 text-xs font-medium text-amber-800 dark:text-amber-300">
								Only {grams(s.remaining_weight_g)} is left on it: this takes the rest and marks it used
								up.
							</p>
						{:else if s && r.grams}
							<p class="mt-1.5 text-xs text-slate-600 dark:text-slate-400">
								Leaves {grams(Math.max(0, s.remaining_weight_g - r.grams))} of {grams(
									s.remaining_weight_g
								)}.
							</p>
						{/if}
					</div>
				{/each}
				{#if rows.length < 32 && rows.length < spools.length}
					<button type="button" class="btn-add" onclick={() => (rows = [...rows, row()])}>
						+ Another filament
					</button>
				{/if}
			</fieldset>

			{#if lots}
				<div role="status"><Notice kind="warning">{lots}</Notice></div>
			{/if}
			{#if asking && emptying.length}
				<Notice kind="warning">
					<p class="font-medium">
						{emptying.length === 1
							? `${spoolLabel(byId.get(emptying[0].spool!)!)} doesn't have that much left.`
							: `${emptying.length} of these spools don't have that much left.`}
					</p>
					<p class="mt-0.5">
						Logging this takes what is there and marks {emptying.length === 1 ? 'it' : 'them'} as used
						up. Or change the grams above.
					</p>
				</Notice>
			{/if}
			{#if error}<p class="text-sm text-red-600 dark:text-red-400" role="alert">{error}</p>{/if}

			<div class="flex flex-wrap items-center justify-between gap-2">
				<p class="text-sm text-slate-600 dark:text-slate-300" aria-live="polite">
					{#if filled.length}
						{grams(total)} from {filled.length === 1 ? '1 spool' : `${filled.length} spools`}
					{:else}
						Pick a spool and enter its grams.
					{/if}
				</p>
				<div class="flex gap-2">
					<button
						type="button"
						class="btn-outline px-4 py-2 font-semibold hover:bg-slate-100"
						onclick={() => (open = false)}
					>
						Cancel
					</button>
					<button
						type="submit"
						disabled={busy || !filled.length || half || impossible}
						class="rounded-lg px-4 py-2 text-sm font-semibold text-white disabled:opacity-50 {asking &&
						emptying.length
							? 'bg-red-700 hover:bg-red-800'
							: 'bg-accent-700 hover:bg-accent-800'}"
					>
						{busy
							? 'Logging…'
							: asking && emptying.length
								? emptying.length === 1
									? 'Log it and use the spool up'
									: 'Log it and use them up'
								: 'Log print'}
					</button>
				</div>
			</div>
		</form>
	{/if}
</Modal>
