<script lang="ts">
	// The top of an order's page: its name, status and paid badges, and the
	// buttons that move it on.
	import { resolve } from '$app/paths';
	import type { Order, OrderStatus } from '#lib/api/types.ts';
	import { nextStep, orderName, otherStep, statusOf } from '#lib/util/orders.ts';

	let {
		order,
		busy,
		write,
		oninvoice,
		onemail,
		onduplicate,
		onstep,
		onstatus
	}: {
		/** The saved order; null while a new one is being made. */
		order: Order | null;
		busy: boolean;
		write: boolean;
		/** The invoice or packing slip link was followed: changes are saved first. */
		oninvoice: (e: MouseEvent) => void;
		onemail: () => void;
		/** Copy it into a new quote. */
		onduplicate: () => void;
		/** The next step was pressed, which may ask for more first. */
		onstep: (status: OrderStatus) => void;
		/** The other step was pressed. */
		onstatus: (status: OrderStatus) => void;
	} = $props();

	const step = $derived(order ? nextStep(order) : null);
	const other = $derived(order ? otherStep(order) : null);
</script>

<header class="mb-4 flex flex-wrap items-end justify-between gap-3">
	<div>
		<p class="eyebrow">Order</p>
		<div class="flex flex-wrap items-center gap-3">
			<h1 class="text-2xl font-extrabold tracking-tight sm:text-3xl">
				{order ? `Order ${orderName(order)}` : 'New order'}
			</h1>
			{#if order}
				{@const s = statusOf(order.status)}
				<span class="rounded-full px-2.5 py-0.5 text-sm font-semibold {s.badge}">{s.label}</span>
				{#if order.paid_at}
					<span
						class="rounded-full px-2.5 py-0.5 text-sm font-semibold text-emerald-800 ring-1 ring-emerald-300 dark:text-emerald-300 dark:ring-emerald-800"
					>
						Paid
					</span>
				{:else if order.amount_paid > 0}
					<span
						class="rounded-full px-2.5 py-0.5 text-sm font-semibold text-amber-800 ring-1 ring-amber-300 dark:text-amber-300 dark:ring-amber-800"
					>
						<span aria-hidden="true">◐</span> Part paid
					</span>
				{/if}
			{/if}
		</div>
	</div>
	{#if order}
		<div class="flex flex-wrap gap-2">
			<a
				href={resolve('/shop/orders/[id]/invoice', { id: order.id })}
				class="btn-outline font-semibold"
				onclick={oninvoice}
			>
				{order.status === 'quote' ? 'Quote' : 'Invoice'}
			</a>
			{#if order.status !== 'quote' && order.status !== 'cancelled'}
				<a
					href="{resolve('/shop/orders/slips')}?ids={order.id}"
					class="btn-outline font-semibold"
					onclick={oninvoice}
				>
					Packing slip
				</a>
			{/if}
			{#if write}
				<button type="button" class="btn-outline font-semibold" disabled={busy} onclick={onemail}>
					Email
				</button>
				<button
					type="button"
					class="btn-outline font-semibold"
					disabled={busy}
					onclick={onduplicate}
				>
					Duplicate
				</button>
			{/if}
			{#if step && write}
				<button
					type="button"
					class="btn-primary"
					disabled={busy}
					onclick={() => onstep(step.status)}
				>
					{step.label}
				</button>
			{/if}
			{#if other && write}
				<button
					type="button"
					class="btn-outline font-semibold"
					disabled={busy}
					onclick={() => onstatus(other.status)}
				>
					{other.label}
				</button>
			{/if}
		</div>
	{/if}
</header>
