<script lang="ts">
	// Every change to a saved order and its payments, newest first, with who
	// made it. An order from before Rollcall kept that history shows the
	// statuses it had before it, as it always did.
	import { api } from '#lib/api/client.ts';
	import type { HistoryEntry, Order } from '#lib/api/types.ts';
	import { dateTime } from '#lib/util/format.ts';
	import { describeEntry, whoMade } from '#lib/util/orderHistory.ts';
	import { statusOf } from '#lib/util/orders.ts';

	let { order }: { order: Order } = $props();

	let entries = $state<HistoryEntry[]>([]);

	// Read again after every change to the order, which moves its version on.
	$effect(() => {
		const id = order.id;
		void order.version;
		let stale = false;
		api.orderHistory(id).then(
			(h) => {
				if (!stale) entries = h;
			},
			() => {
				// Unreadable: the statuses below still show.
			}
		);
		return () => {
			stale = true;
		};
	});

	/** Statuses from before the oldest entry: all of them, with no history. */
	const older = $derived.by(() => {
		const first = entries.at(-1)?.at;
		return [...order.events].filter((ev) => !first || ev.created_at < first).reverse();
	});

	const hint = 'text-xs text-slate-500 dark:text-slate-400';
</script>

{#if entries.length || older.length}
	<section class="card" aria-label="History">
		<h2 class="mb-2 font-semibold">History</h2>
		<ol class="space-y-2 text-sm">
			{#each entries as e, n (n)}
				{@const d = describeEntry(e, order.currency)}
				<li>
					<span class="font-medium">{d.title}</span>
					<span class={hint}>{whoMade(e)} · {dateTime(e.at)}</span>
					{#each d.lines as line, i (i)}
						<p class="text-slate-600 dark:text-slate-300">{line}</p>
					{/each}
				</li>
			{/each}
			{#each older as ev, n (n)}
				<li>
					<span class="font-medium">{statusOf(ev.status).label}</span>
					<span class={hint}>{dateTime(ev.created_at)}</span>
					{#if ev.note}<p class="text-slate-600 dark:text-slate-300">{ev.note}</p>{/if}
				</li>
			{/each}
		</ol>
	</section>
{/if}
