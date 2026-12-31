<script lang="ts">
	// What an order comes to, and for a saved one what it cost and made.
	import type { NewOrder, Order, OrderTotals } from '#lib/api/types.ts';
	import { grams, money } from '#lib/util/format.ts';
	import { depositOn, taxWorkedOut, totals, UNTAXED_REASONS } from '#lib/util/orders.ts';

	let {
		draft,
		order,
		preview = null,
		previewing = false,
		previewError = null
	}: {
		/** The order's form, as it is on screen. */
		draft: NewOrder;
		/** The order as saved; null while a new one is being made. */
		order: Order | null;
		/** What the server worked out for the form, when its tax is worked out. */
		preview?: OrderTotals | null;
		previewing?: boolean;
		previewError?: string | null;
	} = $props();

	const hint = 'text-xs text-slate-500 dark:text-slate-400';
	const local = $derived(totals(draft));
	/** Worked out on the server: shown only once it's back, never an old one as final. */
	const remote = $derived(taxWorkedOut(draft));
	const ready = $derived(!remote || (!!preview && !previewing && !previewError));
	const sums = $derived(
		remote && preview
			? { subtotal: preview.subtotal, total: preview.total }
			: { subtotal: local.subtotal, total: local.total }
	);
	const details = $derived(remote ? (preview?.tax_details ?? null) : null);
	const tax = $derived(remote ? (preview?.tax ?? 0) : Number(draft.tax) || 0);
	const included = $derived(remote ? (preview?.tax_included ?? 0) : 0);
	const taxName = $derived.by(() => {
		if (!details) return 'Tax';
		if (draft.tax_details?.mode === 'untaxed') return 'No tax';
		return `${details.label} ${+Number(details.total_rate).toFixed(6)}%`;
	});
	const reason = $derived(
		draft.tax_details?.mode === 'untaxed'
			? UNTAXED_REASONS.find((r) => r.value === draft.tax_details?.untaxed_reason)?.label
			: null
	);
	const currency = $derived(draft.currency || 'USD');
	/** What the saved order cost besides its prints. */
	const besides = $derived(
		order
			? [
					{ label: 'Payment fees', amount: order.fees ?? 0 },
					{ label: 'Postage', amount: order.postage ?? 0 },
					{ label: 'Other costs', amount: (order.costs ?? []).reduce((s, c) => s + c.amount, 0) },
					{ label: 'Your time', amount: order.labor_cost ?? 0 }
				].filter((c) => c.amount)
			: []
	);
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
		{#if remote && !ready}
			<div class="flex justify-between">
				<dt>Tax</dt>
				<dd class={hint} role="status">
					{previewError ? 'Not worked out' : 'Working it out…'}
				</dd>
			</div>
		{:else if reason}
			<div class="flex justify-between">
				<dt>No tax</dt>
				<dd class={hint}>{reason}</dd>
			</div>
		{:else if tax}
			<div class="flex justify-between">
				<dt>{taxName}</dt>
				<dd class="tabular-nums">{money(tax, currency)}</dd>
			</div>
		{/if}
		<div
			class="flex justify-between border-t border-slate-200 pt-1 font-semibold dark:border-line-strong"
		>
			<dt>Total</dt>
			<dd class="tabular-nums">{ready ? money(sums.total, currency) : '…'}</dd>
		</div>
		{#if ready && included}
			<div class="flex justify-between">
				<dt class={hint}>Includes {taxName}</dt>
				<dd class="{hint} tabular-nums">{money(included, currency)}</dd>
			</div>
		{/if}
		{#if draft.deposit}
			<div class="flex justify-between">
				<dt>Deposit{draft.deposit.pct != null ? ` (${draft.deposit.pct}%)` : ''}</dt>
				<dd class="tabular-nums">
					{ready ? money(depositOn(draft.deposit, sums.total), currency) : '…'}
				</dd>
			</div>
		{/if}
	</dl>
	{#if remote && previewError}
		<p class="mt-2 text-sm text-red-700 dark:text-red-400" role="alert">{previewError}</p>
	{/if}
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
				{#each besides as c (c.label)}
					<div class="flex justify-between">
						<dt>{c.label}</dt>
						<dd class="tabular-nums">{money(c.amount, order.currency)}</dd>
					</div>
				{/each}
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
					{#if order.postage != null}
						The items and the shipping, less the discount and these costs. Tax passes through.
					{:else}
						The items, less the discount and {besides.length
							? 'these costs'
							: 'what the linked prints cost'}. Shipping and tax pass through.
					{/if}
				</p>
			{:else}
				<p class={hint}>Link the prints you make for it to see what it cost and what you made.</p>
			{/if}
		</dl>
	{/if}
</section>
