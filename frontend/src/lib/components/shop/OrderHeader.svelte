<script lang="ts">
	// The top of an order's page: who it's for and what's owed, the buttons
	// that move it on, and how far along it is.
	import { resolve } from '$app/paths';
	import type { Order, OrderStatus } from '#lib/api/types.ts';
	import { dateOnly, money } from '#lib/util/format.ts';
	import {
		allPrinted,
		nextAction,
		orderName,
		orderSteps,
		otherAction,
		overdue,
		paymentLate,
		quoteAccepted,
		quoteExpired,
		statusOf
	} from '#lib/util/orders.ts';

	let {
		order,
		busy,
		write,
		oninvoice,
		onemail,
		onremind,
		ontell,
		onduplicate,
		onstep,
		onstatus
	}: {
		/** The saved order; null while a new one is being made. */
		order: Order | null;
		busy: boolean;
		write: boolean;
		/** The invoice or packing slip link was followed: changes are saved first. */
		oninvoice: (e: MouseEvent) => void;
		onemail: () => void;
		/** Write to the customer about what's left to pay. */
		onremind: () => void;
		/** Write to the customer that it has shipped or is ready. */
		ontell: () => void;
		/** Copy it into a new quote. */
		onduplicate: () => void;
		/** The next step was pressed, which may ask for more first. */
		onstep: (status: OrderStatus) => void;
		/** The other step was pressed. */
		onstatus: (status: OrderStatus) => void;
	} = $props();

	const uid = $props.id();
	const step = $derived(order ? nextAction(order) : null);
	const other = $derived(order ? otherAction(order) : null);
	const steps = $derived(order ? orderSteps(order) : []);
	const live = $derived(!!order && order.status !== 'quote' && order.status !== 'cancelled');

	/** Its customer can be told how it's doing: Etsy tells its own. */
	const tellable = $derived(
		!!order &&
			(order.status === 'shipped' || order.status === 'pickup') &&
			order.source?.trim().toLowerCase() !== 'etsy'
	);

	// The less used actions. A disclosure, not a menu, like Find it.
	let open = $state(false);
	let root = $state<HTMLElement>();
	let trigger = $state<HTMLButtonElement>();
	function outside(e: MouseEvent) {
		if (open && root && !root.contains(e.target as Node)) open = false;
	}
	function key(e: KeyboardEvent) {
		if (!open || e.key !== 'Escape') return;
		open = false;
		if (root?.contains(document.activeElement)) trigger?.focus();
	}
	const entry =
		'block w-full rounded-lg px-3 py-2 text-left font-medium text-slate-800 hover:bg-slate-100 dark:text-slate-100 dark:hover:bg-slate-800';
</script>

<svelte:window onclick={outside} onkeydown={key} />

<header class="mb-4">
	<div class="flex flex-wrap items-end justify-between gap-3">
		<div>
			<p class="eyebrow">Order</p>
			<div class="flex flex-wrap items-center gap-3">
				<h1 class="text-2xl font-extrabold tracking-tight sm:text-3xl">
					{order ? `Order ${orderName(order)}` : 'New order'}
				</h1>
				{#if order}
					{@const s = statusOf(order.status)}
					<span class="rounded-full px-2.5 py-0.5 text-sm font-semibold {s.badge}">{s.label}</span>
					{#if quoteAccepted(order)}
						<span
							class="rounded-full px-2.5 py-0.5 text-sm font-semibold text-emerald-800 ring-1 ring-emerald-300 dark:text-emerald-300 dark:ring-emerald-800"
						>
							Accepted
						</span>
					{/if}
					{#if order.paid_at}
						<span
							class="rounded-full px-2.5 py-0.5 text-sm font-semibold text-emerald-800 ring-1 ring-emerald-300 dark:text-emerald-300 dark:ring-emerald-800"
						>
							Paid
						</span>
					{:else if order.amount_paid > 0}
						<span
							class="rounded-full px-2.5 py-0.5 text-sm font-semibold text-amber-800 ring-1 ring-amber-300 dark:text-amber-300 dark:ring-amber-800"
						>
							<span aria-hidden="true">◐</span> Part paid
						</span>
					{/if}
					{#if order.deposit && order.deposit.due > 0}
						<span
							class="rounded-full px-2.5 py-0.5 text-sm font-semibold text-amber-800 ring-1 ring-amber-300 dark:text-amber-300 dark:ring-amber-800"
						>
							Deposit to pay: {money(order.deposit.due, order.currency)}
						</span>
					{/if}
				{/if}
			</div>
			{#if order}
				<p class="mt-1 flex flex-wrap items-center gap-x-4 gap-y-1 text-sm">
					{#if order.customer_id && order.customer_name}
						<a
							class="link-action font-semibold"
							href={resolve('/shop/customers/[id]', { id: order.customer_id })}
						>
							{order.customer_name}
						</a>
					{:else}
						<span class="text-slate-600 dark:text-slate-300">
							{order.customer_name ?? 'No customer'}
						</span>
					{/if}
					{#if order.due_date}
						<span
							class={overdue(order)
								? 'font-semibold text-red-700 dark:text-red-300'
								: 'text-slate-600 dark:text-slate-300'}
						>
							{#if overdue(order)}<span aria-hidden="true">⚠</span> Late:{/if}
							Due {dateOnly(order.due_date)}
						</span>
					{/if}
					{#if order.status === 'quote' && order.valid_until}
						<span
							class={quoteExpired(order)
								? 'font-semibold text-amber-800 dark:text-amber-300'
								: 'text-slate-600 dark:text-slate-300'}
						>
							{#if quoteExpired(order)}<span aria-hidden="true">⚠</span> Quote expired:{/if}
							Valid until {dateOnly(order.valid_until)}
						</span>
					{/if}
					{#if live && order.balance > 0}
						<span class="font-medium tabular-nums">
							{money(order.balance, order.currency)} to pay
						</span>
						{#if order.payment_due_on}
							<span
								class={paymentLate(order)
									? 'font-semibold text-red-700 dark:text-red-300'
									: 'text-slate-600 dark:text-slate-300'}
							>
								{#if paymentLate(order)}<span aria-hidden="true">⚠</span> Payment late:{/if}
								Pay by {dateOnly(order.payment_due_on)}
							</span>
							{#if paymentLate(order) && write}
								<button type="button" class="link-action" disabled={busy} onclick={onremind}>
									Remind
								</button>
							{/if}
						{/if}
					{/if}
				</p>
			{/if}
		</div>
		{#if order}
			<div class="relative flex flex-wrap gap-2" role="group" aria-label="Actions">
				{#if step && write}
					<button
						type="button"
						class="btn-primary"
						disabled={busy}
						onclick={() => onstep(step.status)}
					>
						{step.label}
					</button>
				{/if}
				{#if other && write}
					<button
						type="button"
						class="btn-outline font-semibold"
						disabled={busy}
						onclick={() => onstatus(other.status)}
					>
						{other.label}
					</button>
				{/if}
				<a
					href={resolve('/shop/orders/[id]/invoice', { id: order.id })}
					class="btn-outline font-semibold"
					onclick={oninvoice}
				>
					{order.status === 'quote' ? 'Quote' : 'Invoice'}
				</a>
				{#if write}
					<button type="button" class="btn-outline font-semibold" disabled={busy} onclick={onemail}>
						Email
					</button>
				{/if}
				{#if live || write}
					<span class="inline-flex sm:relative" bind:this={root}>
						<button
							type="button"
							class="btn-outline font-semibold"
							bind:this={trigger}
							aria-label="More actions"
							title="More actions"
							aria-expanded={open}
							aria-controls="more-{uid}"
							onclick={() => (open = !open)}
						>
							<span aria-hidden="true">…</span>
						</button>
						<!-- Against the row of buttons on a phone, so it stays on screen
						     wherever the button wraps to. -->
						<ul
							id="more-{uid}"
							hidden={!open}
							class="absolute top-full right-0 z-30 mt-1 w-44 rounded-xl bg-white p-1 text-sm shadow-lg ring-1 ring-slate-200 dark:bg-overlay dark:ring-line-strong"
						>
							{#if live}
								<li>
									<a
										href="{resolve('/shop/orders/slips')}?ids={order.id}"
										class={entry}
										onclick={(e) => {
											trigger?.focus();
											open = false;
											oninvoice(e);
										}}
									>
										Packing slip
									</a>
								</li>
							{/if}
							{#if tellable && write}
								<li>
									<button
										type="button"
										class={entry}
										disabled={busy}
										onclick={() => {
											trigger?.focus();
											open = false;
											ontell();
										}}
									>
										{order.status === 'pickup' ? 'Email that it’s ready' : 'Email that it shipped'}
									</button>
								</li>
							{/if}
							{#if live && write && order.balance > 0}
								<li>
									<button
										type="button"
										class={entry}
										disabled={busy}
										onclick={() => {
											trigger?.focus();
											open = false;
											onremind();
										}}
									>
										Remind them to pay
									</button>
								</li>
							{/if}
							{#if write}
								<li>
									<button
										type="button"
										class={entry}
										disabled={busy}
										onclick={() => {
											trigger?.focus();
											open = false;
											onduplicate();
										}}
									>
										Duplicate
									</button>
								</li>
							{/if}
						</ul>
					</span>
				{/if}
			</div>
		{/if}
	</div>

	{#if order && steps.length}
		<ol class="mt-4 flex flex-wrap items-center gap-x-2 gap-y-1 text-sm" aria-label="Progress">
			{#each steps as s, n (s.status)}
				<li
					class="flex items-center gap-2 {s.at === 'now'
						? 'font-semibold text-accent-700 dark:text-accent-400'
						: s.at === 'done'
							? 'text-emerald-700 dark:text-emerald-400'
							: 'text-slate-500 dark:text-slate-400'}"
					aria-current={s.at === 'now' ? 'step' : undefined}
				>
					{#if n}<span class="h-px w-4 bg-slate-300 sm:w-8 dark:bg-slate-600" aria-hidden="true"
						></span>{/if}
					<span aria-hidden="true">{s.at === 'done' ? '✓' : s.at === 'now' ? '●' : '○'}</span>
					{#if s.at === 'done'}<span class="sr-only">Done:</span>{/if}
					<span>{s.label}</span>
					{#if s.status === 'printing' && order.pieces}
						<span class="tabular-nums">
							{Math.min(order.printed, order.pieces)} of {order.pieces}
						</span>
					{/if}
				</li>
			{/each}
		</ol>
	{/if}
	{#if order && allPrinted(order) && ['confirmed', 'printing'].includes(order.status)}
		<p class="mt-1 text-sm text-emerald-700 dark:text-emerald-400">
			Everything on this order is printed.
		</p>
	{/if}
</header>
