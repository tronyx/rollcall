<script lang="ts">
	// An order's payments: what's been paid, what's left, and a form to
	// record another.
	import { changed, unsaved } from '#lib/state/unsaved.svelte.ts';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { Order, PaymentMethod } from '#lib/api/types.ts';
	import ConfirmInline from '#lib/components/ConfirmInline.svelte';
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
	let adding = $state(false);
	let amount = $state<number | string>('');
	let method = $state('');
	let paidOn = $state(localToday());
	let note = $state('');
	let busy = $state(false);
	let error = $state<string | null>(null);
	let deleting = $state<string | null>(null);

	// The payment form as it opened, to tell whether anything's changed.
	let opened: unknown = null;
	unsaved(() => adding && changed({ amount, method, paidOn, note }, opened), 'the payment');

	function start() {
		amount = order.balance > 0 ? order.balance : '';
		method = methods.find((m) => m.recommended)?.name ?? '';
		paidOn = localToday();
		note = '';
		error = null;
		adding = true;
		opened = { amount, method, paidOn, note };
	}

	async function add(e: SubmitEvent) {
		e.preventDefault();
		busy = true;
		error = null;
		try {
			onchanged(
				await api.addPayment(order.id, {
					amount: Number(amount),
					method: method.trim() || null,
					paid_on: paidOn || null,
					note: note.trim() || null
				})
			);
			adding = false;
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not add the payment.';
		} finally {
			busy = false;
		}
	}

	async function remove(paymentId: string) {
		busy = true;
		error = null;
		try {
			onchanged(await api.deletePayment(order.id, paymentId));
			deleting = null;
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not delete the payment.';
		} finally {
			busy = false;
		}
	}
</script>

<section class="card" aria-label="Payments">
	<h2 class="mb-2 font-semibold">Payments</h2>
	{#if order.payments.length}
		<ul class="space-y-2 text-sm">
			{#each order.payments as p (p.id)}
				<li>
					<div class="flex justify-between gap-2">
						<span>
							{dateOnly(p.paid_on)}{#if p.method}<span class={hint}>{' · '}{p.method}</span>{/if}
						</span>
						<span class="tabular-nums">{money(p.amount, order.currency)}</span>
					</div>
					{#if p.note}<p class={hint}>{p.note}</p>{/if}
					{#if write}
						{#if deleting === p.id}
							<ConfirmInline
								message="Delete this payment?"
								confirm="Delete"
								{busy}
								onconfirm={() => remove(p.id)}
								oncancel={() => (deleting = null)}
							/>
						{:else}
							<button
								type="button"
								class="text-xs font-medium text-red-700 hover:underline dark:text-red-400"
								onclick={() => (deleting = p.id)}
							>
								Delete
							</button>
						{/if}
					{/if}
				</li>
			{/each}
		</ul>
	{:else}
		<p class={hint}>Nothing paid yet.</p>
	{/if}
	<dl class="mt-3 space-y-1 border-t border-slate-200 pt-3 text-sm dark:border-line-strong">
		<div class="flex justify-between">
			<dt>Paid</dt>
			<dd class="tabular-nums">{money(order.amount_paid, order.currency)}</dd>
		</div>
		<div class="flex justify-between font-semibold">
			<dt>{order.balance < 0 ? 'Overpaid' : 'Balance due'}</dt>
			<dd
				class="tabular-nums {order.balance > 0
					? 'text-amber-700 dark:text-amber-400'
					: 'text-emerald-700 dark:text-emerald-400'}"
			>
				{money(Math.abs(order.balance), order.currency)}
			</dd>
		</div>
	</dl>

	{#if write}
		{#if adding}
			<form onsubmit={add} class="mt-3 grid gap-2">
				<label class="block">
					<span class="field-label">Amount *</span>
					<input
						type="number"
						min="0.01"
						step="0.01"
						required
						bind:value={amount}
						class="field mt-1 w-full"
					/>
				</label>
				<label class="block">
					<span class="field-label">How</span>
					<input
						bind:value={method}
						list="payment-methods"
						placeholder="Cash, Venmo, card…"
						class="field mt-1 w-full"
					/>
					<datalist id="payment-methods">
						{#each methods as m (m.id)}<option value={m.name}></option>{/each}
					</datalist>
				</label>
				<label class="block">
					<span class="field-label">Paid on</span>
					<input type="date" bind:value={paidOn} class="field mt-1 w-full" />
				</label>
				<label class="block">
					<span class="field-label">Note</span>
					<input bind:value={note} class="field mt-1 w-full" />
				</label>
				<div class="flex gap-2">
					<button type="submit" class="btn-primary" disabled={busy}>Add payment</button>
					<button type="button" class="btn-outline" onclick={() => (adding = false)}>
						Cancel
					</button>
				</div>
			</form>
		{:else}
			<button type="button" class="btn-add mt-3" onclick={start}>+ Add payment</button>
		{/if}
	{/if}
	{#if error}<p class="mt-2 text-sm text-red-700 dark:text-red-400" role="alert">{error}</p>{/if}
</section>
