<script lang="ts">
	// An order's credit notes: what was taken back, each with a page of its
	// own, and a form to take more back. The server works out each one's
	// tax from the order's rate; the money is refunded in the same step
	// unless the seller says not to.
	import { resolve } from '$app/paths';
	import { changed, unsaved } from '#lib/state/unsaved.svelte.ts';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { NewCredit, Order, PaymentMethod } from '#lib/api/types.ts';
	import { creditLeft, creditNumber } from '#lib/util/creditNote.ts';
	import { dateOnly, money } from '#lib/util/format.ts';
	import { localToday } from '#lib/util/orders.ts';

	let {
		order,
		methods,
		write,
		onchanged
	}: {
		order: Order;
		methods: PaymentMethod[];
		write: boolean;
		onchanged: (o: Order) => void;
	} = $props();

	const hint = 'text-xs text-slate-500 dark:text-slate-400';
	type Kind = 'items' | 'amount' | 'tax';
	let open = $state(false);
	let kind = $state<Kind>('items');
	let counts = $state<Record<string, number | string>>({});
	let shipping = $state(false);
	let amount = $state<number | string>('');
	let taxPart = $state<number | string>('');
	let taxOnly = $state<number | string>('');
	let reason = $state('');
	let on = $state(localToday());
	let refund = $state(true);
	let method = $state('');
	let busy = $state(false);
	let error = $state<string | null>(null);

	const left = $derived(creditLeft(order));
	const typed = $derived(order.tax_mode !== 'rate');
	const credits = $derived(order.credits ?? []);
	const shown = $derived(order.status !== 'quote' && (write || credits.length > 0));

	const form = () => ({
		kind,
		counts,
		shipping,
		amount,
		taxPart,
		taxOnly,
		reason,
		on,
		refund,
		method
	});
	let opened: unknown = null;
	unsaved(() => open && changed(form(), opened), 'the credit note');

	function start() {
		kind = 'items';
		counts = Object.fromEntries(order.items.map((i) => [i.id, '']));
		shipping = false;
		amount = '';
		taxPart = '';
		taxOnly = '';
		reason = '';
		on = localToday();
		refund = order.amount_paid > 0;
		method = '';
		error = null;
		open = true;
		opened = $state.snapshot(form());
	}

	const num = (v: number | string) => (v === '' || v == null ? null : Number(v));

	async function add(e: SubmitEvent) {
		e.preventDefault();
		const body: NewCredit = {
			credited_on: on || null,
			reason: reason.trim() || null,
			refund,
			method: refund ? method.trim() || null : null
		} as NewCredit;
		if (kind === 'items') {
			body.items = order.items
				.map((i) => ({ item_id: i.id, quantity: num(counts[i.id] ?? '') ?? 0 }))
				.filter((i) => i.quantity > 0);
			body.shipping = shipping;
		} else if (kind === 'amount') {
			body.amount = num(amount);
			if (typed && num(taxPart) != null) body.tax = num(taxPart);
		} else {
			body.tax_only = num(taxOnly);
		}
		busy = true;
		error = null;
		try {
			onchanged(await api.addCredit(order.id, body));
			open = false;
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not add the credit note.';
		} finally {
			busy = false;
		}
	}
</script>

{#if shown}
	<section class="card" aria-label="Credit notes">
		<h2 class="mb-2 font-semibold">Credit notes</h2>
		{#if credits.length}
			<ul class="space-y-2 text-sm">
				{#each credits as c (c.id)}
					<li>
						<div class="flex justify-between gap-2">
							<a
								href={resolve('/shop/orders/[id]/credits/[credit]', { id: order.id, credit: c.id })}
								class="link-action"
							>
								{creditNumber(c)}
							</a>
							<span class="tabular-nums">−{money(c.money, order.currency)}</span>
						</div>
						<p class={hint}>
							{dateOnly(c.credited_on)}{#if c.tax}{' · '}{money(c.tax, order.currency)} tax{#if c.tax_estimated}
									(estimated){/if}{/if}{#if !c.refund_id}{' · '}not refunded{/if}
						</p>
						{#if c.reason}<p class={hint}>{c.reason}</p>{/if}
					</li>
				{/each}
			</ul>
			<dl class="mt-3 space-y-1 border-t border-slate-200 pt-3 text-sm dark:border-line-strong">
				<div class="flex justify-between">
					<dt>Invoiced</dt>
					<dd class="tabular-nums">{money(order.total, order.currency)}</dd>
				</div>
				<div class="flex justify-between font-semibold">
					<dt>Comes to now</dt>
					<dd class="tabular-nums">{money(order.net_total, order.currency)}</dd>
				</div>
			</dl>
		{:else}
			<p class={hint}>
				Take back items, the shipping or an amount, with its tax, on a credit note of its own.
			</p>
		{/if}

		{#if write}
			{#if open}
				<form onsubmit={add} class="mt-3 grid gap-2">
					<label class="block">
						<span class="field-label">What comes back</span>
						<select bind:value={kind} class="field mt-1 w-full">
							<option value="items">Items or the shipping</option>
							<option value="amount">An amount</option>
							<option value="tax">Only the tax</option>
						</select>
					</label>
					{#if kind === 'items'}
						{#each order.items as i (i.id)}
							{@const most = left.items.get(i.id) ?? 0}
							{#if most > 0}
								<label class="flex items-center justify-between gap-2 text-sm">
									<span>{i.description}, {most} left</span>
									<input
										type="number"
										min="0"
										max={most}
										step="1"
										bind:value={counts[i.id]}
										class="field w-20"
									/>
								</label>
							{/if}
						{/each}
						{#if left.shipping}
							<label class="flex items-center gap-2 text-sm">
								<input type="checkbox" bind:checked={shipping} />
								Shipping ({money(order.shipping, order.currency)})
							</label>
						{/if}
					{:else if kind === 'amount'}
						<label class="block">
							<span class="field-label">Amount, tax included *</span>
							<input
								type="number"
								min="0.01"
								step="0.01"
								required
								bind:value={amount}
								class="field mt-1 w-full"
							/>
						</label>
						{#if typed && order.tax > 0}
							<label class="block">
								<span class="field-label">Of which tax</span>
								<input
									type="number"
									min="0"
									step="0.01"
									bind:value={taxPart}
									class="field mt-1 w-full"
								/>
								<span class={hint}>Left blank, it's estimated from the order's tax.</span>
							</label>
						{/if}
					{:else}
						<label class="block">
							<span class="field-label">Tax back *</span>
							<input
								type="number"
								min="0.01"
								step="0.01"
								required
								bind:value={taxOnly}
								class="field mt-1 w-full"
							/>
							<span class={hint}>Such as for a tax exemption certificate that came late.</span>
						</label>
					{/if}
					<label class="block">
						<span class="field-label">Reason</span>
						<input bind:value={reason} class="field mt-1 w-full" />
					</label>
					<label class="block">
						<span class="field-label">Dated</span>
						<input type="date" bind:value={on} class="field mt-1 w-full" />
					</label>
					<label class="flex items-center gap-2 text-sm">
						<input type="checkbox" bind:checked={refund} />
						Refund the money (at most what was paid)
					</label>
					{#if refund}
						<label class="block">
							<span class="field-label">Refunded how</span>
							<input
								bind:value={method}
								list="credit-methods"
								placeholder="Cash, Venmo, card…"
								class="field mt-1 w-full"
							/>
							<datalist id="credit-methods">
								{#each methods as m (m.id)}<option value={m.name}></option>{/each}
							</datalist>
						</label>
					{:else}
						<p class={hint}>It lowers what the customer owes instead.</p>
					{/if}
					<div class="flex gap-2">
						<button type="submit" class="btn-primary" disabled={busy}>Add credit note</button>
						<button type="button" class="btn-outline" onclick={() => (open = false)}>
							Cancel
						</button>
					</div>
				</form>
			{:else}
				<div class="mt-3">
					<button type="button" class="btn-add" onclick={start}>+ Take back</button>
				</div>
			{/if}
		{/if}
		{#if error}<p class="mt-2 text-sm text-red-700 dark:text-red-400" role="alert">{error}</p>{/if}
	</section>
{/if}
