<script lang="ts">
	// An order as a quote or invoice to print or save as a PDF from the
	// browser's print dialog.
	import Notice from '#lib/components/Notice.svelte';
	import { resolve } from '$app/paths';
	import { page } from '$app/state';
	import { api, ApiError } from '#lib/api/client.ts';
	import type {
		CustomerDetails,
		InvoiceSettings,
		Order,
		PaymentMethod,
		TaxSettings
	} from '#lib/api/types.ts';
	import { invoiceTax } from '#lib/util/invoiceTax.ts';
	import { dateOnly, money } from '#lib/util/format.ts';
	import {
		addressLines,
		orderName,
		paymentsOn,
		surchargeOn,
		surchargeText
	} from '#lib/util/orders.ts';
	import {
		invoiceBranded,
		invoiceClosing,
		invoiceDated,
		invoiceAsks,
		invoiceDeposit,
		invoiceFileName,
		invoiceKind,
		invoiceNumber,
		invoicePdf,
		payLink,
		pdfBase64,
		shownLink,
		waysToPay
	} from '#lib/util/invoicePdf.ts';
	import { qrPath } from '#lib/util/label.ts';
	import { onMount } from 'svelte';

	let order = $state<Order | null>(null);
	let error = $state<string | null>(null);
	let methods = $state<PaymentMethod[]>([]);
	let brand = $state<InvoiceSettings>({});
	let tax = $state<TaxSettings | null>(null);

	onMount(async () => {
		try {
			order = await api.order(page.params.id ?? '');
			[methods, brand, tax] = await Promise.all([
				api.paymentMethods().catch(() => []),
				api.invoiceSettings().catch(() => ({})),
				api.taxSettings().catch(() => null)
			]);
		} catch (e) {
			error = e instanceof ApiError ? e.message : 'Could not load the order.';
		}
	});

	let making = $state(false);
	// Said above the invoice, which stays: only the file failed.
	let pdfError = $state<string | null>(null);
	/** The invoice as a PDF file, the same one an email attaches. */
	async function download() {
		if (!order) return;
		making = true;
		pdfError = null;
		try {
			const pdf = await invoicePdf({ order, brand, methods, tax });
			pdf.save(invoiceFileName(order));
			// A copy is kept on the order. The download has happened either
			// way, so a copy that can't be kept says nothing.
			api.keepDocument(order.id, pdfBase64(pdf)).catch(() => {});
		} catch {
			pdfError = "The PDF couldn't be made. Print can still save it as a PDF.";
		} finally {
			making = false;
		}
	}

	// The same choices the PDF makes (util/invoicePdf.ts), so the two agree.
	const branded = $derived(invoiceBranded(brand));
	const closing = $derived(order ? invoiceClosing(order, brand) : '');
	const taxed = $derived(order ? invoiceTax(order, tax) : null);
	const kind = $derived(taxed?.title ?? (order ? invoiceKind(order) : 'Invoice'));
	const due = $derived(order ? invoiceAsks(order) : 0);
	const deposit = $derived(order ? invoiceDeposit(order) : null);
	const ways = $derived(order ? waysToPay(methods, order) : []);
</script>

<svelte:head>
	<title>{order ? `${kind} ${invoiceNumber(order)}` : 'Invoice'} · Rollcall</title>
</svelte:head>

{#snippet billTo(c: CustomerDetails)}
	<div class="text-sm">
		<!-- Named when branded, or when it ships somewhere else. -->
		{#if branded || (c.billing && c.address)}<p
				class="text-xs font-semibold tracking-wide text-slate-500 uppercase"
			>
				{kind === 'Quote' ? 'For' : 'Bill to'}
			</p>{/if}
		{#if c.company}<p class="font-semibold">{c.company}</p>{/if}
		{#if c.name !== c.company}<p class={c.company ? '' : 'font-semibold'}>{c.name}</p>{/if}
		{#if c.billing ?? c.address}
			{#each addressLines(c.billing ?? c.address!).filter((l) => l !== c.name) as line, n (n)}
				<p class="whitespace-pre-line">{line}</p>
			{/each}
		{/if}
		{#if c.email}<p>{c.email}</p>{/if}
		{#if c.phone}<p>{c.phone}</p>{/if}
	</div>
	{#if c.billing && c.address}
		<!-- Billed somewhere else: where it goes is said too. -->
		<div class="text-sm">
			<p class="text-xs font-semibold tracking-wide text-slate-500 uppercase">
				{order?.delivery_method === 'pickup' ? 'Address' : 'Ship to'}
			</p>
			{#each addressLines(c.address, c.name) as line, n (n)}
				<p class="whitespace-pre-line">{line}</p>
			{/each}
		</div>
	{/if}
{/snippet}

{#if error}
	<Notice kind="error">{error}</Notice>
{:else if !order}
	<p class="py-12 text-center text-slate-500 dark:text-slate-400">Loading…</p>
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
				<h1 class="text-2xl font-bold">{kind} {invoiceNumber(order)}</h1>
				<p class="mt-1 text-sm text-slate-600">
					{invoiceDated(order)}
				</p>
				{#if order.source || order.external_ref}
					<p class="text-sm text-slate-600">
						{order.source ?? ''}{order.source && order.external_ref ? ' ' : ''}{order.external_ref
							? `#${order.external_ref}`
							: ''}
					</p>
				{/if}
			</div>
			{#if order.customer_details.name && !branded}
				{@render billTo(order.customer_details)}
			{/if}
		</header>
		{#if order.customer_details.name && branded}
			<div class="mt-6 flex flex-wrap gap-x-12 gap-y-4">
				{@render billTo(order.customer_details)}
			</div>
		{/if}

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
							{#if taxed?.untaxedItems.has(i.id)}<span class="block text-xs text-slate-500">
									No tax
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
			{#each taxed?.added ?? [] as l (l.label)}
				<div class="flex justify-between">
					<dt>{l.label}</dt>
					<dd class="tabular-nums">{money(l.amount, order.currency)}</dd>
				</div>
			{/each}
			{#if paymentsOn(order).length || order.credits?.length}
				<div class="flex justify-between border-t border-slate-300 pt-1 font-semibold">
					<dt>Total</dt>
					<dd class="tabular-nums">{money(order.total, order.currency)}</dd>
				</div>
				{@render inside(order.currency)}
				<!-- What was taken back, so the balance adds up. -->
				{#each order.credits ?? [] as c (c.id)}
					<div class="flex justify-between gap-2">
						<dt>Credit note CN-{c.number} {dateOnly(c.credited_on)}</dt>
						<dd class="tabular-nums">−{money(c.money, order.currency)}</dd>
					</div>
				{/each}
				{#each paymentsOn(order) as p (p.id)}
					<div class="flex justify-between gap-2">
						<dt>
							{p.kind === 'refund' ? 'Refunded' : 'Paid'}
							{dateOnly(p.paid_on)}{#if p.method}<span class="text-slate-500">
									{' · '}{p.method}
								</span>{/if}
						</dt>
						<dd class="tabular-nums">
							{p.kind === 'refund' ? '' : '−'}{money(p.amount, order.currency)}
						</dd>
					</div>
				{/each}
				<div class="flex justify-between border-t border-slate-300 pt-1 text-base font-bold">
					<dt>{order.balance < 0 ? 'Overpaid' : 'Balance due'}</dt>
					<dd class="tabular-nums">{money(Math.abs(order.balance), order.currency)}</dd>
				</div>
			{:else}
				<div class="flex justify-between border-t border-slate-300 pt-1 text-base font-bold">
					<dt>Total</dt>
					<dd class="tabular-nums">{money(order.total, order.currency)}</dd>
				</div>
				{@render inside(order.currency)}
			{/if}
			{#if deposit}
				<div class="flex justify-between font-semibold">
					<dt>{deposit.label}</dt>
					<dd class="tabular-nums">{money(deposit.amount, order.currency)}</dd>
				</div>
			{/if}
		</dl>
		{#snippet inside(currency: string)}
			<!-- Tax inside the prices: said, never added to the total again. -->
			{#each taxed?.included ?? [] as l (l.label)}
				<div class="flex justify-between text-xs text-slate-600">
					<dt>{l.label}</dt>
					<dd class="tabular-nums">{money(l.amount, currency)}</dd>
				</div>
			{/each}
		{/snippet}
		{#if taxed && (taxed.notes.length || taxed.sellerId)}
			<div class="mt-4 space-y-1 text-xs text-slate-600">
				{#each taxed.notes as n (n)}<p>{n}</p>{/each}
				{#if taxed.sellerId}<p>{taxed.sellerId}</p>{/if}
			</div>
		{/if}

		{#if ways.length && due > 0}
			<section class="mt-8 text-sm">
				<h2 class="font-semibold">Ways to pay</h2>
				<ul class="mt-2 space-y-1">
					{#each ways as m (m.id)}
						{@const extra = surchargeOn(m, due)}
						{@const link = payLink(m, due, order.currency)}
						<li
							class={link ? 'flex break-inside-avoid items-start justify-between gap-4 py-2' : ''}
						>
							<div class="min-w-0">
								<span class="font-medium">{m.name}</span>{#if m.recommended}<span
										class="ml-2 rounded-full bg-emerald-100 px-2 py-0.5 text-xs font-semibold text-emerald-800"
									>
										Recommended
									</span>{/if}
								{#if m.details}<span class="text-slate-600"> · {m.details}</span>{/if}
								{#if extra > 0}
									<span class="block text-xs text-slate-500">
										{surchargeText(m, order.currency)}: adds {money(extra, order.currency)}, for {money(
											due + extra,
											order.currency
										)} in all
									</span>
								{/if}
								{#if link}
									<a
										href={link}
										target="_blank"
										rel="external noopener noreferrer"
										class="block break-all text-blue-700 underline"
									>
										{shownLink(link)}
									</a>
								{/if}
							</div>
							{#if link}
								{@const qr = qrPath(link, 0)}
								<svg
									viewBox="0 0 {qr.size} {qr.size}"
									class="size-24 shrink-0"
									shape-rendering="crispEdges"
									role="img"
									aria-label="QR code to pay with {m.name}"
								>
									<path d={qr.d} fill="#000" />
								</svg>
							{/if}
						</li>
					{/each}
				</ul>
			</section>
		{/if}

		{#if order.tracking && order.delivery_method === 'ship'}
			<p class="mt-6 text-sm">
				Shipped{order.carrier ? ` with ${order.carrier}` : ''}, tracking number
				<span class="font-mono">{order.tracking}</span>.
			</p>
		{/if}

		{#if closing}
			<p class="mt-10 text-center whitespace-pre-line text-slate-700 italic">{closing}</p>
		{/if}
	</article>
{/if}
