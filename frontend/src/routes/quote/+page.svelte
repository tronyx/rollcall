<script lang="ts">
	// A quote for its customer, opened with the link a shop sent them. The
	// link's secret is after the # of the address, so no server along the way
	// sees or logs it. Nobody is signed in here.
	import Notice from '#lib/components/Notice.svelte';
	import { page } from '$app/state';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { CustomerQuoteView } from '#lib/api/types.ts';
	import { dateOnly, dateTime, money } from '#lib/util/format.ts';

	const uid = $props.id();
	const token = $derived(page.url.hash.slice(1));

	let view = $state<CustomerQuoteView | null>(null);
	/** The link opens nothing: it was stopped, or a part of it is missing. */
	let gone = $state(false);
	let loadError = $state<string | null>(null);
	let name = $state('');
	let busy = $state(false);
	let error = $state<string | null>(null);

	async function load(t: string) {
		view = null;
		gone = false;
		loadError = error = null;
		if (!t) {
			gone = true;
			return;
		}
		try {
			const v = await api.customerQuote(t);
			if (t === token) view = v;
		} catch (e) {
			if (t !== token) return;
			if (e instanceof ApiError && e.status === 404) gone = true;
			else loadError = e instanceof ApiError ? e.message : 'The quote couldn’t be loaded.';
		}
	}
	$effect(() => {
		load(token);
	});

	async function accept(e: SubmitEvent) {
		e.preventDefault();
		if (!name.trim()) {
			error = 'Type your name to accept the quote.';
			return;
		}
		busy = true;
		error = null;
		try {
			view = await api.acceptQuote(token, name.trim());
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'That didn’t work. Try again.';
			// It changed or ended while it was open: say so in its place.
			if (err instanceof ApiError && (err.status === 409 || err.status === 404)) {
				const said = error;
				await load(token);
				if ((view as CustomerQuoteView | null)?.state === 'open') error = said;
			}
		} finally {
			busy = false;
		}
	}

	async function download() {
		error = null;
		try {
			const url = URL.createObjectURL(await api.customerQuotePdf(token));
			const a = document.createElement('a');
			a.href = url;
			a.download = `Quote ${view?.quote?.number ?? ''}.pdf`.replace(' .', '.');
			a.click();
			setTimeout(() => URL.revokeObjectURL(url), 60_000);
		} catch (e) {
			error = e instanceof ApiError ? e.message : 'The PDF couldn’t be downloaded.';
		}
	}

	const q = $derived(view?.quote ?? null);
	const shop = $derived(view?.business_name ?? null);
	const ended = $derived(
		view && !q
			? {
					changed: 'This quote has changed since the link was sent.',
					expired: 'This link has expired.',
					closed: 'This quote is closed.',
					open: '',
					accepted: ''
				}[view.state]
			: null
	);
</script>

<svelte:head>
	<title>{q ? `Quote ${q.number}` : 'Quote'}{shop ? ` · ${shop}` : ''}</title>
	<meta name="robots" content="noindex, nofollow" />
	<meta name="referrer" content="no-referrer" />
</svelte:head>

<div class="mx-auto max-w-2xl py-4">
	{#if loadError}
		<Notice kind="error">{loadError}</Notice>
		<button type="button" class="btn-outline mt-3" onclick={() => load(token)}>Try again</button>
	{:else if gone || ended}
		<div class="card p-6 text-center">
			{#if shop}<p class="mb-2 text-lg font-bold">{shop}</p>{/if}
			<h1 class="text-xl font-bold">{ended ?? 'This link doesn’t open a quote.'}</h1>
			<p class="mt-2 text-slate-600 dark:text-slate-300">
				{ended
					? `Ask ${shop ?? 'the shop'} for a new link if you still want it.`
					: 'It may have been stopped, or a part of it is missing. Check that you copied all of it, or ask for a new one.'}
			</p>
		</div>
	{:else if !view || !q}
		<p class="py-12 text-center text-slate-500 dark:text-slate-400">Loading…</p>
	{:else}
		<div class="card p-6">
			<header class="flex flex-wrap items-start justify-between gap-4">
				{#if view.logo || shop || view.business_details}
					<div class="max-w-sm min-w-0">
						{#if view.logo}
							<img
								src={view.logo}
								alt=""
								class="mb-2 max-h-20 max-w-56 rounded bg-white object-contain p-1"
							/>
						{/if}
						{#if shop}<p class="text-lg font-bold break-words">{shop}</p>{/if}
						{#if view.business_details}
							<p class="text-sm break-words whitespace-pre-line text-slate-600 dark:text-slate-300">
								{view.business_details}
							</p>
						{/if}
					</div>
				{/if}
				<div>
					<h1 class="text-2xl font-bold">Quote {q.number}</h1>
					<p class="text-sm text-slate-600 dark:text-slate-300">{dateOnly(q.ordered_on)}</p>
					{#if q.customer_name}<p class="text-sm">For {q.customer_name}</p>{/if}
					{#if q.valid_until}
						<p class="text-sm">Valid until {dateOnly(q.valid_until)}</p>
					{/if}
				</div>
			</header>

			<ul class="mt-6 divide-y divide-slate-200 text-sm dark:divide-line-soft" aria-label="Items">
				{#each q.items as i, n (n)}
					<li class="flex items-start justify-between gap-4 py-2">
						<div class="min-w-0">
							<p class="font-medium break-words">{i.description}</p>
							<p class="text-xs text-slate-500 dark:text-slate-400">
								{i.quantity} × {money(i.unit_price, q.currency)}{i.filament
									? ` · ${i.filament}`
									: ''}
							</p>
						</div>
						<p class="tabular-nums">{money(i.unit_price * i.quantity, q.currency)}</p>
					</li>
				{/each}
			</ul>

			{#snippet row(label: string, amount: number, cls = '')}
				<div class="flex justify-between gap-4 {cls}">
					<dt>{label}</dt>
					<dd class="tabular-nums">{money(amount, q.currency)}</dd>
				</div>
			{/snippet}
			<dl class="mt-4 ml-auto max-w-64 space-y-1 text-sm">
				{@render row('Subtotal', q.subtotal)}
				{#if q.discount}{@render row('Discount', -q.discount)}{/if}
				{#if q.shipping}{@render row('Shipping', q.shipping)}{/if}
				{#if q.tax}{@render row('Tax', q.tax)}{/if}
				{@render row(
					'Total',
					q.total,
					'border-t border-slate-300 pt-1 text-base font-bold dark:border-line-strong'
				)}
				{#if q.tax_included}
					{@render row(
						'Tax included',
						q.tax_included,
						'text-xs text-slate-600 dark:text-slate-300'
					)}
				{/if}
				{#if q.deposit}{@render row('Deposit to start', q.deposit, 'font-semibold')}{/if}
			</dl>

			{#if q.note}
				<p class="mt-6 text-sm break-words whitespace-pre-line text-slate-600 dark:text-slate-300">
					{q.note}
				</p>
			{/if}
			{#if view.has_pdf}
				<button type="button" class="btn-outline mt-6" onclick={download}>
					Download the full quote (PDF)
				</button>
			{/if}
		</div>

		{#if view.state === 'accepted'}
			<div class="card mt-4 p-6" role="status">
				<h2 class="text-lg font-bold text-emerald-800 dark:text-emerald-300">Quote accepted</h2>
				<p class="mt-1 text-sm break-words">
					By {view.accepted_name}, {dateTime(view.accepted_at ?? null)}.
					{shop ?? 'The shop'} will confirm your order with you.
				</p>
			</div>
		{:else}
			<form class="card mt-4 p-6" onsubmit={accept}>
				<h2 class="text-lg font-bold">Accept this quote</h2>
				<p class="mt-1 text-sm text-slate-600 dark:text-slate-300">
					This tells {shop ?? 'the shop'} you agree to what the quote and its PDF say. You don’t pay anything
					here, and they confirm the order with you.
				</p>
				<div class="mt-4 flex flex-wrap items-end gap-3">
					<div class="min-w-0 flex-1 basis-56">
						<label for="{uid}-name" class="field-label">Your full name</label>
						<input
							id="{uid}-name"
							type="text"
							bind:value={name}
							maxlength="100"
							autocomplete="name"
							class="field mt-1 w-full"
						/>
					</div>
					<button type="submit" class="btn-primary" disabled={busy}>
						{busy ? 'Accepting…' : 'Accept the quote'}
					</button>
				</div>
			</form>
		{/if}
		{#if error}<div class="mt-3"><Notice kind="error">{error}</Notice></div>{/if}
	{/if}
</div>
