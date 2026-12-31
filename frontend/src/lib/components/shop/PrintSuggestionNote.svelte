<script lang="ts">
	// A finished print that looks made for open orders: count it toward them
	// with one press, or say it isn't for an order; either can be undone.
	import { resolve } from '$app/paths';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { PrintSuggestion } from '#lib/api/types.ts';
	import { orderName } from '#lib/util/orders.ts';

	let {
		suggestion,
		write,
		onchange,
		showPrint = false
	}: {
		suggestion: PrintSuggestion;
		write: boolean;
		/** After it's counted, marked or undone, to load what changed. */
		onchange: () => void;
		/** Names the print, where it isn't shown beside it. */
		showPrint?: boolean;
	} = $props();

	let done = $state<'counted' | 'not' | null>(null);
	let counted = $state<PrintSuggestion | null>(null);
	/** The leftovers kept as stock, if any. */
	let kept = $state(0);
	let busy = $state(false);
	let error = $state<string | null>(null);

	async function act(f: () => Promise<void>) {
		busy = true;
		error = null;
		try {
			await f();
			onchange();
		} catch (e) {
			error = e instanceof ApiError ? e.message : 'That didn’t go through.';
		} finally {
			busy = false;
		}
	}

	const count = () =>
		act(async () => {
			counted = await api.countSuggested(suggestion.print_id);
			done = 'counted';
		});
	const notForOrder = () =>
		act(async () => {
			await api.setNotForOrder(suggestion.print_id, true);
			done = 'not';
		});
	const keep = (p: PrintSuggestion['parts'][number]) =>
		act(async () => {
			await api.keepLeftover(p.order_id, p.item_id, suggestion.print_id);
			kept = p.left_over;
		});
	const undo = () =>
		act(async () => {
			if (done === 'counted' && counted) {
				for (const p of counted.parts)
					await api.unlinkOrderPrint(p.order_id, p.item_id, counted.print_id);
			} else {
				await api.setNotForOrder(suggestion.print_id, false);
			}
			done = null;
			counted = null;
		});

	const parts = $derived((counted ?? suggestion).parts);
	const extra = $derived(kept ? undefined : counted?.parts.find((p) => p.left_over > 0));
</script>

{#snippet orders()}
	{#each parts as p, i (p.item_id)}{i ? ', ' : ''}<a
			href={resolve('/shop/orders/[id]', { id: p.order_id })}
			class="font-semibold hover:underline"
		>
			{orderName(p)}
		</a>{p.customer_name ? ` · ${p.customer_name}` : ''} ({p.pieces}){/each}
{/snippet}

<div
	class="rounded-lg border border-sky-200 bg-sky-50 px-3 py-2 text-sm dark:border-sky-900 dark:bg-sky-950/40"
	role="status"
>
	{#if done === 'counted'}
		Counted toward {@render orders()}.{#if extra}
			{extra.left_over} left over.{:else if kept}
			{kept} kept as stock.{/if}
	{:else if done === 'not'}
		Marked as not for an order.
	{:else}
		{showPrint ? `${suggestion.print_name}: made` : 'Made'} for an order? Count {suggestion.pieces}
		toward {@render orders()}.
	{/if}
	{#if write}
		<span class="ml-1 inline-flex flex-wrap gap-3" data-write>
			{#if done}
				{#if extra}
					<button type="button" class="link-action" disabled={busy} onclick={() => keep(extra)}>
						Keep as stock
					</button>
				{/if}
				{#if !kept}
					<button type="button" class="link-action" disabled={busy} onclick={undo}>Undo</button>
				{/if}
			{:else}
				<button type="button" class="link-action" disabled={busy} onclick={count}>Count it</button>
				<button type="button" class="link-action" disabled={busy} onclick={notForOrder}>
					Not for an order
				</button>
			{/if}
		</span>
	{/if}
	{#if error}<p class="mt-1 text-red-700 dark:text-red-400">{error}</p>{/if}
</div>
