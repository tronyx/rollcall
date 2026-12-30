<script lang="ts">
	// One customer: what they owe and ordered, their orders, addresses and
	// notes, with what can be done about them.
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import { page } from '$app/state';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { Address, Customer, Order } from '#lib/api/types.ts';
	import AddressDialog from '#lib/components/AddressDialog.svelte';
	import ConfirmInline from '#lib/components/ConfirmInline.svelte';
	import NotFound from '#lib/components/NotFound.svelte';
	import Notice from '#lib/components/Notice.svelte';
	import CustomerEditDialog from '#lib/components/shop/CustomerEditDialog.svelte';
	import CustomerDuplicates from '#lib/components/shop/CustomerDuplicates.svelte';
	import CustomerHistory from '#lib/components/shop/CustomerHistory.svelte';
	import { canWorkShop } from '#lib/state/prefs.svelte.ts';
	import { costs, dateOnly, money } from '#lib/util/format.ts';
	import { addressLines, orderName, statusOf } from '#lib/util/orders.ts';
	import { billsTo, shipsTo } from '#lib/util/addresses.ts';
	import { contactOf, customerName, taxText } from '#lib/util/customers.ts';

	const id = $derived(page.params.id ?? '');

	let customer = $state<Customer | null>(null);
	let orders = $state<Order[] | null>(null);
	let missing = $state(false);
	let error = $state<string | null>(null);
	let busy = $state(false);
	let deleting = $state(false);
	let editOpen = $state(false);

	async function load(which: string) {
		error = null;
		missing = false;
		try {
			const [c, o] = await Promise.all([api.customer(which), api.orders({ customer_id: which })]);
			customer = c;
			orders = o;
		} catch (e) {
			if (e instanceof ApiError && e.status === 404) missing = true;
			else error = e instanceof ApiError ? e.message : 'Could not load the customer.';
		}
	}
	$effect(() => {
		if (id) load(id);
	});

	const write = $derived(canWorkShop());
	/** The first few orders; the rest are a click away on Orders. */
	const SHOWN = 8;
	const ordersHref = $derived(
		`${resolve('/shop/orders')}?view=all&customer_id=${encodeURIComponent(id)}`
	);

	// A customer with orders is archived, not deleted, so their orders keep
	// them.
	async function archive(on: boolean) {
		if (!customer) return;
		busy = true;
		error = null;
		try {
			customer = await (on ? api.archiveCustomer(customer.id) : api.unarchiveCustomer(customer.id));
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not archive the customer.';
		} finally {
			busy = false;
		}
	}

	// Adding an address, or changing one.
	let addressOpen = $state(false);
	let editing = $state<Address | null>(null);
	function editAddress(a: Address | null) {
		editing = a;
		addressOpen = true;
	}
	/** Makes it where their orders ship, or their invoices go, by default. */
	async function makeDefault(a: Address, which: 'ships_default' | 'bills_default') {
		if (!customer) return;
		busy = true;
		error = null;
		try {
			customer = await api.updateAddress(customer.id, a.id, {
				label: a.label,
				recipient: a.recipient,
				line1: a.line1,
				line2: a.line2,
				city: a.city,
				region: a.region,
				postal_code: a.postal_code,
				country: a.country,
				[which]: true
			});
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not change the address.';
		} finally {
			busy = false;
		}
	}

	// Erasing one who asks to be forgotten.
	let erasing = $state(false);
	async function erase() {
		if (!customer) return;
		busy = true;
		error = null;
		try {
			const kept = await api.eraseCustomer(customer.id);
			erasing = false;
			if (!kept) return void (await goto(resolve('/shop/customers')));
			customer = kept;
			load(kept.id);
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not erase the customer.';
		} finally {
			busy = false;
		}
	}

	async function remove() {
		if (!customer) return;
		busy = true;
		error = null;
		try {
			await api.deleteCustomer(customer.id);
			await goto(resolve('/shop/customers'));
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not delete the customer.';
			deleting = false;
		} finally {
			busy = false;
		}
	}

	function itemsLine(o: Order): string {
		const parts = o.items.map((i) =>
			i.quantity > 1 ? `${i.quantity} × ${i.description}` : i.description
		);
		return parts.length > 2
			? `${parts.slice(0, 2).join(', ')} and ${parts.length - 2} more`
			: parts.join(', ');
	}
	function initials(name: string) {
		const words = name.trim().split(/\s+/).filter(Boolean);
		const letters = words.length > 1 ? [words[0], words[words.length - 1]] : words;
		return (
			letters
				.map((w) => [...w][0] ?? '')
				.join('')
				.toUpperCase() || '?'
		);
	}
</script>

<svelte:head>
	<title>{customer ? customerName(customer) : 'Customer'} · Rollcall</title>
</svelte:head>

<a href={resolve('/shop/customers')} class="link-action mb-3 inline-block text-sm">← Customers</a>

{#if missing}
	<NotFound title="This customer isn't here" href={resolve('/shop/customers')} back="All customers">
		They may have been deleted, or the link may be old.
	</NotFound>
{:else if !customer}
	{#if error}
		<Notice kind="error">
			<p>{error}</p>
			<button type="button" class="link-action mt-1" onclick={() => load(id)}>Try again</button>
		</Notice>
	{:else}
		<p class="py-12 text-center text-slate-500 dark:text-slate-400">Loading…</p>
	{/if}
{:else}
	{@const c = customer}
	{#if error}<div class="mb-3"><Notice kind="error">{error}</Notice></div>{/if}
	<section class="card mb-4">
		<div class="flex flex-wrap items-start gap-4">
			<span
				class="flex size-12 shrink-0 items-center justify-center rounded-full bg-accent-100 font-mono text-base font-bold text-accent-800 ring-1 ring-accent-200 dark:bg-accent-950 dark:text-accent-200 dark:ring-accent-900"
				aria-hidden="true"
			>
				{initials(customerName(c))}
			</span>
			<div class="min-w-0 flex-1">
				<p class="eyebrow">{c.kind === 'business' ? 'Business customer' : 'Customer'}</p>
				<h1 class="text-2xl font-semibold tracking-tight break-words">{customerName(c)}</h1>
				<p class="mt-1 flex flex-wrap gap-x-3 text-sm text-slate-600 dark:text-slate-300">
					{#if contactOf(c)}<span>{contactOf(c)}</span>{/if}
					{#if c.email}<a class="link-action" href="mailto:{c.email}">{c.email}</a>{/if}
					{#if c.phone}<a class="link-action" href="tel:{c.phone}">{c.phone}</a>{/if}
					{#if c.archived_at}<span>Archived</span>{/if}
				</p>
				{#if c.tax && taxText(c.tax)}
					<p class="mt-1 text-sm text-slate-600 dark:text-slate-300">{taxText(c.tax)}</p>
				{/if}
				{#if c.payment_days != null}
					<p class="mt-1 text-sm text-slate-600 dark:text-slate-300">
						{c.payment_days === 0
							? 'Pays the day an order is confirmed'
							: `Has ${c.payment_days} ${c.payment_days === 1 ? 'day' : 'days'} to pay`}
					</p>
				{/if}
				{#if c.tags?.length}
					<p class="mt-2 flex flex-wrap gap-1" aria-label="Tags">
						{#each c.tags as t (t)}
							<a
								class="tag-chip hover:underline"
								href="{resolve('/shop/customers')}?tag={encodeURIComponent(t)}"
							>
								{t}
							</a>
						{/each}
					</p>
				{/if}
			</div>
			{#if write}
				<div class="flex flex-wrap items-center gap-2">
					{#if !c.archived_at}
						<a
							class="btn-primary"
							href="{resolve('/shop/orders/[id]', { id: 'new' })}?customer={c.id}"
						>
							New order
						</a>
					{/if}
					<button type="button" class="btn-outline" onclick={() => (editOpen = true)}>Edit</button>
					{#if c.archived_at}
						<button
							type="button"
							class="link-action"
							disabled={busy}
							onclick={() => archive(false)}
						>
							Unarchive
						</button>
					{:else if c.order_count > 0}
						<button type="button" class="link-action" disabled={busy} onclick={() => archive(true)}>
							Archive
						</button>
					{:else if deleting}
						<ConfirmInline
							message="Delete {customerName(c)}?"
							confirm="Delete"
							{busy}
							onconfirm={remove}
							oncancel={() => (deleting = false)}
						/>
					{:else}
						<button
							type="button"
							class="font-medium text-red-700 hover:underline dark:text-red-400"
							onclick={() => (deleting = true)}
						>
							Delete
						</button>
					{/if}
				</div>
			{/if}
		</div>
		<CustomerDuplicates
			customer={c}
			{write}
			class="mt-4"
			onmerged={(merged) => {
				customer = merged;
				load(merged.id);
			}}
		/>
		<dl class="mt-4 grid grid-cols-2 gap-3 lg:grid-cols-4">
			<div class="stat-tile">
				<dt class="stat-label">Owed</dt>
				<dd
					class="stat-value {Object.keys(c.owed).length ? 'text-rose-700 dark:text-rose-400' : ''}"
				>
					{costs(c.owed) || 'Nothing'}
				</dd>
			</div>
			<div class="stat-tile">
				<dt class="stat-label">Ordered</dt>
				<dd class="stat-value">{costs(c.spent) || 'Nothing yet'}</dd>
				{#if Object.keys(c.paid).length}
					<dd class="text-xs text-slate-500 dark:text-slate-400">{costs(c.paid)} paid</dd>
				{/if}
			</div>
			<div class="stat-tile">
				<dt class="stat-label">Orders</dt>
				<dd class="stat-value">{c.order_count}</dd>
				{#if c.open_orders}
					<dd class="text-xs text-slate-500 dark:text-slate-400">{c.open_orders} open</dd>
				{/if}
			</div>
			<div class="stat-tile">
				<dt class="stat-label">Last order</dt>
				<dd class="stat-value">{c.last_ordered_on ? dateOnly(c.last_ordered_on) : 'None'}</dd>
			</div>
		</dl>
	</section>

	<div class="grid gap-4 lg:grid-cols-[minmax(0,3fr)_minmax(0,2fr)]">
		<section class="card">
			<div class="mb-2 flex items-baseline justify-between gap-3">
				<h2 class="text-base font-semibold">Orders</h2>
				{#if c.order_count}<a class="link-action text-sm" href={ordersHref}>
						All {c.order_count}
					</a>{/if}
			</div>
			{#if !orders?.length}
				<p class="text-sm text-slate-500 dark:text-slate-400">No orders yet.</p>
			{:else}
				<ul class="divide-y divide-slate-100 dark:divide-line-soft">
					{#each orders.slice(0, SHOWN) as o (o.id)}
						{@const s = statusOf(o.status)}
						<li>
							<a
								href={resolve('/shop/orders/[id]', { id: o.id })}
								class="flex flex-wrap items-baseline gap-x-3 gap-y-1 py-2 hover:bg-slate-50 dark:hover:bg-white/5"
							>
								<span
									class="font-mono text-sm font-semibold text-accent-700 tabular-nums dark:text-accent-400"
								>
									{orderName(o)}
								</span>
								<span class="rounded-full px-2 py-0.5 text-xs font-semibold {s.badge}">
									{s.label}
								</span>
								<span class="min-w-0 flex-1 truncate text-sm">{itemsLine(o) || 'No items'}</span>
								<span class="font-mono text-sm tabular-nums">{money(o.total, o.currency)}</span>
								<span class="w-full text-xs text-slate-500 dark:text-slate-400">
									{dateOnly(o.ordered_on)}{#if o.status !== 'quote' && o.status !== 'cancelled'}
										{' · '}{o.balance > 0 ? `${money(o.balance, o.currency)} to pay` : 'Paid'}{/if}
								</span>
							</a>
						</li>
					{/each}
				</ul>
				{#if orders.length > SHOWN}
					<a class="link-action mt-2 inline-block text-sm" href={ordersHref}>
						Show all {orders.length}
					</a>
				{/if}
			{/if}
		</section>

		<div class="grid content-start gap-4">
			<section class="card">
				<h2 class="mb-2 text-base font-semibold">
					{c.addresses.length === 1 ? 'Address' : 'Addresses'}
				</h2>
				{#if c.addresses.length}
					{@const ships = shipsTo(c)}
					{@const bills = billsTo(c)}
					<ul class="grid gap-3 text-sm">
						{#each c.addresses as a (a.id)}
							<li>
								<p class="flex flex-wrap items-center gap-x-2 font-semibold">
									{a.label}
									{#if a.id === ships?.id}<span
											class="rounded-full bg-emerald-100 px-2 py-0.5 text-xs font-medium text-emerald-800 dark:bg-emerald-950 dark:text-emerald-200"
										>
											Ships here
										</span>{/if}
									{#if a.id === bills?.id}<span
											class="rounded-full bg-sky-100 px-2 py-0.5 text-xs font-medium text-sky-800 dark:bg-sky-950 dark:text-sky-200"
										>
											Bills here
										</span>{/if}
								</p>
								{#each addressLines(a, c.name) as line, n (n)}
									<p class="whitespace-pre-line text-slate-600 dark:text-slate-300">{line}</p>
								{/each}
								{#if write}
									<p class="mt-1 flex flex-wrap gap-x-3">
										<button
											type="button"
											class="link-action"
											aria-label="Change {a.label}"
											onclick={() => editAddress(a)}
										>
											Change
										</button>
										{#if a.id !== ships?.id}
											<button
												type="button"
												class="link-action"
												disabled={busy}
												onclick={() => makeDefault(a, 'ships_default')}
											>
												Ship here
											</button>
										{/if}
										{#if a.id !== bills?.id}
											<button
												type="button"
												class="link-action"
												disabled={busy}
												onclick={() => makeDefault(a, 'bills_default')}
											>
												Bill here
											</button>
										{/if}
									</p>
								{/if}
							</li>
						{/each}
					</ul>
				{:else}
					<p class="text-sm text-slate-500 dark:text-slate-400">None yet</p>
				{/if}
				{#if write}
					<button type="button" class="link-action mt-2 text-sm" onclick={() => editAddress(null)}>
						+ Add an address
					</button>
				{/if}
			</section>
			{#if c.notes}
				<section class="card">
					<h2 class="mb-2 text-base font-semibold">Notes</h2>
					<p class="text-sm whitespace-pre-line">{c.notes}</p>
				</section>
			{/if}
			<CustomerHistory customerId={c.id} orders={orders ?? []} />
			<section class="card" aria-label="Their data">
				<h2 class="mb-1 text-base font-semibold">Their data</h2>
				<p class="text-sm text-slate-600 dark:text-slate-300">
					Everything kept about {customerName(c)}, with their orders in full, in one file to give
					them if they ask.
				</p>
				<div class="mt-3 flex flex-wrap items-center gap-3">
					<a href={api.customerDataUrl(c.id)} download class="btn-outline inline-block">
						Download their data
					</a>
					{#if write && !erasing}
						<button
							type="button"
							class="font-medium text-red-700 hover:underline dark:text-red-400"
							onclick={() => (erasing = true)}
						>
							Erase {customerName(c)}
						</button>
					{/if}
				</div>
				{#if write && erasing}
					<div class="mt-3 space-y-2 text-sm">
						{#if c.order_count > 0}
							<p>
								Their name, email, phone, notes, tags and addresses go, and so do the details their
								orders copied, the invoices and quotes kept for those orders, and who they were in
								the history. {c.order_count === 1
									? 'Their order stays'
									: `Their ${c.order_count} orders stay`}, as "Erased customer", so your totals
								don't change.
							</p>
						{:else}
							<p>They have no orders, so they're deleted.</p>
						{/if}
						<p class="text-slate-600 dark:text-slate-300">
							Backups made before still hold them. This can't be undone.
						</p>
						<ConfirmInline
							message="Erase {customerName(c)}?"
							confirm="Erase"
							{busy}
							onconfirm={erase}
							oncancel={() => (erasing = false)}
						/>
					</div>
				{/if}
			</section>
		</div>
	</div>

	<CustomerEditDialog bind:open={editOpen} customer={c} onsaved={(saved) => (customer = saved)} />
	{#if write}
		<AddressDialog
			bind:open={addressOpen}
			customer={c}
			address={editing}
			onsaved={(saved) => (customer = saved)}
		/>
	{/if}
{/if}
