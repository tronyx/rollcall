<script lang="ts">
	// An order's payments and refunds: what's been paid, what's left, and a
	// form to record another. They're voided, never deleted: a voided one
	// stays, struck through, and no longer counts.
	import { changed, unsaved } from '#lib/state/unsaved.svelte.ts';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { Order, PaymentKind, PaymentMethod } from '#lib/api/types.ts';
	import ConfirmInline from '#lib/components/ConfirmInline.svelte';
	import StripePay from '#lib/components/StripePay.svelte';
	import { dateOnly, money } from '#lib/util/format.ts';
	import { localToday, typedNumber, usualFee } from '#lib/util/orders.ts';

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
	let adding = $state<PaymentKind | null>(null);
	let amount = $state<number | string>('');
	let method = $state('');
	let paidOn = $state(localToday());
	let note = $state('');
	let fee = $state<number | string | null>('');
	/** The payment whose fee is being changed. */
	let feeOf = $state<string | null>(null);
	let newFee = $state<number | string | null>('');
	const usual = $derived(usualFee(methods, method, Number(amount)));
	let busy = $state(false);
	let error = $state<string | null>(null);
	let voiding = $state<string | null>(null);

	// The payment form as it opened, to tell whether anything's changed.
	let opened: unknown = null;
	unsaved(() => !!adding && changed({ amount, method, paidOn, note, fee }, opened), 'the payment');

	function start(kind: PaymentKind) {
		// The deposit first, while it's still to pay.
		const next = order.deposit?.due || order.balance;
		amount = kind === 'payment' && next > 0 ? next : '';
		method = kind === 'payment' ? (methods.find((m) => m.recommended)?.name ?? '') : '';
		paidOn = localToday();
		note = '';
		fee = '';
		error = null;
		adding = kind;
		opened = { amount, method, paidOn, note, fee };
	}

	async function add(e: SubmitEvent) {
		e.preventDefault();
		busy = true;
		error = null;
		try {
			onchanged(
				await api.addPayment(order.id, {
					kind: adding ?? 'payment',
					amount: Number(amount),
					method: method.trim() || null,
					paid_on: paidOn || null,
					note: note.trim() || null,
					fee: adding === 'payment' ? typedNumber(fee) : null
				})
			);
			adding = null;
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not add the payment.';
		} finally {
			busy = false;
		}
	}

	async function saveFee(e: SubmitEvent) {
		e.preventDefault();
		if (!feeOf) return;
		busy = true;
		error = null;
		try {
			onchanged(await api.setPaymentFee(order.id, feeOf, typedNumber(newFee)));
			feeOf = null;
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not save the fee.';
		} finally {
			busy = false;
		}
	}

	async function voidOne(paymentId: string) {
		busy = true;
		error = null;
		try {
			onchanged(await api.voidPayment(order.id, paymentId));
			voiding = null;
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not void the payment.';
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
				{@const refund = p.kind === 'refund'}
				<li>
					<div
						class="flex justify-between gap-2 {p.voided_at ? 'text-slate-400 line-through' : ''}"
					>
						<span>
							{#if refund}Refund{' · '}{/if}{dateOnly(p.paid_on)}{#if p.method}<span class={hint}>
									{' · '}{p.method}
								</span>{/if}
						</span>
						<span class="tabular-nums">{refund ? '−' : ''}{money(p.amount, order.currency)}</span>
					</div>
					{#if p.note}<p class={hint}>{p.note}</p>{/if}
					{#if p.fee != null && feeOf !== p.id}
						<p class="{hint} {p.voided_at ? 'line-through' : ''}">
							Fee {money(p.fee, order.currency)}
						</p>
					{/if}
					{#if p.voided_at}
						<p class={hint}>
							Voided{p.voided_by ? ` by ${p.voided_by}` : ''} on {dateOnly(p.voided_at)}
						</p>
					{:else if write}
						{#if voiding === p.id}
							<ConfirmInline
								message="Void this {refund
									? 'refund'
									: 'payment'}? It stays listed, but no longer counts."
								confirm={refund ? 'Void refund' : 'Void payment'}
								{busy}
								onconfirm={() => voidOne(p.id)}
								oncancel={() => (voiding = null)}
							/>
						{:else if feeOf === p.id}
							<form onsubmit={saveFee} class="mt-1 flex flex-wrap items-end gap-2">
								<label class="block w-28">
									<span class="field-label">Fee ({order.currency})</span>
									<input
										type="number"
										min="0"
										max={p.amount}
										step="0.01"
										bind:value={newFee}
										class="field mt-1 w-full"
									/>
								</label>
								<button type="submit" class="btn-primary" disabled={busy}>Save fee</button>
								<button type="button" class="btn-outline" onclick={() => (feeOf = null)}>
									Cancel
								</button>
							</form>
						{:else}
							<span class="flex gap-3">
								{#if !refund}
									<button
										type="button"
										class="link-action text-xs"
										onclick={() => {
											feeOf = p.id;
											newFee = p.fee ?? '';
											error = null;
										}}
									>
										{p.fee == null ? 'Add fee' : 'Change fee'}
									</button>
								{/if}
								<button
									type="button"
									class="text-xs font-medium text-red-700 hover:underline dark:text-red-400"
									onclick={() => (voiding = p.id)}
								>
									Void
								</button>
							</span>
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
		{#if order.deposit}
			<div class="flex justify-between">
				<dt>
					Deposit{order.deposit.pct != null ? ` (${order.deposit.pct}%)` : ''} of {money(
						order.deposit.amount,
						order.currency
					)}
				</dt>
				<dd
					class="tabular-nums {order.deposit.due > 0
						? 'text-amber-700 dark:text-amber-400'
						: 'text-emerald-700 dark:text-emerald-400'}"
				>
					{#if order.deposit.due > 0}
						{money(order.deposit.due, order.currency)} to pay
					{:else if order.status !== 'cancelled'}
						Paid
					{/if}
				</dd>
			</div>
		{/if}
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
					<span class="field-label">{adding === 'refund' ? 'Refunded on' : 'Paid on'}</span>
					<input type="date" bind:value={paidOn} class="field mt-1 w-full" />
				</label>
				{#if adding === 'payment'}
					<label class="block">
						<span class="field-label">Fee you pay on it</span>
						<input
							type="number"
							min="0"
							step="0.01"
							bind:value={fee}
							placeholder={usual === null ? '' : usual.toFixed(2)}
							class="field mt-1 w-full"
						/>
						{#if usual !== null}
							<span class={hint}>
								Left empty, it's {money(usual, order.currency)}, from {method.trim()}'s fee.
							</span>
						{/if}
					</label>
				{/if}
				<label class="block">
					<span class="field-label">Note</span>
					<input bind:value={note} class="field mt-1 w-full" />
				</label>
				<div class="flex gap-2">
					<button type="submit" class="btn-primary" disabled={busy}>
						{adding === 'refund' ? 'Add refund' : 'Add payment'}
					</button>
					<button type="button" class="btn-outline" onclick={() => (adding = null)}>
						Cancel
					</button>
				</div>
			</form>
		{:else}
			<div class="mt-3 flex flex-wrap gap-2">
				<button type="button" class="btn-add" onclick={() => start('payment')}>
					+ Add payment
				</button>
				{#if order.amount_paid > 0}
					<button type="button" class="btn-add" onclick={() => start('refund')}>
						+ Add refund
					</button>
				{/if}
			</div>
		{/if}
	{/if}
	{#if error}<p class="mt-2 text-sm text-red-700 dark:text-red-400" role="alert">{error}</p>{/if}
	<StripePay {order} {write} {onchanged} />
</section>
