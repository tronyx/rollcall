<script lang="ts">
	// An order's Stripe payment link, in its Payments card: made for the
	// balance or the deposit, copied, checked and closed, with what happened
	// to the payments taken on earlier ones.
	import { api, ApiError } from '#lib/api/client.ts';
	import type { Order, StripeAsks } from '#lib/api/types.ts';
	import { copyText } from '#lib/util/clipboard.ts';
	import { money } from '#lib/util/format.ts';
	import { onMount } from 'svelte';

	let { order, write, onchanged }: { order: Order; write: boolean; onchanged: (o: Order) => void } =
		$props();

	const hint = 'text-xs text-slate-500 dark:text-slate-400';
	const warn = 'text-sm text-amber-800 dark:text-amber-300';
	let connected = $state(false);
	let busy = $state(false);
	let error = $state<string | null>(null);
	let note = $state<string | null>(null);

	onMount(() => {
		api
			.stripe()
			.then((s) => (connected = s.connected))
			// Without it there's no button; the links still show.
			.catch(() => {});
	});

	const links = $derived(order.stripe_links ?? []);
	const last = $derived(links.at(-1));
	const open = $derived(last?.state === 'open' && last.url ? last : null);
	const deposit = $derived(order.status === 'cancelled' ? 0 : (order.deposit?.due ?? 0));
	const balance = $derived(order.status === 'cancelled' ? 0 : Math.max(0, order.balance));
	/** What a new link can ask for. */
	const asks = $derived.by((): { what: StripeAsks; label: string }[] => {
		if (last?.state === 'processing' || !(balance > 0)) return [];
		const all = { what: 'balance' as const, label: money(balance, order.currency) };
		if (!(deposit > 0) || deposit >= balance)
			return [{ ...all, label: `Make a payment link for ${all.label}` }];
		return [
			{ what: 'deposit', label: `Link for the deposit, ${money(deposit, order.currency)}` },
			{ ...all, label: `Link for all of it, ${all.label}` }
		];
	});
	const refunded = $derived(links.reduce((sum, l) => sum + (l.refunded ?? 0), 0));
	const recorded = $derived(
		order.payments
			.filter((p) => p.kind === 'refund' && !p.voided_at)
			.reduce((sum, p) => sum + p.amount, 0)
	);
	const problem = $derived(
		links.find((l) => l.problem && (l.state === 'paid' || l === last))?.problem ?? null
	);

	async function run(what: () => Promise<Order>, said: (o: Order) => string | null) {
		busy = true;
		error = null;
		note = null;
		try {
			const o = await what();
			note = said(o);
			onchanged(o);
		} catch (e) {
			error = e instanceof ApiError ? e.message : 'That didn’t work. Try again.';
		} finally {
			busy = false;
		}
	}

	const make = (what: StripeAsks) =>
		run(
			() => api.makeStripeLink(order.id, { asks: what }),
			(o) => (o.stripe_links.at(-1)?.url ? 'It’s on the invoice now.' : null)
		);
	const check = () =>
		run(
			() => api.checkStripeLink(order.id),
			(o) =>
				({
					paid: 'It’s paid.',
					processing: null,
					open: 'Not paid yet.',
					closing: null,
					closed: null
				})[o.stripe_links.at(-1)?.state ?? 'closed']
		);
	const close = () =>
		run(
			() => api.closeStripeLink(order.id),
			(o) => (o.stripe_links.at(-1)?.state === 'paid' ? 'It was paid just before.' : null)
		);

	async function copy() {
		if (!open?.url) return;
		error = null;
		note = null;
		if (await copyText(open.url)) note = 'Copied.';
		else error = 'Your browser didn’t allow copying. Select the link and copy it.';
	}
</script>

{#if last || (connected && write && asks.length)}
	<div
		class="mt-3 border-t border-slate-200 pt-3 dark:border-line-strong"
		role="group"
		aria-label="Stripe"
	>
		{#if open}
			<p class="text-sm font-medium">
				Stripe link for {open.asks === 'deposit' ? 'the deposit, ' : ''}{money(
					open.amount,
					open.currency
				)}{open.live ? '' : ' (test)'}
			</p>
			<a
				href={open.url}
				target="_blank"
				rel="external noopener noreferrer"
				class="link-action text-xs break-all"
			>
				{open.url}
			</a>
			<p class={hint}>
				On the invoice and in emails about it. A payment is recorded within a few minutes.
			</p>
			<div class="mt-1 flex flex-wrap gap-3 text-xs">
				<button type="button" class="link-action" onclick={copy}>Copy link</button>
				{#if write}
					<button type="button" class="link-action" disabled={busy} onclick={check}>
						Check now
					</button>
					<button type="button" class="link-action" disabled={busy} onclick={close}>
						Close link
					</button>
				{/if}
			</div>
		{:else if last?.state === 'processing'}
			<p class="text-sm">
				{money(last.amount, last.currency)} is on its way through Stripe. It’s recorded once the money
				is in, which can take days.
			</p>
			{#if write}
				<button type="button" class="link-action text-xs" disabled={busy} onclick={check}>
					Check now
				</button>
			{/if}
		{:else if connected && write && asks.length}
			{#if last?.state === 'closing' || last?.state === 'closed'}
				<p class="{hint} mb-2">The last Stripe link is closed, or closing.</p>
			{/if}
			<div class="flex flex-wrap gap-2">
				{#each asks as a (a.what)}
					<button type="button" class="btn-add" disabled={busy} onclick={() => make(a.what)}>
						{a.label}
					</button>
				{/each}
			</div>
		{:else}
			<p class={hint}>
				{last?.state === 'paid' ? 'Paid with a Stripe link.' : 'Its Stripe link is closed.'}
			</p>
		{/if}
		{#if refunded > recorded + 0.004}
			<p class="mt-2 {warn}">
				{money(refunded, order.currency)} was given back at Stripe{recorded > 0
					? `, and ${money(recorded, order.currency)} is recorded here. Add a refund for the rest`
					: '. Add a refund for it here'}, so the order adds up.
			</p>
		{/if}
		{#if links.some((l) => l.disputed)}
			<p class="mt-2 {warn}">The customer disputed a Stripe payment. See to it in Stripe.</p>
		{/if}
		{#if problem}<p class="mt-2 {warn}">{problem}</p>{/if}
		{#if note}<p class="mt-1 text-xs text-emerald-700 dark:text-emerald-400" role="status">
				{note}
			</p>{/if}
		{#if error}<p class="mt-1 text-sm text-red-700 dark:text-red-400" role="alert">{error}</p>{/if}
	</div>
{/if}
