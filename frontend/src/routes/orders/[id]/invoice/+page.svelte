<script lang="ts">
	// An order as a quote or invoice to print or save as a PDF from the
	// browser's print dialog.
	import Notice from '#lib/components/Notice.svelte';
	import { resolve } from '$app/paths';
	import { page } from '$app/state';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { Customer, Order } from '#lib/api/types.ts';
	import { dateOnly, dayOf, money } from '#lib/util/format.ts';
	import { addressLines, orderName } from '#lib/util/orders.ts';
	import { onMount } from 'svelte';

	let order = $state<Order | null>(null);
	let customer = $state<Customer | null>(null);
	let error = $state<string | null>(null);

	onMount(async () => {
		try {
			order = await api.order(page.params.id ?? '');
			if (order.customer_id) customer = await api.customer(order.customer_id).catch(() => null);
		} catch (e) {
			error = e instanceof ApiError ? e.message : 'Could not load the order.';
		}
	});

	const kind = $derived(order?.status === 'quote' ? 'Quote' : 'Invoice');
</script>

<svelte:head>
	<title>{order ? `${kind} ${orderName(order)}` : 'Invoice'} · Rollcall</title>
</svelte:head>

{#if error}
	<Notice kind="error">{error}</Notice>
{:else if !order}
	<p class="py-12 text-center text-slate-500 dark:text-slate-400">Loading…</p>
{:else}
	<div class="mb-4 flex flex-wrap items-center justify-between gap-2 print:hidden">
		<a href={resolve('/orders/[id]', { id: order.id })} class="link-action text-sm">
			← Order {orderName(order)}
		</a>
		<button type="button" class="btn-primary" onclick={() => window.print()}>
			Print or save as PDF
		</button>
	</div>

	<article
		class="mx-auto max-w-3xl rounded-xl bg-white p-8 text-slate-900 shadow-sm ring-1 ring-slate-200 print:max-w-none print:p-0 print:shadow-none print:ring-0"
	>
		<header class="flex flex-wrap items-start justify-between gap-4">
			<div>
				<h1 class="text-2xl font-bold">{kind} {orderName(order)}</h1>
				<p class="mt-1 text-sm text-slate-600">
					{dayOf(order.created_at)}{#if order.due_date}
						{' · '}Due {dateOnly(order.due_date)}{/if}
				</p>
				{#if order.source || order.external_ref}
					<p class="text-sm text-slate-600">
						{order.source ?? ''}{order.source && order.external_ref ? ' ' : ''}{order.external_ref
							? `#${order.external_ref}`
							: ''}
					</p>
				{/if}
			</div>
			{#if customer}
				<div class="text-sm">
					<p class="font-semibold">{customer.name}</p>
					{#if order.address}
						{#each addressLines(order.address).filter((l) => l !== customer?.name) as line, n (n)}
							<p class="whitespace-pre-line">{line}</p>
						{/each}
					{/if}
					{#if customer.email}<p>{customer.email}</p>{/if}
					{#if customer.phone}<p>{customer.phone}</p>{/if}
				</div>
			{/if}
		</header>

		<table class="mt-8 w-full text-sm">
			<thead>
				<tr class="border-b border-slate-300 text-left">
					<th class="py-2 font-semibold">Item</th>
					<th class="py-2 text-right font-semibold">Qty</th>
					<th class="py-2 text-right font-semibold">Price</th>
					<th class="py-2 text-right font-semibold">Amount</th>
				</tr>
			</thead>
			<tbody>
				{#each order.items as i (i.id)}
					<tr class="border-b border-slate-100">
						<td class="py-2">
							{i.description}
							{#if i.filament_name}<span class="block text-xs text-slate-500">
									{i.filament_name}
								</span>{/if}
						</td>
						<td class="py-2 text-right tabular-nums">{i.quantity}</td>
						<td class="py-2 text-right tabular-nums">{money(i.unit_price, order.currency)}</td>
						<td class="py-2 text-right tabular-nums">
							{money(i.unit_price * i.quantity, order.currency)}
						</td>
					</tr>
				{/each}
			</tbody>
		</table>

		<dl class="mt-4 ml-auto w-64 space-y-1 text-sm">
			<div class="flex justify-between">
				<dt>Subtotal</dt>
				<dd class="tabular-nums">{money(order.subtotal, order.currency)}</dd>
			</div>
			{#if order.discount}
				<div class="flex justify-between">
					<dt>Discount</dt>
					<dd class="tabular-nums">−{money(order.discount, order.currency)}</dd>
				</div>
			{/if}
			{#if order.shipping}
				<div class="flex justify-between">
					<dt>Shipping</dt>
					<dd class="tabular-nums">{money(order.shipping, order.currency)}</dd>
				</div>
			{/if}
			{#if order.tax}
				<div class="flex justify-between">
					<dt>Tax</dt>
					<dd class="tabular-nums">{money(order.tax, order.currency)}</dd>
				</div>
			{/if}
			<div class="flex justify-between border-t border-slate-300 pt-1 text-base font-bold">
				<dt>Total</dt>
				<dd class="tabular-nums">{money(order.total, order.currency)}</dd>
			</div>
			{#if order.paid_at}
				<div class="flex justify-between text-emerald-700">
					<dt>Paid</dt>
					<dd>{dayOf(order.paid_at)}</dd>
				</div>
			{/if}
		</dl>

		{#if order.tracking}
			<p class="mt-6 text-sm">
				Shipped{order.carrier ? ` with ${order.carrier}` : ''}, tracking number
				<span class="font-mono">{order.tracking}</span>.
			</p>
		{/if}
	</article>
{/if}
