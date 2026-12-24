<script lang="ts">
	import NoticeIcon, { NOTICE_TINT } from '#lib/components/NoticeIcon.svelte';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { Spool } from '#lib/api/types.ts';
	import { grams, netWeight } from '#lib/util/format.ts';
	import { spoolPlace } from '#lib/util/shelf.ts';
	import ColorSwatch from './ColorSwatch.svelte';

	// Other entries of the same filament and spool size, with a button to
	// fold them into one. `fresh` is a spool just added: it goes into the
	// existing entry. Otherwise the others go into `spool`.
	let {
		spool,
		candidates,
		fresh = false,
		onMerged,
		onSkip
	}: {
		spool: Spool;
		candidates: Spool[];
		fresh?: boolean;
		onMerged: (merged: Spool) => void;
		onSkip?: () => void;
	} = $props();

	let busy = $state(false);
	let error = $state<string | null>(null);

	async function merge() {
		busy = true;
		error = null;
		try {
			const merged = fresh
				? await api.mergeSpools(candidates[0].id, [spool.id])
				: await api.mergeSpools(
						spool.id,
						candidates.map((c) => c.id)
					);
			onMerged(merged);
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not merge the spools.';
		} finally {
			busy = false;
		}
	}

	const many = $derived(candidates.length > 1);
	// Prices in several currencies are converted to the kept entry's.
	const keptCurrency = $derived(fresh ? candidates[0]?.currency : spool.currency);
	// Only the entries that are merged count: a new spool goes into the first one.
	const merging = $derived(fresh ? [spool, candidates[0]] : [spool, ...candidates]);
	const mixed = $derived(
		new Set(merging.filter((s) => s?.purchase_price != null).map((s) => s.currency)).size > 1
	);
</script>

<section class="space-y-3 rounded-2xl p-4 {NOTICE_TINT}" aria-labelledby="dup-title">
	<h3 id="dup-title" class="flex items-center gap-2 font-semibold">
		<NoticeIcon kind="warning" />
		{#if fresh}
			You already have this filament
		{:else}
			{candidates.length} more {many ? 'entries' : 'entry'} of this filament
		{/if}
	</h3>
	<ul class="space-y-2">
		{#each candidates as c (c.id)}
			<li class="flex items-center gap-3 text-sm">
				<ColorSwatch of={c} size="sm" label={c.color_name} />
				<span class="min-w-0 flex-1">
					<span class="font-medium">{c.color_name}</span>
					<span class="text-slate-500 dark:text-slate-400">
						· {netWeight(c)} · {grams(c.remaining_weight_g)} left · {c.status}{spoolPlace(c)
							? ` · ${spoolPlace(c)}`
							: ''}{c.label_code ? ` · #${c.label_code}` : ''}
					</span>
				</span>
			</li>
		{/each}
	</ul>
	<p class="text-xs text-slate-600 dark:text-slate-300">
		Merging makes one entry: the spools, weights and prices add up, and photos, humidity readings
		and prints move over. The weight history of {fresh
			? 'the new one'
			: many
				? 'these'
				: 'this one'}
		becomes one line in the history.{#if mixed}
			Prices in other currencies are converted to {keptCurrency} at the latest exchange rates.{/if}
	</p>
	{#if error}<p class="text-sm text-red-600 dark:text-red-400" role="alert">{error}</p>{/if}
	<div class="flex flex-wrap gap-2">
		<button type="button" disabled={busy} onclick={merge} class="btn-primary disabled:opacity-60">
			{busy ? 'Merging…' : fresh ? 'Add to the existing entry' : 'Merge into this one'}
		</button>
		{#if onSkip}
			<button
				type="button"
				disabled={busy}
				onclick={onSkip}
				class="rounded-lg px-4 py-2 text-sm font-medium ring-1 ring-line-strong"
			>
				Keep separate
			</button>
		{/if}
	</div>
</section>
