<script lang="ts">
	// Select mode on the dashboard: what to do with the spools picked, kept in
	// reach at the bottom of the screen.
	import { untrack } from 'svelte';
	import type { SvelteSet } from 'svelte/reactivity';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { BatchChange, Location, Spool, SpoolStatus } from '#lib/api/types.ts';
	import DryingDialog from '#lib/components/DryingDialog.svelte';
	import MoveDialog from '#lib/components/MoveDialog.svelte';
	import Notice from '#lib/components/Notice.svelte';
	import { money } from '#lib/util/format.ts';
	import { inTreeOrder, locationLabel, roomFor, roomNote } from '#lib/util/locations.ts';
	import { mergePlan, type MergePlan } from '#lib/util/merge.ts';
	import { spoolLabel } from '#lib/util/prints.ts';

	let {
		shown,
		more,
		picked,
		locations,
		swapOpen = $bindable(false),
		ondone,
		onchanged
	}: {
		/** The spools on the page. */
		shown: Spool[];
		/** There are more spools than the page has loaded. */
		more: boolean;
		/** The ids picked; this bar adds to it and clears it. */
		picked: SvelteSet<string>;
		locations: Location[];
		/** The dialog for moving one spool into a taken slot is open. */
		swapOpen?: boolean;
		/** Leave select mode. */
		ondone: () => void;
		/** Spools changed: load them again. `lookups` when locations may have changed too. */
		onchanged: (lookups: boolean) => void | Promise<void>;
	} = $props();

	let batchBusy = $state(false);
	let batchNote = $state<string | null>(null);
	let confirmDelete = $state(false);
	const pickedSpools = $derived(shown.filter((s) => picked.has(s.id)));
	let dryOpen = $state(false);
	// A merge being confirmed, with what it will do.
	let mergeAsk = $state<Extract<MergePlan, { ok: true }> | null>(null);
	// A pick is a new question: a delete or merge that was being confirmed isn't for it.
	$effect(() => {
		void picked.size;
		confirmDelete = false;
		mergeAsk = null;
	});
	// What a merge would do, to tell when it changes.
	const planKey = (p: Extract<MergePlan, { ok: true }>) =>
		JSON.stringify([
			p.into.id,
			spoolLabel(p.into),
			p.into.label_code,
			p.from.map((s) => s.id),
			p.spools,
			p.filled,
			p.converted
		]);
	// The list can reload with a picked spool changed (opened elsewhere,
	// say) and the same picks: a merge being confirmed is taken back when
	// it wouldn't do what it says any more.
	$effect(() => {
		const plan = mergePlan(pickedSpools);
		const asked = untrack(() => mergeAsk);
		if (asked && (!plan.ok || planKey(plan) !== planKey(asked))) mergeAsk = null;
	});

	function askMerge() {
		const plan = mergePlan(pickedSpools);
		batchNote = plan.ok ? null : plan.reason;
		mergeAsk = plan.ok ? plan : null;
	}

	async function merge() {
		if (!mergeAsk) return;
		const { into, from, spools } = mergeAsk;
		batchBusy = true;
		batchNote = null;
		try {
			await api.mergeSpools(
				into.id,
				from.map((s) => s.id)
			);
			batchNote = `Merged ${from.length + 1} entries into one of ${spools} spools.`;
			mergeAsk = null;
			picked.clear();
			await onchanged(false);
		} catch (e) {
			batchNote = e instanceof ApiError ? e.message : 'Could not merge the spools.';
		} finally {
			batchBusy = false;
		}
	}
	const STATUSES: { value: SpoolStatus; label: string }[] = [
		{ value: 'sealed', label: 'Sealed' },
		{ value: 'active', label: 'Open' },
		{ value: 'drying', label: 'Drying' },
		{ value: 'empty', label: 'Empty' },
		{ value: 'archived', label: 'Archived' }
	];

	// Drop what's no longer shown, such as after a filter change.
	$effect(() => {
		const ids = new Set(shown.map((s) => s.id));
		untrack(() => {
			for (const p of [...picked]) if (!ids.has(p)) picked.delete(p);
		});
	});

	async function applyBatch(change: BatchChange, done: string) {
		if (!picked.size) return;
		batchBusy = true;
		batchNote = null;
		try {
			const n = picked.size;
			const r = await api.batchSpools({ ...change, ids: [...picked] });
			const names = (id: string) => {
				const s = shown.find((x) => x.id === id);
				return s ? `${s.color_name} (${s.brand_name})` : 'A spool';
			};
			batchNote =
				`${done} ${r.changed === 1 ? '1 spool' : `${r.changed} spools`}` +
				(r.changed < n && !r.failed.length ? ' (the rest already were)' : '') +
				'.' +
				r.failed.map((f) => ` ${names(f.id)}: ${f.error}`).join('');
			picked.clear();
			for (const f of r.failed) picked.add(f.id);
			confirmDelete = false;
			await onchanged(false);
		} catch (e) {
			batchNote = e instanceof ApiError ? e.message : 'Could not change the spools.';
		} finally {
			batchBusy = false;
		}
	}

	// A batch move into a location that is full: asked about first.
	let moveAsk = $state<{ to: Location; adding: number } | null>(null);
	let swapSpool = $state<Spool | null>(null);
	let swapTo = $state<Location | null>(null);

	function batchMove(v: string) {
		const to = v === 'none' ? null : v;
		const l = to ? (locations.find((x) => x.id === to) ?? null) : null;
		moveAsk = null;
		if (l) {
			const coming = pickedSpools.filter((s) => s.location_id !== l.id);
			const adding = coming.reduce((n, s) => n + Math.max(1, s.spools_left), 0);
			const room = roomFor(l, adding);
			// One spool into a taken slot: swap it, or move the other out.
			if (room === 'slot_taken' && coming.length === 1) {
				swapSpool = coming[0];
				swapTo = l;
				swapOpen = true;
				return;
			}
			if (room !== 'room') {
				moveAsk = { to: l, adding };
				return;
			}
		}
		applyBatch(
			{ action: 'move', location_id: to },
			l ? `Moved to ${l.name}:` : 'Took out of their location:'
		);
	}
</script>

<!-- What to do with the spools picked, kept in reach at the bottom. -->
<div
	class="fixed inset-x-0 bottom-0 z-30 border-t border-slate-200 bg-white/95 px-4 pt-3 pb-[max(0.75rem,env(safe-area-inset-bottom))] shadow-lg backdrop-blur dark:border-line-soft dark:bg-slate-900/95"
	role="region"
	aria-label="Change the selected spools"
>
	<div class="mx-auto flex max-w-(--page-width) flex-col gap-2">
		<div class="flex flex-wrap items-center gap-x-3 gap-y-1 text-sm">
			<span class="font-semibold" role="status">
				{picked.size === 1 ? '1 selected' : `${picked.size} selected`}
			</span>
			<button
				type="button"
				class="font-medium text-accent-700 hover:underline dark:text-accent-400"
				onclick={() => {
					for (const s of shown) picked.add(s.id);
				}}
			>
				{more ? `Select the ${shown.length} shown` : `Select all ${shown.length}`}
			</button>
			{#if picked.size}
				<button
					type="button"
					class="font-medium text-accent-700 hover:underline dark:text-accent-400"
					onclick={() => picked.clear()}
				>
					Select none
				</button>
			{/if}
			<button
				type="button"
				class="ml-auto font-medium text-slate-600 hover:underline dark:text-slate-300"
				onclick={ondone}
			>
				Done
			</button>
		</div>
		{#if batchNote}
			<p class="text-sm text-slate-700 dark:text-slate-200" role="alert">{batchNote}</p>
		{/if}
		{#if mergeAsk}
			<!-- What the merge does, before it does it: it has no Undo. -->
			<Notice kind="info">
				<p class="mb-2">
					Merge these {mergeAsk.from.length + 1} entries into one of {mergeAsk.spools} spools? They go
					into the oldest, {spoolLabel(mergeAsk.into)}{mergeAsk.into.label_code
						? ` (${mergeAsk.into.label_code})`
						: ''}; the others are deleted, and their photos, humidity readings and prints move over.
					This can't be undone.
					{#if mergeAsk.converted}
						Prices in {mergeAsk.converted.from.join(' and ')} are converted to {mergeAsk.converted
							.to} at the latest exchange rates.
					{/if}
					{#if mergeAsk.filled}
						{mergeAsk.filled.spools === 1
							? '1 spool has no price, so it counts'
							: `${mergeAsk.filled.spools} spools have no price, so they count`} at
						{mergeAsk.filled.each != null
							? `${money(mergeAsk.filled.each, mergeAsk.filled.currency)} each,`
							: ''} the average of the others.
					{/if}
				</p>
				<div class="flex flex-wrap gap-2">
					<button
						type="button"
						disabled={batchBusy}
						class="btn-primary px-3 py-1.5 text-base"
						onclick={merge}
					>
						Merge
					</button>
					<button
						type="button"
						class="rounded-lg px-3 py-1.5 font-semibold ring-1 ring-line-strong"
						onclick={() => (mergeAsk = null)}
					>
						Cancel
					</button>
				</div>
			</Notice>
		{/if}
		{#if moveAsk}
			<!-- More than the location says it holds: a word first, then as you say. -->
			<Notice kind="warning">
				<p class="mb-2">
					{moveAsk.to.name} holds {moveAsk.to.capacity} and has {moveAsk.to.spools_here}: {moveAsk.adding ===
					1
						? 'this one makes'
						: `these ${moveAsk.adding} make`}
					{moveAsk.to.spools_here + moveAsk.adding}.
				</p>
				<div class="flex flex-wrap gap-2">
					<button
						type="button"
						disabled={batchBusy}
						class="btn-primary px-3 py-1.5 text-base"
						onclick={() => {
							const to = moveAsk!.to;
							moveAsk = null;
							applyBatch({ action: 'move', location_id: to.id }, `Moved to ${to.name}:`);
						}}
					>
						Move anyway
					</button>
					<button
						type="button"
						class="rounded-lg px-3 py-1.5 font-semibold ring-1 ring-line-strong"
						onclick={() => (moveAsk = null)}
					>
						Cancel
					</button>
				</div>
			</Notice>
		{/if}
		<div class="flex flex-wrap items-center gap-2">
			<select
				aria-label="Move the selected spools to"
				disabled={!picked.size || batchBusy}
				class="rounded-lg border-0 bg-white px-2 py-1.5 text-sm ring-1 ring-line-strong disabled:opacity-50 dark:bg-slate-800"
				onchange={(e) => {
					const v = e.currentTarget.value;
					e.currentTarget.value = '';
					if (v) batchMove(v);
				}}
			>
				<option value="">Move to…</option>
				{#each inTreeOrder(locations.filter((l) => l.access !== 'view')) as { location: l } (l.id)}
					<option value={l.id}>{locationLabel(l, locations)}{roomNote(l)}</option>
				{/each}
				<option value="none">No location</option>
			</select>
			<select
				aria-label="Set the status of the selected spools"
				disabled={!picked.size || batchBusy}
				class="rounded-lg border-0 bg-white px-2 py-1.5 text-sm ring-1 ring-line-strong disabled:opacity-50 dark:bg-slate-800"
				onchange={(e) => {
					const v = e.currentTarget.value as SpoolStatus | '';
					e.currentTarget.value = '';
					if (!v) return;
					// Drying asks how long, and in which dryer, first.
					if (v === 'drying') {
						dryOpen = true;
						return;
					}
					const label = STATUSES.find((x) => x.value === v)?.label ?? v;
					applyBatch({ action: 'status', status: v }, `Set to ${label.toLowerCase()}:`);
				}}
			>
				<option value="">Status…</option>
				{#each STATUSES as st (st.value)}<option value={st.value}>{st.label}</option>{/each}
			</select>
			<button
				type="button"
				disabled={!picked.size || batchBusy}
				onclick={() =>
					applyBatch(
						{ action: 'favorite', favorite: !pickedSpools.every((s) => s.favorite) },
						pickedSpools.every((s) => s.favorite) ? 'Took the star off' : 'Starred'
					)}
				class="rounded-lg px-3 py-1.5 text-sm font-semibold ring-1 ring-line-strong disabled:opacity-50"
			>
				{picked.size && pickedSpools.every((s) => s.favorite) ? 'Unstar' : 'Star'}
			</button>
			<button
				type="button"
				disabled={!picked.size || batchBusy}
				onclick={() => (dryOpen = true)}
				class="rounded-lg px-3 py-1.5 text-sm font-semibold ring-1 ring-line-strong disabled:opacity-50"
			>
				Dry…
			</button>
			<button
				type="button"
				disabled={picked.size < 2 || batchBusy}
				onclick={askMerge}
				class="rounded-lg px-3 py-1.5 text-sm font-semibold ring-1 ring-line-strong disabled:opacity-50"
			>
				Merge…
			</button>
			{#if confirmDelete}
				<span class="text-sm">
					Delete {picked.size === 1 ? 'this spool' : `these ${picked.size} spools`} for good?
				</span>
				<button
					type="button"
					disabled={batchBusy}
					onclick={() => applyBatch({ action: 'delete' }, 'Deleted')}
					class="rounded-lg bg-red-700 px-3 py-1.5 text-sm font-semibold text-white disabled:opacity-50"
				>
					Delete
				</button>
				<button
					type="button"
					onclick={() => (confirmDelete = false)}
					class="rounded-lg px-3 py-1.5 text-sm font-semibold ring-1 ring-line-strong"
				>
					Keep them
				</button>
			{:else}
				<button
					type="button"
					disabled={!picked.size || batchBusy}
					onclick={() => (confirmDelete = true)}
					class="rounded-lg px-3 py-1.5 text-sm font-semibold text-red-700 ring-1 ring-red-300 disabled:opacity-50 dark:text-red-400 dark:ring-red-900"
				>
					Delete…
				</button>
			{/if}
		</div>
	</div>
</div>
<!-- Room so the bar doesn't cover the last spools. -->
<div class="h-40" aria-hidden="true"></div>

<DryingDialog
	bind:open={dryOpen}
	spools={pickedSpools.map((s) => ({ id: s.id, name: spoolLabel(s) }))}
	onstarted={(made) => {
		batchNote = made.length === 1 ? '1 spool is drying.' : `${made.length} spools are drying.`;
		picked.clear();
		onchanged(true);
	}}
/>
<MoveDialog
	bind:open={swapOpen}
	spool={swapSpool}
	to={swapTo}
	{locations}
	onMoved={() => {
		batchNote = swapTo ? `Moved to ${swapTo.name}.` : null;
		picked.clear();
		onchanged(true);
	}}
/>
