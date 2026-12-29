<script lang="ts">
	// Packing slips, a page an order, to print or save as a PDF: where it
	// goes and what's in the box, with no prices. `?ids=` names the orders.
	import Notice from '#lib/components/Notice.svelte';
	import { resolve } from '$app/paths';
	import { page } from '$app/state';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { InvoiceSettings, Order } from '#lib/api/types.ts';
	import { invoiceBranded } from '#lib/util/invoicePdf.ts';
	import { orderName } from '#lib/util/orders.ts';
	import { slipFileName, slipOf, slipsPdf } from '#lib/util/slipPdf.ts';
	import { onMount } from 'svelte';

	let orders = $state<Order[] | null>(null);
	let error = $state<string | null>(null);
	let brand = $state<InvoiceSettings>({});

	onMount(async () => {
		const ids = (page.url.searchParams.get('ids') ?? '').split(',').filter(Boolean);
		if (!ids.length) {
			error = 'No orders were picked.';
			return;
		}
		try {
			const [got, b] = await Promise.all([
				Promise.all(ids.map((id) => api.order(id))),
				api.invoiceSettings().catch(() => ({}))
			]);
			orders = got;
			brand = b;
		} catch (e) {
			error = e instanceof ApiError ? e.message : 'Could not load the orders.';
		}
	});

	let making = $state(false);
	let pdfError = $state<string | null>(null);
	async function download() {
		if (!orders) return;
		making = true;
		pdfError = null;
		try {
			(await slipsPdf({ orders, brand })).save(slipFileName(orders));
		} catch {
			pdfError = "The PDF couldn't be made. Print can still save it as a PDF.";
		} finally {
			making = false;
		}
	}

	const branded = $derived(invoiceBranded(brand));
</script>

<svelte:head>
	<title>
		{orders?.length === 1 ? `Packing slip ${orderName(orders[0])}` : 'Packing slips'} · Rollcall
	</title>
</svelte:head>

{#if error}
	<Notice kind="error">{error}</Notice>
{:else if !orders}
	<p class="py-12 text-center text-slate-500 dark:text-slate-400">Loading…</p>
{:else}
	<div class="mb-4 flex flex-wrap items-center justify-between gap-2 print:hidden">
		{#if orders.length === 1}
			<a
				href={resolve('/shop/orders/[id]', { id: orders[0].id })}
				class="link-action tap-pad inline-block text-sm"
			>
				← Order {orderName(orders[0])}
			</a>
		{:else}
			<a href={resolve('/shop/orders')} class="link-action tap-pad inline-block text-sm">
				← Orders
			</a>
		{/if}
		<div class="flex flex-wrap gap-2">
			<button type="button" class="btn-outline" disabled={making} onclick={download}>
				Download PDF
			</button>
			<button type="button" class="btn-primary" onclick={() => window.print()}>Print</button>
		</div>
	</div>
	{#if pdfError}<div class="mb-4 print:hidden"><Notice kind="error">{pdfError}</Notice></div>{/if}

	<div class="space-y-6 print:space-y-0">
		{#each orders as order (order.id)}
			{@const s = slipOf(order, brand)}
			<article
				class="mx-auto max-w-3xl rounded-xl bg-white p-8 text-slate-900 shadow-sm ring-1 ring-slate-200 print:max-w-none print:break-after-page print:p-0 print:shadow-none print:ring-0"
			>
				<header class="flex flex-wrap items-start justify-between gap-4">
					{#if branded}
						<div class="max-w-sm">
							{#if brand.logo}
								<img src={brand.logo} alt="" class="mb-2 max-h-20 max-w-56 object-contain" />
							{/if}
							{#if brand.business_name}<p class="text-lg font-bold">{brand.business_name}</p>{/if}
						</div>
					{/if}
					<div class="text-right">
						<h1 class="text-2xl font-bold">Packing slip</h1>
						<p class="mt-1 text-sm text-slate-600">{s.dated}</p>
						{#if s.source}<p class="text-sm text-slate-600">{s.source}</p>{/if}
					</div>
				</header>
				{#if s.to.length}
					<div class="mt-6">
						<p class="text-xs font-semibold tracking-wide text-slate-500 uppercase">{s.heading}</p>
						{#each s.to as line, n (n)}
							<p class={n === 0 ? 'text-lg font-semibold' : 'text-lg'}>{line}</p>
						{/each}
					</div>
				{/if}
				<table class="mt-8 w-full text-sm">
					<thead>
						<tr class="border-b border-slate-300 text-left">
							<th class="py-2 font-semibold">Item</th>
							<th class="py-2 text-right font-semibold">Qty</th>
						</tr>
					</thead>
					<tbody>
						{#each s.items as i, n (n)}
							<tr class="border-b border-slate-100">
								<td class="py-2">
									{i.description}
									{#if i.detail}<span class="block text-xs text-slate-500">{i.detail}</span>{/if}
								</td>
								<td class="py-2 text-right text-base font-semibold tabular-nums">{i.quantity}</td>
							</tr>
						{/each}
					</tbody>
					<tfoot>
						<tr>
							<td class="py-2 text-right font-semibold" colspan="2">
								{s.pieces}
								{s.pieces === 1 ? 'piece' : 'pieces'}
							</td>
						</tr>
					</tfoot>
				</table>
				{#if s.note}
					<p class="mt-10 text-center whitespace-pre-line text-slate-700 italic">{s.note}</p>
				{/if}
			</article>
		{/each}
	</div>
{/if}
