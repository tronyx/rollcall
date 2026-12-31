<script lang="ts">
	// Ships several orders at once: one carrier for all, a tracking number
	// each (Enter moves to the next, so a scanner can fill them in), and the
	// address to copy onto the label. With labels bought at Pirate Ship, each
	// has its own carrier and what its label cost.
	import { api, ApiError } from '#lib/api/client.ts';
	import type { Order } from '#lib/api/types.ts';
	import PirateShip from '#lib/components/shop/PirateShip.svelte';
	import TellCustomer from '#lib/components/shop/TellCustomer.svelte';
	import { money } from '#lib/util/format.ts';
	import type { Shipment } from '#lib/util/labels.ts';
	import { addressLines, orderName } from '#lib/util/orders.ts';
	import { sendAll, type Ready } from '#lib/util/statusEmail.ts';
	import { untrack } from 'svelte';

	let {
		orders,
		labels,
		onclose,
		ondone
	}: {
		orders: Order[];
		/** What the labels bought for them fill in, by order. */
		labels?: Record<string, Shipment>;
		onclose: () => void;
		/** After they're shipped, or some were; with what went wrong with the
		 * emails, if anything did. */
		ondone: (problem: string | null) => void;
	} = $props();

	// The form starts from the orders as the panel opened: the first
	// carrier one already has, and any tracking numbers they have.
	let carrier = $state(untrack(() => orders.find((o) => o.carrier)?.carrier ?? ''));
	let tracking = $state<Record<string, string>>(
		untrack(() =>
			Object.fromEntries(orders.map((o) => [o.id, labels?.[o.id]?.tracking ?? o.tracking ?? '']))
		)
	);
	/** Each order's own carrier, from its label. */
	let carriers = $state<Record<string, string>>(
		untrack(() =>
			Object.fromEntries(orders.map((o) => [o.id, labels?.[o.id]?.carrier || o.carrier || '']))
		)
	);
	const carrierOf = (o: Order) => (labels ? carriers[o.id] : carrier).trim();
	/** The ones already shipped here, when one after them failed. */
	let shipped = $state<string[]>([]);
	const left = $derived(orders.filter((o) => !shipped.includes(o.id)));
	let busy = $state(false);
	let error = $state<string | null>(null);
	let copied = $state<string | null>(null);
	let shipButton = $state<HTMLButtonElement>();
	const inputs: HTMLInputElement[] = [];
	let telling = $state<TellCustomer>();
	/** The orders as they'll ship, for their emails. */
	const going = $derived(
		left.map((o) => ({
			...o,
			carrier: carrierOf(o) || null,
			tracking: (tracking[o.id] ?? '').trim() || null
		}))
	);

	function address(o: Order): string[] {
		const who = o.customer_details;
		if (!who?.address) return [];
		return [...(who.company ? [who.company] : []), ...addressLines(who.address, who.name)];
	}

	async function copy(o: Order) {
		await navigator.clipboard?.writeText(address(o).join('\n'));
		copied = o.id;
	}

	/** Enter goes on to the next box, then to the button, instead of sending. */
	function next(e: KeyboardEvent, i: number) {
		if (e.key !== 'Enter') return;
		e.preventDefault();
		(inputs[i + 1] ?? shipButton)?.focus();
	}

	async function ship(e: SubmitEvent) {
		e.preventDefault();
		busy = true;
		error = null;
		const todo = left;
		let done = 0;
		const emails: Ready[] = telling?.emails() ?? [];
		/** Tells the customers of the orders that did ship. */
		const tell = async () => {
			const went = new Set(todo.slice(0, done).map((o) => o.id));
			return (await sendAll(emails.filter((r) => went.has(r.order.id)))).problem;
		};
		try {
			for (const o of todo) {
				await api.shipOrder(
					o.id,
					carrierOf(o),
					(tracking[o.id] ?? '').trim(),
					labels?.[o.id]?.postage ?? undefined
				);
				done += 1;
			}
			const problem = await tell();
			ondone(problem);
			onclose();
		} catch (err) {
			const why = err instanceof ApiError ? err.message : 'That didn’t go through.';
			error = done ? `${done} shipped, then ${orderName(todo[done])} wasn’t: ${why}` : why;
			const problem = done ? await tell() : null;
			shipped = [...shipped, ...todo.slice(0, done).map((o) => o.id)];
			if (done) ondone(problem);
		} finally {
			busy = false;
		}
	}
</script>

{#if !labels}<PirateShip {orders} />{/if}

<form class="card mb-4 space-y-3 p-4" aria-label="Ship orders" onsubmit={ship}>
	<div class="flex flex-wrap items-end justify-between gap-3">
		<h2 class="font-semibold">Ship {left.length} {left.length === 1 ? 'order' : 'orders'}</h2>
		{#if !labels}
			<label class="text-sm">
				<span class="field-label">Carrier, for all</span>
				<input class="field mt-1 w-48" maxlength="100" bind:value={carrier} />
			</label>
		{/if}
	</div>
	<ul class="divide-y divide-slate-200 dark:divide-line-soft">
		{#each left as o, i (o.id)}
			<li class="flex flex-wrap items-start gap-3 py-2 text-sm">
				<div class="min-w-0 flex-1 basis-56">
					<p class="font-semibold">
						{orderName(o)}{o.customer_name ? ` · ${o.customer_name}` : ''}
					</p>
					{#each address(o) as line, n (n)}<p class="text-slate-600 dark:text-slate-300">
							{line}
						</p>{/each}
					{#if address(o).length}
						<button type="button" class="link-action" onclick={() => copy(o)}>
							{copied === o.id ? 'Copied' : 'Copy address'}
						</button>
					{:else}
						<p class="text-amber-700 dark:text-amber-400">No address on the order.</p>
					{/if}
					{#if labels?.[o.id]}
						{@const cost = labels[o.id].postage}
						<p class="mt-1 text-slate-600 dark:text-slate-300">
							{#if o.postage != null}
								Keeps its postage of {money(o.postage, o.currency)}.
							{:else if cost != null}
								Postage you paid: {money(cost, o.currency)}
							{:else}
								The label's cost isn't filled in. Add it on the order.
							{/if}
						</p>
					{/if}
				</div>
				{#if labels}
					<label class="basis-28">
						<span class="field-label">Carrier for {orderName(o)}</span>
						<input class="field mt-1 w-full" maxlength="100" bind:value={carriers[o.id]} />
					</label>
				{/if}
				<label class="basis-56">
					<span class="field-label">Tracking number for {orderName(o)}</span>
					<input
						class="field mt-1 w-full font-mono"
						maxlength="200"
						bind:value={tracking[o.id]}
						bind:this={inputs[i]}
						onkeydown={(e) => next(e, i)}
					/>
				</label>
			</li>
		{/each}
	</ul>
	<TellCustomer bind:this={telling} kind="shipped" orders={going} />
	{#if error}<p class="text-sm text-red-700 dark:text-red-400" role="alert">{error}</p>{/if}
	<div class="flex gap-2">
		<button type="submit" class="btn-primary" disabled={busy} bind:this={shipButton}>
			Mark {left.length} shipped
		</button>
		<button type="button" class="btn-outline" onclick={onclose}>Cancel</button>
	</div>
</form>
