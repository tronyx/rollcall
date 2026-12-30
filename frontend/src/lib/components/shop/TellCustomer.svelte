<script lang="ts">
	// A tick box beside Mark Shipped and Ready for Pickup: whether the
	// customers are emailed as the orders move on, with the emails to look
	// at first. Not there without a mail server.
	import { api } from '#lib/api/client.ts';
	import type {
		Customer,
		InvoiceEmailSettings,
		InvoiceSettings,
		Order,
		PaymentMethod
	} from '#lib/api/types.ts';
	import { orderName } from '#lib/util/orders.ts';
	import { cantTell, statusEmail, type Ready, type StatusEmail } from '#lib/util/statusEmail.ts';

	let {
		kind,
		orders
	}: {
		kind: StatusEmail;
		/** The orders about to move on, with the carrier and tracking number
		 * as they're on screen. */
		orders: Order[];
	} = $props();

	const uid = $props.id();
	const key = $derived(`rollcall.tell.${kind}`);
	let tick = $state(false);
	let look = $state(false);
	let mail = $state<InvoiceEmailSettings | null>(null);
	let brand = $state<InvoiceSettings>({});
	let methods = $state<PaymentMethod[]>([]);
	let customers = $state<Record<string, Customer>>({});
	/** The customers asked for already, so each is asked for once. */
	const asked = new Set<string>();

	// The last choice in this browser. Never on by itself the first time.
	$effect(() => {
		try {
			tick = localStorage.getItem(key) === '1';
		} catch {
			tick = false;
		}
	});
	function remember() {
		try {
			localStorage.setItem(key, tick ? '1' : '0');
		} catch {
			// Not kept; it still counts this time.
		}
	}

	$effect(() => {
		Promise.all([
			api.invoiceEmailSettings(),
			api.invoiceSettings().catch(() => ({}) as InvoiceSettings),
			api.paymentMethods().catch(() => [])
		])
			.then(([m, b, w]) => {
				brand = b;
				methods = w;
				mail = m;
			})
			.catch(() => {});
	});
	$effect(() => {
		for (const o of orders) {
			const id = o.customer_id;
			if (!id || asked.has(id)) continue;
			asked.add(id);
			api
				.customer(id)
				.then((c) => (customers[id] = c))
				.catch(() => {});
		}
	});

	const of = (o: Order) => (o.customer_id ? (customers[o.customer_id] ?? null) : null);
	const loading = $derived(orders.some((o) => o.customer_id && !of(o)));
	const ready = $derived.by((): Ready[] => {
		const m = mail;
		if (!m?.server_ready) return [];
		return orders.flatMap((o) => {
			const c = of(o);
			return c && !cantTell(o, c)
				? [{ order: o, email: statusEmail(kind, o, c, m, brand, methods) }]
				: [];
		});
	});
	const left = $derived(
		orders.flatMap((o) => {
			const why = cantTell(o, of(o));
			return why ? [orders.length > 1 ? `${orderName(o)}: ${why}` : why] : [];
		})
	);

	/** The emails to send once the orders have moved on: none unless it's
	 * ticked. Ask before moving them, as this may be gone after. */
	export function emails(): Ready[] {
		return tick ? $state.snapshot(ready) : [];
	}
</script>

{#if mail?.server_ready && !loading}
	<div class="text-sm">
		{#if ready.length}
			<div class="flex flex-wrap items-center gap-x-4 gap-y-1">
				<label class="flex items-center gap-2">
					<input
						type="checkbox"
						class="size-4 accent-accent-600"
						bind:checked={tick}
						onchange={remember}
					/>
					{#if orders.length === 1}
						Email {ready[0].email.to} that it {kind === 'shipped'
							? 'has shipped'
							: 'is ready for pickup'}
					{:else}
						Email {ready.length === 1 ? '1 customer' : `the customers of ${ready.length} orders`} that
						{kind === 'shipped' ? 'it has shipped' : 'it is ready for pickup'}
					{/if}
				</label>
				<button
					type="button"
					class="link-action"
					aria-expanded={look}
					aria-controls="tell-{uid}"
					onclick={() => (look = !look)}
				>
					{look ? 'Hide' : 'See'} the {ready.length === 1 ? 'email' : 'emails'}
				</button>
			</div>
		{/if}
		{#if left.length}
			<p class="text-xs text-slate-500 dark:text-slate-400">
				{ready.length ? 'Not emailed' : 'Can’t be emailed'}: {left.join('; ')}.
			</p>
		{/if}
		<div id="tell-{uid}" hidden={!look || !ready.length} class="mt-2 space-y-2">
			{#each ready as r (r.order.id)}
				<div class="rounded-lg p-3 ring-1 ring-slate-200 dark:ring-line-strong">
					<p class="text-xs text-slate-500 dark:text-slate-400">To {r.email.to}</p>
					<p class="font-semibold">{r.email.subject}</p>
					<p class="mt-1 whitespace-pre-line">{r.email.text}</p>
				</div>
			{/each}
			<p class="text-xs text-slate-500 dark:text-slate-400">
				Change the wording under Settings › Shop › Invoice emails.
			</p>
		</div>
	</div>
{/if}
