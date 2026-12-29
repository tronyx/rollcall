<script lang="ts">
	// A credit note: some of an order taken back, with its tax and the
	// refund, naming the invoice it lowers. To print, or download as a PDF.
	import Notice from '#lib/components/Notice.svelte';
	import { resolve } from '$app/paths';
	import { page } from '$app/state';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { InvoiceSettings, Order } from '#lib/api/types.ts';
	import { creditFileName, creditNote } from '#lib/util/creditNote.ts';
	import { invoiceBranded } from '#lib/util/invoicePdf.ts';
	import { dateOnly, money } from '#lib/util/format.ts';
	import { addressLines, orderName } from '#lib/util/orders.ts';
	import { onMount } from 'svelte';

	let order = $state<Order | null>(null);
	let error = $state<string | null>(null);
	let brand = $state<InvoiceSettings>({});

	onMount(async () => {
		try {
			order = await api.order(page.params.id ?? '');
			brand = await api.invoiceSettings().catch(() => ({}));
		} catch (e) {
			error = e instanceof ApiError ? e.message : 'Could not load the order.';
		}
	});

	const credit = $derived(order?.credits?.find((c) => c.id === page.params.credit) ?? null);
	const note = $derived(order && credit ? creditNote(order, credit) : null);
	const branded = $derived(invoiceBranded(brand));

	let making = $state(false);
	let pdfError = $state<string | null>(null);
	async function download() {
		if (!order || !credit) return;
		making = true;
		pdfError = null;
		try {
			const { creditNotePdf } = await import('#lib/util/creditNotePdf.ts');
			(await creditNotePdf({ order, credit, brand })).save(creditFileName(credit));
		} catch {
			pdfError = "The PDF couldn't be made. Print can still save it as a PDF.";
		} finally {
			making = false;
		}
	}
</script>

<svelte:head>
	<title>{note?.title ?? 'Credit note'} · Rollcall</title>
</svelte:head>

{#if error}
	<Notice kind="error">{error}</Notice>
{:else if !order}
	<p class="py-12 text-center text-slate-500 dark:text-slate-400">Loading…</p>
{:else if !credit || !note}
	<Notice kind="error">No such credit note on order {orderName(order)}.</Notice>
{:else}
	<div class="mb-4 flex flex-wrap items-center justify-between gap-2 print:hidden">
		<a
			href={resolve('/shop/orders/[id]', { id: order.id })}
			class="link-action tap-pad inline-block text-sm"
		>
			← Order {orderName(order)}
		</a>
		<div class="flex flex-wrap gap-2">
			<button type="button" class="btn-outline" disabled={making} onclick={download}>
				Download PDF
			</button>
			<button type="button" class="btn-primary" onclick={() => window.print()}>Print</button>
		</div>
	</div>
	{#if pdfError}<div class="mb-4 print:hidden"><Notice kind="error">{pdfError}</Notice></div>{/if}

	<article
		class="invoice-sheet mx-auto max-w-3xl rounded-xl bg-white p-8 text-slate-900 shadow-sm ring-1 ring-slate-200 print:max-w-none print:p-0 print:shadow-none print:ring-0"
	>
		<header class="flex flex-wrap items-start justify-between gap-4">
			{#if branded}
				<div class="max-w-sm">
					{#if brand.logo}
						<img src={brand.logo} alt="" class="mb-2 max-h-20 max-w-56 object-contain" />
					{/if}
					{#if brand.business_name}<p class="text-lg font-bold">{brand.business_name}</p>{/if}
					{#if brand.business_details}
						<p class="text-sm whitespace-pre-line text-slate-600">{brand.business_details}</p>
					{/if}
				</div>
			{/if}
			<div class={branded ? 'text-right' : ''}>
				<h1 class="text-2xl font-bold">{note.title}</h1>
				<p class="mt-1 text-sm text-slate-600">{note.against}</p>
				<p class="text-sm text-slate-600">{dateOnly(credit.credited_on)}</p>
			</div>
		</header>
		{#if order.customer_details.name}
			{@const c = order.customer_details}
			<div class="mt-6 text-sm">
				<p class="text-xs font-semibold tracking-wide text-slate-500 uppercase">For</p>
				{#if c.company}<p class="font-semibold">{c.company}</p>{/if}
				{#if c.name !== c.company}<p class={c.company ? '' : 'font-semibold'}>{c.name}</p>{/if}
				{#if c.billing ?? c.address}
					{#each addressLines(c.billing ?? c.address!).filter((l) => l !== c.name) as line, n (n)}
						<p class="whitespace-pre-line">{line}</p>
					{/each}
				{/if}
				{#if c.email}<p>{c.email}</p>{/if}
			</div>
		{/if}

		{#if note.lines.length}
			<table class="mt-8 w-full text-sm">
				<thead>
					<tr class="border-b border-slate-300 text-left">
						<th class="py-2 font-semibold">Taken back</th>
						<th class="py-2 text-right font-semibold">Qty</th>
						<th class="py-2 text-right font-semibold">Amount</th>
					</tr>
				</thead>
				<tbody>
					{#each note.lines as l, n (n)}
						<tr class="border-b border-slate-100">
							<td class="py-2">{l.label}</td>
							<td class="py-2 text-right tabular-nums">{l.quantity ?? ''}</td>
							<td class="py-2 text-right tabular-nums">{money(l.amount, order.currency)}</td>
						</tr>
					{/each}
				</tbody>
			</table>
		{/if}

		<dl class="mt-4 ml-auto w-64 space-y-1 text-sm">
			{#if note.lines.length}
				<div class="flex justify-between">
					<dt>Subtotal</dt>
					<dd class="tabular-nums">{money(note.subtotal, order.currency)}</dd>
				</div>
			{/if}
			{#each note.added as l (l.label)}
				<div class="flex justify-between">
					<dt>{l.label}</dt>
					<dd class="tabular-nums">{money(l.amount, order.currency)}</dd>
				</div>
			{/each}
			<div class="flex justify-between border-t border-slate-300 pt-1 text-base font-bold">
				<dt>Total credited</dt>
				<dd class="tabular-nums">{money(note.total, order.currency)}</dd>
			</div>
			{#each note.included as l (l.label)}
				<div class="flex justify-between text-xs text-slate-600">
					<dt>{l.label}</dt>
					<dd class="tabular-nums">{money(l.amount, order.currency)}</dd>
				</div>
			{/each}
			{#if note.refund}
				<div class="flex justify-between gap-2">
					<dt>
						Refunded {dateOnly(note.refund.paid_on)}{#if note.refund.method}<span
								class="text-slate-500"
							>
								{' · '}{note.refund.method}
							</span>{/if}
					</dt>
					<dd class="tabular-nums">{money(note.refund.amount, order.currency)}</dd>
				</div>
			{/if}
		</dl>

		<div class="mt-6 space-y-1 text-sm text-slate-600">
			{#if credit.reason}<p>Reason: {credit.reason}</p>{/if}
			{#if credit.note}<p>{credit.note}</p>{/if}
			{#if !note.refund}<p>Not refunded: it lowers what is owed on the order.</p>{/if}
			{#if credit.tax_estimated}<p>The tax is estimated from the order's tax.</p>{/if}
		</div>
	</article>
{/if}
