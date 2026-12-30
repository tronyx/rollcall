<script lang="ts">
	// The invoice and quote PDFs given out for an order, newest first: each
	// one emailed or downloaded, as the customer got it, with a link to the
	// copy kept.
	import { api, serverUrl } from '#lib/api/client.ts';
	import type { Order, OrderDocument } from '#lib/api/types.ts';
	import { dateTime } from '#lib/util/format.ts';

	let { order }: { order: Order } = $props();

	let docs = $state<OrderDocument[]>([]);

	// Read again after every change to the order: keeping one moves its
	// version on.
	$effect(() => {
		const id = order.id;
		void order.version;
		let stale = false;
		api.orderDocuments(id).then(
			(d) => {
				if (!stale) docs = d;
			},
			() => {
				// Unreadable: the card stays hidden.
			}
		);
		return () => {
			stale = true;
		};
	});

	const hint = 'text-xs text-slate-500 dark:text-slate-400';
</script>

{#if docs.length}
	<section class="card" aria-label="Invoices sent">
		<h2 class="mb-2 font-semibold">Invoices sent</h2>
		<ul class="space-y-2 text-sm">
			{#each docs as d (d.id)}
				<li>
					<a
						class="link-action"
						href={serverUrl(`/api/orders/${order.id}/documents/${d.id}/file`)}
						download
					>
						{`${d.kind === 'quote' ? 'Quote' : 'Invoice'} ${d.number}`}
					</a>
					<span class={hint}>
						{d.sent_to
							? `Emailed to ${d.sent_to}`
							: d.for_link
								? 'Shown by a link'
								: 'Downloaded'}{d.actor_name ? ` by ${d.actor_name}` : ''} · {dateTime(
							d.created_at
						)}
					</span>
				</li>
			{/each}
		</ul>
	</section>
{/if}
