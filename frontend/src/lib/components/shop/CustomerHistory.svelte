<script lang="ts">
	// What happened to a customer's orders and to them, newest first: the
	// latest ten, the rest on asking. Each change names its order.
	import { api } from '#lib/api/client.ts';
	import type { HistoryEntry, Order } from '#lib/api/types.ts';
	import { dateTime } from '#lib/util/format.ts';
	import { describeEntry, whoMade } from '#lib/util/orderHistory.ts';
	import { orderName } from '#lib/util/orders.ts';

	let {
		customerId,
		orders,
		currency = 'USD'
	}: {
		customerId: string;
		/** Their orders, to name each change's order. */
		orders: Pick<Order, 'id' | 'number' | 'currency'>[];
		/** For a change whose order is gone. */
		currency?: string;
	} = $props();

	let entries = $state<HistoryEntry[]>([]);
	let all = $state(false);
	const SHOWN = 10;

	$effect(() => {
		const id = customerId;
		void orders;
		let stale = false;
		api.customerHistory(id).then(
			(h) => {
				if (!stale) entries = h;
			},
			() => {
				// Only a history: the page works without it.
			}
		);
		return () => {
			stale = true;
		};
	});

	const byId = $derived(new Map(orders.map((o) => [o.id, o])));
	const shown = $derived(all ? entries : entries.slice(0, SHOWN));
	const hint = 'text-xs text-slate-500 dark:text-slate-400';
</script>

{#if entries.length}
	<section class="card" aria-label="History">
		<h2 class="mb-2 text-base font-semibold">History</h2>
		<ol class="space-y-2 text-sm">
			{#each shown as e, n (n)}
				{@const o = e.order_id ? byId.get(e.order_id) : undefined}
				{@const d = describeEntry(e, o?.currency ?? currency)}
				<li>
					{#if e.order_id}<span class="font-medium">
							{o ? orderName(o as Order) : 'An order'}:
						</span>{' '}{/if}<span class="font-medium">{d.title}</span>
					<span class={hint}>{whoMade(e)} · {dateTime(e.at)}</span>
					{#each d.lines as line, i (i)}
						<p class="text-slate-600 dark:text-slate-300">{line}</p>
					{/each}
				</li>
			{/each}
		</ol>
		{#if !all && entries.length > SHOWN}
			<button type="button" class="link-action mt-2 text-sm" onclick={() => (all = true)}>
				Show all {entries.length}
			</button>
		{/if}
	</section>
{/if}
