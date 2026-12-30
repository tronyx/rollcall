<script lang="ts">
	// What Etsy keeps of each sale besides its card processing fee, which it
	// tells Rollcall itself.
	import { changed, unsaved } from '#lib/state/unsaved.svelte.ts';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { EtsyStatus } from '#lib/api/types.ts';
	import { typedNumber } from '#lib/util/orders.ts';
	import { untrack } from 'svelte';
	import Help from './Help.svelte';
	const uid = $props.id();

	let { status, onsaved }: { status: EtsyStatus; onsaved: (s: EtsyStatus) => void } = $props();

	type Typed = number | string | null;
	const shown = (s: EtsyStatus): { pct: Typed; item: Typed } => ({
		pct: s.fee_pct || '',
		item: s.fee_item || ''
	});

	let draft = $state(untrack(() => shown(status)));
	let opened = $state(untrack(() => shown(status)));
	let busy = $state(false);
	let saved = $state(false);
	let error = $state<string | null>(null);

	unsaved(() => changed($state.snapshot(draft), $state.snapshot(opened)), "Etsy's fees");

	async function save(e: SubmitEvent) {
		e.preventDefault();
		busy = true;
		saved = false;
		error = null;
		try {
			const s = await api.saveEtsy({
				keystring: status.keystring ?? '',
				auto_sync: status.auto_sync,
				fee_pct: typedNumber(draft.pct) ?? 0,
				fee_item: typedNumber(draft.item) ?? 0
			});
			draft = shown(s);
			opened = shown(s);
			saved = true;
			onsaved(s);
		} catch (err) {
			error = err instanceof ApiError ? err.message : "Could not save Etsy's fees.";
		} finally {
			busy = false;
		}
	}
</script>

<div class="mt-4 border-t border-slate-200 pt-3 dark:border-line-soft">
	<h3 class="flex items-center gap-1 text-sm font-medium">
		Etsy's fees <Help id="etsy.fees" label="Etsy's fees" />
	</h3>
	<p class="mt-1 mb-2 text-xs text-slate-500 dark:text-slate-400">
		Etsy tells Rollcall the card processing fee of each new order. Type what else it keeps, and
		that's added. You can correct the fee on any order.
	</p>
	<form onsubmit={save} class="flex flex-wrap items-end gap-3">
		<div class="w-40">
			<label for="{uid}-pct" class="field-label">Percent of the order</label>
			<input
				id="{uid}-pct"
				type="number"
				min="0"
				max="100"
				step="0.001"
				bind:value={draft.pct}
				oninput={() => (saved = false)}
				class="field mt-1 w-full"
			/>
		</div>
		<div class="w-40">
			<label for="{uid}-item" class="field-label">For each item sold</label>
			<input
				id="{uid}-item"
				type="number"
				min="0"
				step="0.01"
				bind:value={draft.item}
				oninput={() => (saved = false)}
				class="field mt-1 w-full"
			/>
		</div>
		<button type="submit" class="btn-outline" disabled={busy}>Save fees</button>
		{#if saved}
			<span class="text-sm text-emerald-700 dark:text-emerald-400" role="status">Saved.</span>
		{/if}
	</form>
	{#if error}<p class="mt-2 text-sm text-red-700 dark:text-red-400" role="alert">{error}</p>{/if}
</div>
