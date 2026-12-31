<script lang="ts">
	// The link a quote's customer looks at it and accepts it with. It's shown
	// only as it's made, since the server keeps no copy.
	import { resolve } from '$app/paths';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { InvoiceSettings, Order, PaymentMethod } from '#lib/api/types.ts';
	import { copyText } from '#lib/util/clipboard.ts';
	import { dateTime } from '#lib/util/format.ts';
	import { invoicePdf, pdfBase64 } from '#lib/util/invoicePdf.ts';
	import { localAddress } from '#lib/util/localAddress.ts';
	import { onMount } from 'svelte';

	let {
		order,
		methods,
		write,
		dirty,
		onchanged
	}: {
		order: Order;
		methods: PaymentMethod[];
		write: boolean;
		/** Whether the form has changes not saved yet, which a link wouldn't show. */
		dirty: boolean;
		onchanged: (o: Order) => void;
	} = $props();

	const hint = 'text-xs text-slate-500 dark:text-slate-400';
	const warn = 'text-sm text-amber-800 dark:text-amber-300';
	let enabled = $state(false);
	/** Where customers reach Rollcall, when `PUBLIC_URL` says. */
	let origin = $state<string | null>(null);
	let busy = $state(false);
	let error = $state<string | null>(null);
	let note = $state<string | null>(null);
	/** The link just made, for the order it was made for. */
	let made = $state<{ order: string; at: string; url: string } | null>(null);

	onMount(() => {
		api
			.quoteLinks()
			.then((s) => {
				enabled = s.enabled;
				origin = s.origin ?? null;
			})
			// Without it there's no button; a link there already still shows.
			.catch(() => {});
	});

	const link = $derived(order.quote_link ?? null);
	const can = $derived(enabled && write && order.status === 'quote' && !order.archived_at);
	/** The address, while it's still the link the order has. */
	const url = $derived(
		made && link && made.order === order.id && made.at === link.created_at ? made.url : null
	);

	async function run(what: () => Promise<void>, fallback: string) {
		busy = true;
		error = null;
		note = null;
		try {
			await what();
		} catch (e) {
			error = e instanceof ApiError ? e.message : fallback;
		} finally {
			busy = false;
		}
	}

	const make = () =>
		run(async () => {
			const o = order;
			const [brand, tax] = await Promise.all([
				// The customer accepts what this PDF says, so one missing the
				// shop's name or tax lines isn't good enough: a failure stops here.
				api.invoiceSettings() as Promise<InvoiceSettings>,
				api.taxSettings()
			]);
			const pdf = pdfBase64(await invoicePdf({ order: o, brand, methods, tax }));
			const m = await api.makeQuoteLink(o.id, o.version, pdf);
			if (m.order.quote_link)
				made = {
					order: o.id,
					at: m.order.quote_link.created_at,
					url: `${origin ?? location.origin}${resolve('/quote')}#${m.token}`
				};
			onchanged(m.order);
		}, 'The link couldn’t be made. Try again.');

	const stop = () =>
		run(async () => {
			onchanged(await api.cancelQuoteLink(order.id));
			made = null;
			note = 'The link no longer opens.';
		}, 'The link couldn’t be stopped. Try again.');

	async function copy() {
		if (!url) return;
		error = null;
		note = null;
		if (await copyText(url)) note = 'Copied.';
		else error = 'Your browser didn’t allow copying. Select the link and copy it.';
	}
</script>

{#if link || can}
	<section class="card" aria-label="Link for the customer">
		<h2 class="mb-2 font-semibold">Link for the customer</h2>
		{#if !link}
			<p class={hint}>
				They see the quote and its PDF without signing in, and can accept it. You confirm the order
				yourself.
			</p>
		{:else if link.state === 'accepted'}
			<p class="text-sm">
				Accepted by <strong class="break-words">{link.accepted_name}</strong>
				<span class={hint}>{dateTime(link.accepted_at ?? null)}</span>
			</p>
			{#if link.changed}
				<p class={warn}>
					{order.status === 'quote'
						? 'The quote has changed since they accepted it. Make a new link to have them accept it as it is now.'
						: 'The order has changed since they accepted it.'}
				</p>
			{:else if order.status === 'quote'}
				<p class={hint}>Confirm the order when you’re ready to start on it.</p>
			{/if}
		{:else if link.state === 'open'}
			{#if url}
				<p class="text-xs break-all select-all">{url}</p>
				<p class="{hint} mt-1">
					Copy it now and send it to them: it can’t be shown again. Anyone who has it can open it.
				</p>
				{#if localAddress(url)}
					<p class="{warn} mt-1">
						This address only works on your own network. For a customer elsewhere, open Rollcall at
						its public address, or set PUBLIC_URL, then make a new link.
					</p>
				{/if}
			{:else}
				<p class="text-sm">Waiting for them to accept.</p>
			{/if}
			<p class={hint}>Works until {dateTime(link.expires_at)}, or until the quote changes.</p>
		{:else if link.state === 'changed'}
			<p class={warn}>
				The quote has changed since the link was made, so it can’t be accepted. Make a new link and
				send that.
			</p>
		{:else if link.state === 'expired'}
			<p class={warn}>The link expired {dateTime(link.expires_at)}.</p>
		{:else}
			<p class={hint}>They didn’t accept through the link, and it no longer shows the quote.</p>
		{/if}

		<div class="mt-2 flex flex-wrap items-center gap-3 text-sm">
			{#if url && link?.state === 'open'}
				<button type="button" class="btn-outline" onclick={copy}>Copy link</button>
			{/if}
			{#if can && (!link || link.state !== 'accepted' || link.changed)}
				<button
					type="button"
					class={link?.state === 'open' ? 'link-action' : 'btn-outline'}
					disabled={busy || dirty}
					onclick={make}
				>
					{busy ? 'Working…' : link ? 'Make a new link' : 'Make a link'}
				</button>
			{/if}
			{#if write && link?.state === 'open'}
				<button type="button" class="link-action" disabled={busy} onclick={stop}>
					Stop the link
				</button>
			{/if}
		</div>
		{#if can && dirty && (!link || link.state !== 'accepted' || link.changed)}
			<p class="{hint} mt-1">Save your changes first.</p>
		{:else if can && link?.state === 'open'}
			<p class="{hint} mt-1">A new link stops this one.</p>
		{/if}
		{#if note}
			<p class="mt-1 text-sm text-emerald-700 dark:text-emerald-400" role="status">{note}</p>
		{/if}
		{#if error}<p class="mt-1 text-sm text-red-600 dark:text-red-400" role="alert">{error}</p>{/if}
	</section>
{/if}
