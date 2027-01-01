<script lang="ts">
	// A spool ran out partway and another finished the print: where it ran
	// out, and what each of the two gave. The percent and the grams of both
	// follow each other, whichever is typed.
	import { untrack } from 'svelte';
	import { unsaved } from '#lib/state/unsaved.svelte.ts';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { Print, PrintSlot, Spool } from '#lib/api/types.ts';
	import Modal from '#lib/components/Modal.svelte';
	import SpoolPicker from '#lib/components/SpoolPicker.svelte';
	import { grams as showGrams } from '#lib/util/format.ts';
	import { spoolChoices, splitChain, spoolLabel } from '#lib/util/prints.ts';

	let {
		open = $bindable(false),
		print: p,
		slot: s,
		spools,
		grams: startGrams,
		spoolId = null,
		remember,
		onsplit
	}: {
		open: boolean;
		print: Print;
		slot: PrintSlot;
		spools: Spool[];
		/** The slot's grams, or what is typed or estimated so far for one without. */
		grams: number | null;
		/** The spool picked for a slot that still waits. */
		spoolId?: string | null;
		/** Whether to remember a waiting slot's preset. */
		remember: boolean;
		onsplit: (p: Print) => void;
	} = $props();

	const uid = $props.id();
	const cents = (g: number) => Math.round(g * 100) / 100;

	// Both lists are likeliest first. The spool that ran out may be marked
	// empty already. A logged slot ranks by the filament it was logged as.
	const ranked = $derived(
		spoolChoices({ ...s, profile_filament_id: s.filament_id ?? s.profile_filament_id }, spools, {
			empty: true
		})
	);
	const finishers = $derived(ranked.filter((x) => x.status !== 'empty' || x.id === s.spool_id));
	const byId = $derived(new Map(spools.map((x) => [x.id, x])));

	// The spool the slot is on, or would be. With plenty left on it, it can't
	// be the one that ran out: a printer reports a print at the end, from the
	// spool that finished it. Then the other one is asked for, never guessed,
	// as it's the one marked empty.
	const start = untrack(() => s.spool_id ?? spoolId);
	// Where the printer's reports show that it ran out, and the spools as far
	// as they are known: of the two, one that isn't is asked for, not guessed.
	const offered = untrack(() => s.ran_out_at ?? s.ran_out_again_at ?? null);
	const startFinished = untrack(() => {
		const x = start ? byId.get(start) : undefined;
		return !!x && x.remaining_weight_g > (0.2 * x.initial_weight_g) / Math.max(1, x.spool_count);
	});
	const there = (id: string | null) => (id && byId.has(id) ? id : null);
	let ranOut = $state<string | null>(
		untrack(() =>
			s.ran_out_at != null
				? there(s.ran_out_spool_id)
				: offered != null
					? start
					: startFinished
						? null
						: start
		)
	);
	// Until one is picked: the likeliest other spool of the same filament.
	let finishedPick = $state<string | null>(
		untrack(() =>
			s.ran_out_at != null ? there(s.spool_id) : offered == null && startFinished ? start : null
		)
	);
	const guess = $derived.by(() => {
		if (offered != null) return null;
		const filament = (ranOut && byId.get(ranOut)?.filament_id) || null;
		return finishers.find((x) => x.id !== ranOut && x.filament_id === filament)?.id ?? null;
	});
	const finished = $derived(finishedPick ?? guess);

	let total = $state<number | null>(untrack(() => startGrams));
	let percent = $state<number | null>(null);
	let oldGrams = $state<number | null>(null);
	let newGrams = $state<number | null>(null);
	let emptied = $state(true);
	let busy = $state(false);
	let error = $state<string | null>(null);

	// The percent is of the whole print, so for a part that is split again
	// the parts before it count too.
	const before = $derived(splitChain(p, s).reduce((g, x) => g + (x.grams ?? 0), 0));
	const several = $derived(
		p.slots.filter((x) => x.split_from == null && x.status !== 'skipped').length > 1
	);
	const startsAt = $derived(total ? (before / (before + total)) * 100 : 0);

	const number = (e: Event) => {
		const v = (e.currentTarget as HTMLInputElement).valueAsNumber;
		return Number.isNaN(v) ? null : v;
	};
	function fromPercent(v: number | null) {
		percent = v;
		newGrams = v == null || total == null ? null : cents((before + total) * (1 - v / 100));
		oldGrams = newGrams == null || total == null ? null : cents(total - newGrams);
	}
	function toPercent() {
		percent =
			oldGrams == null || !total
				? null
				: Math.round(((before + oldGrams) / (before + total)) * 1000) / 10;
	}
	function fromOld(v: number | null) {
		oldGrams = v;
		newGrams = v == null || total == null ? null : cents(total - cents(v));
		toPercent();
	}
	function fromNew(v: number | null) {
		newGrams = v;
		oldGrams = v == null || total == null ? null : cents(total - cents(v));
		toPercent();
	}
	function setTotal(v: number | null) {
		total = v != null && v > 0 ? cents(v) : null;
		fromPercent(percent);
	}

	untrack(() => offered != null && fromPercent(offered));

	function pickRanOut(id: string | null) {
		if (!id) return;
		// The two change places; and with only one named so far, that one
		// finished it.
		if (id === finished || (finishedPick == null && offered == null)) finishedPick = ranOut;
		ranOut = id;
	}
	function pickFinished(id: string | null) {
		if (!id) return;
		if (id === ranOut) ranOut = finished;
		finishedPick = id;
	}

	const old = $derived(ranOut ? byId.get(ranOut) : undefined);
	const fresh = $derived(finished ? byId.get(finished) : undefined);
	/** What a spool holds once what this filament took is given back. */
	const holds = (x: Spool) =>
		x.remaining_weight_g + (s.status === 'logged' && x.id === s.spool_id ? (s.grams ?? 0) : 0);
	const left = $derived(old && oldGrams != null ? cents(holds(old) - oldGrams) : 0);
	const apart = $derived(newGrams != null && oldGrams != null && newGrams > 0 && oldGrams > 0);
	const wrong = $derived(newGrams != null && !apart);
	const ready = $derived(apart && !!ranOut && !!finished && ranOut !== finished);

	unsaved(() => open && percent != null && percent !== offered, 'the split');

	async function submit(e: SubmitEvent) {
		e.preventDefault();
		if (!ready || busy) return;
		busy = true;
		error = null;
		try {
			const updated = await api.splitPrintSlot(p.id, s.slot, {
				ran_out_spool_id: ranOut!,
				finished_spool_id: finished!,
				finished_grams: cents(newGrams!),
				emptied,
				remember,
				...(s.grams == null ? { grams: total! } : {})
			});
			open = false;
			onsplit(updated);
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not split it.';
		} finally {
			busy = false;
		}
	}
</script>

<Modal bind:open title="Ran out partway">
	<form onsubmit={submit} class="space-y-4">
		<p class="text-sm text-slate-600 dark:text-slate-300">
			{s.profile_name ?? s.filament_type ?? 'This filament'}{s.grams != null
				? ` · ${showGrams(s.grams)}`
				: ''}. A spool ran out and another finished the print. Say where, and each spool gives its
			own part.
		</p>

		{#if s.grams == null}
			<label class="block" for="{uid}-total">
				<span class="field-label">Grams this filament used in all</span>
				<input
					id="{uid}-total"
					type="number"
					inputmode="decimal"
					min="0.02"
					step="0.01"
					value={total ?? ''}
					oninput={(e) => setTotal(number(e))}
					class="field mt-1 w-28"
				/>
			</label>
		{/if}

		<div>
			<label class="field-label" for="{uid}-percent">Ran out at</label>
			<div class="mt-1 flex items-center gap-2 text-sm">
				<input
					id="{uid}-percent"
					type="number"
					inputmode="decimal"
					min="0"
					max="100"
					step="any"
					aria-label="Percent of the print done when it ran out"
					aria-describedby="{uid}-hint"
					disabled={total == null}
					value={percent ?? ''}
					oninput={(e) => fromPercent(number(e))}
					class="field w-28"
				/>
				% of the print
			</div>
			<p id="{uid}-hint" class="mt-1 text-xs text-slate-600 dark:text-slate-400">
				{#if offered != null}
					An estimate from what the printer showed while it printed. Check it, and the spools.
				{:else}
					The percent the printer showed when it stopped for filament. Or enter the grams below.
				{/if}
				{#if before > 0}
					This spool started at about {Math.round(startsAt)}%.
				{/if}
				{#if several}
					This print has more than one filament and the percent is of the whole print, so the split
					is a rougher guess.
				{/if}
			</p>
		</div>

		<div class="flex flex-wrap items-end gap-2">
			<div class="min-w-0 flex-1 basis-56">
				<span class="field-label mb-1" aria-hidden="true">Ran out</span>
				<SpoolPicker
					spools={ranked}
					value={ranOut}
					onpick={pickRanOut}
					label="Spool that ran out"
				/>
			</div>
			<div class="flex items-center gap-2 text-sm">
				<input
					type="number"
					inputmode="decimal"
					min="0.01"
					step="0.01"
					aria-label="Grams from the spool that ran out"
					disabled={total == null}
					value={oldGrams ?? ''}
					oninput={(e) => fromOld(number(e))}
					class="field w-28"
				/>
				g
			</div>
		</div>

		<div class="flex flex-wrap items-end gap-2">
			<div class="min-w-0 flex-1 basis-56">
				<span class="field-label mb-1" aria-hidden="true">Finished with</span>
				<SpoolPicker
					spools={finishers}
					value={finished}
					onpick={pickFinished}
					label="Spool that finished it"
				/>
			</div>
			<div class="flex items-center gap-2 text-sm">
				<input
					type="number"
					inputmode="decimal"
					min="0.01"
					step="0.01"
					aria-label="Grams from the spool that finished it"
					disabled={total == null}
					value={newGrams ?? ''}
					oninput={(e) => fromNew(number(e))}
					class="field w-28"
				/>
				g
			</div>
		</div>
		{#if wrong}
			<p class="text-xs font-medium text-red-700 dark:text-red-400" role="alert">
				Both spools must give more than 0 g{before > 0
					? `, so it ran out after ${Math.round(startsAt)}%`
					: ''}.
			</p>
		{:else if fresh && newGrams != null && holds(fresh) < newGrams}
			<p class="text-xs font-medium text-amber-800 dark:text-amber-300" role="status">
				Only {showGrams(holds(fresh))} is left on {spoolLabel(fresh)}: this takes the rest and marks
				it used up.
			</p>
		{/if}

		<label class="flex items-start gap-2 text-sm">
			<input type="checkbox" bind:checked={emptied} class="mt-0.5 size-4 accent-accent-600" />
			<span>
				{#if old && old.spool_count > 1}
					The spool in use is empty now
				{:else}
					{old?.label_code ? `#${old.label_code}` : 'The spool that ran out'} is empty now
					{#if emptied && left > 0}
						<span class="block text-xs text-slate-600 dark:text-slate-400">
							Rollcall still has {showGrams(left)} on it. That goes, and doesn't count as used by this
							print.
						</span>
					{/if}
				{/if}
			</span>
		</label>

		{#if error}<p class="text-sm text-red-600 dark:text-red-400" role="alert">{error}</p>{/if}

		<div class="flex justify-end gap-2">
			<button
				type="button"
				class="btn-outline px-4 py-2 font-semibold"
				onclick={() => (open = false)}
			>
				Cancel
			</button>
			<button type="submit" class="btn-primary" disabled={!ready || busy}>
				{busy ? 'Splitting…' : 'Split it'}
			</button>
		</div>
	</form>
</Modal>
