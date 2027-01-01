<script lang="ts">
	// What a printer's reports show of a spool that ran out partway: where, and
	// about how much it gave. Nothing is taken until the split is confirmed.
	import type { PrintSlot, Spool } from '#lib/api/types.ts';
	import { grams as showGrams } from '#lib/util/format.ts';
	import { spoolLabel } from '#lib/util/prints.ts';

	let {
		filament: s,
		spools,
		grams,
		busy,
		onsplit,
		ondismiss
	}: {
		filament: PrintSlot;
		spools: Spool[];
		/** The filament's grams in all, when they are known. */
		grams: number | null;
		busy: boolean;
		onsplit: () => void;
		ondismiss: () => void;
	} = $props();

	// On the part after a split, what it says is that this spool ran out too.
	const again = $derived(s.ran_out_at == null);
	const at = $derived(s.ran_out_at ?? s.ran_out_again_at);
	const find = (id: string | null) => (id ? spools.find((x) => x.id === id) : undefined);
	const a = $derived(find(s.ran_out_spool_id));
	const b = $derived(find(s.spool_id));
	// Often two spools of one filament: without labels, what is left on each
	// tells them apart.
	const alike = $derived(!!a && !!b && spoolLabel(a) === spoolLabel(b));
	const name = (x: Spool | undefined) =>
		x && spoolLabel(x) + (alike ? ` (${showGrams(x.remaining_weight_g)} left)` : '');
	const old = $derived(name(a));
	const fresh = $derived(name(b));
</script>

<div class="space-y-2 text-sm">
	<p class="flex items-start gap-1.5">
		<span
			class="shrink-0 rounded-full bg-sky-100 px-2 py-0.5 text-xs font-medium text-sky-800 dark:bg-sky-950 dark:text-sky-200"
		>
			estimate
		</span>
		<span class="min-w-0 break-words">
			{#if again}
				Ran out again at {at}%
			{:else}
				Ran out at {at}%{grams == null ? '' : `, about ${showGrams((grams * at!) / 100)}`}
			{/if}
		</span>
	</p>
	{#if !again}
		<p class="text-xs break-words text-slate-600 dark:text-slate-300">
			{#if old && fresh}
				{old} ran out and {fresh} finished it.
			{:else if old}
				{old} ran out. Say which spool you put in.
			{:else if fresh}
				{fresh} finished it. Say which spool ran out.
			{:else}
				Say which spool ran out and which one you put in.
			{/if}
			{#if s.ran_out_again_at != null}
				It ran out again at {s.ran_out_again_at}%: split the second part there afterwards.
			{/if}
			Nothing is taken until you split it.
		</p>
	{/if}
	<div class="flex flex-wrap gap-2">
		<button type="button" class="btn-primary px-3" disabled={busy} onclick={onsplit}>
			{again ? 'Split this part' : 'Check and split'}
		</button>
		<button
			type="button"
			class="rounded-lg px-3 py-2 text-sm font-semibold ring-1 ring-line-strong"
			disabled={busy}
			onclick={ondismiss}
		>
			It didn't run out{again ? ' again' : ''}
		</button>
	</div>
</div>
