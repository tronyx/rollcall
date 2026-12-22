<script lang="ts">
	// What an order comes to, and for a saved one what it cost and made.
	import type { NewOrder, Order } from '#lib/api/types.ts';
	import { grams, money } from '#lib/util/format.ts';
	import { totals } from '#lib/util/orders.ts';

	let {
		draft,
		order
	}: {
		/** The order's form, as it is on screen. */
		draft: NewOrder;
		/** The order as saved; null while a new one is being made. */
		order: Order | null;
	} = $props();

	const hint = 'text-xs text-slate-500 dark:text-slate-400';
	const sums = $derived(totals(draft));
</script>

<section class="card" aria-label="Totals">
	<dl class="space-y-1 text-sm">
		<div class="flex justify-between">
			<dt>Items</dt>
			<dd class="tabular-nums">{money(sums.subtotal, draft.currency || 'USD')}</dd>
		</div>
		{#if Number(draft.discount)}
			<div class="flex justify-between">
				<dt>Discount</dt>
				<dd class="tabular-nums">
					−{money(Number(draft.discount), draft.currency || 'USD')}
				</dd>
			</div>
		{/if}
		{#if Number(draft.shipping)}
			<div class="flex justify-between">
				<dt>Shipping</dt>
				<dd class="tabular-nums">{money(Number(draft.shipping), draft.currency || 'USD')}</dd>
			</div>
		{/if}
		{#if Number(draft.tax)}
			<div class="flex justify-between">
				<dt>Tax</dt>
				<dd class="tabular-nums">{money(Number(draft.tax), draft.currency || 'USD')}</dd>
			</div>
		{/if}
		<div
			class="flex justify-between border-t border-slate-200 pt-1 font-semibold dark:border-line-strong"
		>
			<dt>Total</dt>
			<dd class="tabular-nums">{money(sums.total, draft.currency || 'USD')}</dd>
		</div>
	</dl>
	{#if order}
		<dl class="mt-3 space-y-1 border-t border-slate-200 pt-3 text-sm dark:border-line-strong">
			<div class="flex justify-between">
				<dt>Printed</dt>
				<dd class="tabular-nums">{order.printed} of {order.pieces}</dd>
			</div>
			{#if order.cost != null}
				<div class="flex justify-between">
					<dt>Filament and power</dt>
					<dd class="tabular-nums">
						{money(order.cost, order.currency)}
						<span class={hint}>({grams(order.grams)})</span>
					</dd>
				</div>
				<div class="flex justify-between font-semibold">
					<dt>Made</dt>
					<dd
						class="tabular-nums {order.profit != null && order.profit < 0
							? 'text-rose-700 dark:text-rose-400'
							: ''}"
					>
						{money(order.profit ?? 0, order.currency)}
					</dd>
				</div>
				<p class={hint}>
					The items, less the discount and what the linked prints cost. Shipping and tax pass
					through.
				</p>
			{:else}
				<p class={hint}>Link the prints you make for it to see what it cost and what you made.</p>
			{/if}
		</dl>
	{/if}
</section>
