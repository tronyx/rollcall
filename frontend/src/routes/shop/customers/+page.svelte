<script lang="ts">
	import { changed, unsaved } from '#lib/state/unsaved.svelte.ts';
	import Notice from '#lib/components/Notice.svelte';
	import PageTitle from '#lib/components/PageTitle.svelte';
	import { resolve } from '$app/paths';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { Address, Customer, NewCustomer } from '#lib/api/types.ts';
	import AddressDialog from '#lib/components/AddressDialog.svelte';
	import ConfirmInline from '#lib/components/ConfirmInline.svelte';
	import Modal from '#lib/components/Modal.svelte';
	import { canWorkShop } from '#lib/state/prefs.svelte.ts';
	import { costs } from '#lib/util/format.ts';
	import { addressLines } from '#lib/util/orders.ts';
	import { onMount } from 'svelte';

	let customers = $state<Customer[] | null>(null);
	let error = $state<string | null>(null);
	let busy = $state(false);
	let q = $state('');
	/** Archived customers are left out unless asked for. */
	let showArchived = $state(false);

	/** The customer whose details are showing. */
	let viewingId = $state<string | null>(null);
	let viewOpen = $state(false);
	const viewing = $derived(customers?.find((c) => c.id === viewingId) ?? null);
	let deleting = $state(false);

	/** The customer being changed, or 'new'. */
	let editingId = $state<string | null>(null);
	let editOpen = $state(false);
	const editing = $derived(customers?.find((c) => c.id === editingId) ?? null);
	let form = $state<NewCustomer>({ name: '' });
	let formError = $state<string | null>(null);

	/** The address pop-up, over the edit one (null adds an address). */
	let addressEditing = $state<Address | null>(null);
	let addressOpen = $state(false);
	let deletingAddress = $state<string | null>(null);

	async function load() {
		try {
			customers = await api.customers();
		} catch (e) {
			error = e instanceof ApiError ? e.message : 'Could not load the customers.';
		}
	}
	onMount(load);

	function replaced(c: Customer) {
		customers = (customers ?? []).map((x) => (x.id === c.id ? c : x));
	}

	function show(c: Customer) {
		viewingId = c.id;
		deleting = false;
		viewOpen = true;
	}

	// The customer as the form opened or was last saved.
	let opened: unknown = null;
	unsaved(() => editOpen && changed(form, opened), 'the customer');

	function edit(c: Customer | null) {
		editingId = c?.id ?? 'new';
		formError = null;
		deletingAddress = null;
		form = c
			? { name: c.name, email: c.email ?? '', phone: c.phone ?? '', notes: c.notes ?? '' }
			: { name: '', email: '', phone: '', notes: '' };
		viewOpen = false;
		editOpen = true;
		opened = $state.snapshot(form);
	}

	async function save(e: SubmitEvent) {
		e.preventDefault();
		if (!form.name.trim()) return;
		busy = true;
		formError = null;
		try {
			if (editingId === 'new') {
				const added = await api.createCustomer(form);
				opened = $state.snapshot(form);
				await load();
				// Stay here, so their addresses can go in next.
				editingId = added.id;
			} else if (editingId) {
				await api.updateCustomer(editingId, form);
				await load();
				editOpen = false;
			}
		} catch (err) {
			formError = err instanceof ApiError ? err.message : 'Could not save the customer.';
		} finally {
			busy = false;
		}
	}

	async function remove(id: string) {
		busy = true;
		try {
			await api.deleteCustomer(id);
			deleting = false;
			viewOpen = false;
			await load();
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not delete the customer.';
		} finally {
			busy = false;
		}
	}

	// A customer with orders is archived, not deleted, so their orders
	// keep them.
	async function archive(c: Customer, on: boolean) {
		busy = true;
		error = null;
		try {
			replaced(await (on ? api.archiveCustomer(c.id) : api.unarchiveCustomer(c.id)));
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not archive the customer.';
		} finally {
			busy = false;
		}
	}

	function openAddress(a: Address | null) {
		addressEditing = a;
		addressOpen = true;
	}

	async function removeAddress(c: Customer, a: Address) {
		busy = true;
		try {
			replaced(await api.deleteAddress(c.id, a.id));
			deletingAddress = null;
		} catch (err) {
			formError = err instanceof ApiError ? err.message : 'Could not delete the address.';
		} finally {
			busy = false;
		}
	}

	const shown = $derived.by(() => {
		const words = q.trim().toLowerCase().split(/\s+/).filter(Boolean);
		return (customers ?? []).filter((c) => {
			if (c.archived_at && !showArchived) return false;
			const hay = [
				c.name,
				c.email,
				c.phone,
				c.notes,
				...c.addresses.flatMap((a) => [a.label, ...addressLines(a)])
			]
				.filter(Boolean)
				.join(' ')
				.toLowerCase();
			return words.every((w) => hay.includes(w));
		});
	});
	const write = $derived(canWorkShop());

	function ordersHref(c: Customer) {
		return `${resolve('/shop/orders')}?view=all&customer_id=${encodeURIComponent(c.id)}`;
	}
	/** Up to two letters for the circle on a customer's card. */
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
	function ordersText(c: Customer) {
		return c.order_count === 1 ? '1 order' : `${c.order_count} orders`;
	}
</script>

<svelte:head><title>Customers · Rollcall</title></svelte:head>

<header class="mb-4 flex flex-wrap items-end justify-between gap-3">
	<PageTitle eyebrow="Shop" title="Customers" />
	{#if write}
		<button type="button" class="btn-primary" onclick={() => edit(null)}> + New customer </button>
	{/if}
</header>

{#if error}<div class="mb-3"><Notice kind="error">{error}</Notice></div>{/if}

{#snippet addressCard(a: Address, c: Customer)}
	<p class="font-semibold">{a.label}</p>
	{#each addressLines(a, c.name) as line, n (n)}
		<p class="whitespace-pre-line text-slate-600 dark:text-slate-300">{line}</p>
	{/each}
{/snippet}

{#if !customers}
	{#if !error}<p class="py-12 text-center text-slate-500 dark:text-slate-400">Loading…</p>{/if}
{:else if !customers.length}
	<div class="card py-10 text-center">
		<p class="font-semibold">No customers yet</p>
		<p class="mt-1 text-sm text-slate-600 dark:text-slate-300" data-write>
			Add the people you sell to, or add them as you go from a new order.
		</p>
	</div>
{:else}
	<input
		type="search"
		bind:value={q}
		placeholder="Search name, email, address…"
		aria-label="Search customers"
		class="field mb-2 w-full"
	/>
	<label class="mb-3 flex items-center gap-2 text-sm text-slate-600 dark:text-slate-300">
		<input type="checkbox" bind:checked={showArchived} />
		Show archived
	</label>
	<ul class="grid grid-cols-1 gap-3 sm:grid-cols-2 xl:grid-cols-3">
		{#each shown as c (c.id)}
			<li class="min-w-0">
				<button
					type="button"
					class="card flex h-full w-full flex-col gap-3 text-left transition hover:ring-accent-300 hover:shadow-md motion-safe:hover:-translate-y-0.5 dark:hover:ring-accent-800"
					onclick={() => show(c)}
				>
					<span class="flex w-full min-w-0 items-center gap-3">
						<span
							class="flex size-11 shrink-0 items-center justify-center rounded-full bg-accent-100 font-mono text-sm font-bold text-accent-800 ring-1 ring-accent-200 dark:bg-accent-950 dark:text-accent-200 dark:ring-accent-900"
							aria-hidden="true"
						>
							{initials(c.name)}
						</span>
						<span class="min-w-0 flex-1">
							<span class="block truncate text-base font-semibold">{c.name}</span>
							{#if c.email || c.phone}
								<span class="block truncate text-sm text-slate-600 dark:text-slate-300">
									{[c.email, c.phone].filter(Boolean).join(' · ')}
								</span>
							{/if}
						</span>
						<span class="text-slate-500 dark:text-slate-400" aria-hidden="true">›</span>
					</span>
					<span
						class="mt-auto flex w-full flex-wrap items-baseline justify-between gap-x-3 gap-y-1 border-t border-slate-100 pt-3 dark:border-line-soft"
					>
						<span
							class="font-mono text-sm font-semibold text-slate-700 tabular-nums dark:text-slate-200"
						>
							{ordersText(c)}
						</span>
						{#if Object.keys(c.spent).length}
							<span class="font-mono text-lg font-semibold tracking-tight tabular-nums">
								{costs(c.spent)}
							</span>
						{/if}
					</span>
				</button>
			</li>
		{:else}
			<li class="card col-span-full py-6 text-center text-sm text-slate-500 dark:text-slate-400">
				No customer matches that.
			</li>
		{/each}
	</ul>
{/if}

<Modal bind:open={viewOpen} title={viewing?.name ?? 'Customer'} width="lg">
	{#if viewing}
		{@const c = viewing}
		<dl class="grid gap-3 text-sm">
			{#if c.email}
				<div>
					<dt class="field-label">Email</dt>
					<dd><a class="link-action" href="mailto:{c.email}">{c.email}</a></dd>
				</div>
			{/if}
			{#if c.phone}
				<div>
					<dt class="field-label">Phone</dt>
					<dd><a class="link-action" href="tel:{c.phone}">{c.phone}</a></dd>
				</div>
			{/if}
			{#if c.notes}
				<div>
					<dt class="field-label">Notes</dt>
					<dd class="whitespace-pre-line">{c.notes}</dd>
				</div>
			{/if}
			<div>
				<dt class="field-label">Orders</dt>
				<dd>
					<a class="link-action" href={ordersHref(c)}>{ordersText(c)}</a>
					{#if Object.keys(c.spent).length}
						<span class="text-slate-600 tabular-nums dark:text-slate-300">
							· {costs(c.spent)} spent
						</span>
					{/if}
				</dd>
			</div>
			<div>
				<dt class="field-label">{c.addresses.length === 1 ? 'Address' : 'Addresses'}</dt>
				<dd>
					{#if c.addresses.length}
						<ul class="mt-1 grid gap-2 sm:grid-cols-2">
							{#each c.addresses as a (a.id)}
								<li class="rounded-lg px-3 py-2 ring-1 ring-slate-200 dark:ring-line-strong">
									{@render addressCard(a, c)}
								</li>
							{/each}
						</ul>
					{:else}
						<span class="text-slate-500 dark:text-slate-400">None yet</span>
					{/if}
				</dd>
			</div>
		</dl>
		{#if write}
			<div class="mt-5 flex flex-wrap items-center gap-2">
				<a class="btn-primary" href="{resolve('/shop/orders/[id]', { id: 'new' })}?customer={c.id}">
					New order
				</a>
				<button type="button" class="btn-outline" onclick={() => edit(c)}>Edit</button>
				{#if c.archived_at}
					<span class="ml-auto text-sm text-slate-500 dark:text-slate-400">Archived</span>
					<button
						type="button"
						class="link-action"
						disabled={busy}
						onclick={() => archive(c, false)}
					>
						Unarchive
					</button>
				{:else if c.order_count > 0}
					<button
						type="button"
						class="ml-auto link-action"
						disabled={busy}
						onclick={() => archive(c, true)}
					>
						Archive
					</button>
				{:else if deleting}
					<ConfirmInline
						message="Delete {c.name}?"
						confirm="Delete"
						{busy}
						onconfirm={() => remove(c.id)}
						oncancel={() => (deleting = false)}
					/>
				{:else}
					<button
						type="button"
						class="ml-auto font-medium text-red-700 hover:underline dark:text-red-400"
						onclick={() => (deleting = true)}
					>
						Delete
					</button>
				{/if}
			</div>
		{/if}
	{/if}
</Modal>

<Modal
	bind:open={editOpen}
	title={editingId === 'new' ? 'New customer' : `Edit ${editing?.name ?? 'customer'}`}
	width="xl"
>
	{#if formError}<div class="mb-3"><Notice kind="error">{formError}</Notice></div>{/if}
	<form onsubmit={save} class="grid gap-3 sm:grid-cols-2">
		<label class="block">
			<span class="field-label">Name *</span>
			<input bind:value={form.name} required class="field mt-1 w-full" />
		</label>
		<label class="block">
			<span class="field-label">Email</span>
			<input type="email" bind:value={form.email} class="field mt-1 w-full" />
		</label>
		<label class="block">
			<span class="field-label">Phone</span>
			<input type="tel" bind:value={form.phone} class="field mt-1 w-full" />
		</label>
		<label class="block">
			<span class="field-label">Notes</span>
			<input bind:value={form.notes} class="field mt-1 w-full" />
		</label>

		<section class="sm:col-span-2">
			<h3 class="field-label">Addresses</h3>
			{#if editing}
				{@const c = editing}
				<ul class="mt-1 grid gap-2 text-sm sm:grid-cols-2">
					{#each c.addresses as a (a.id)}
						<li class="rounded-lg px-3 py-2 ring-1 ring-slate-200 dark:ring-line-strong">
							{@render addressCard(a, c)}
							<div class="mt-1 flex flex-wrap gap-3 text-xs">
								{#if deletingAddress === a.id}
									<ConfirmInline
										message="Delete {a.label}?"
										confirm="Delete"
										{busy}
										onconfirm={() => removeAddress(c, a)}
										oncancel={() => (deletingAddress = null)}
									/>
								{:else}
									<button type="button" class="link-action text-xs" onclick={() => openAddress(a)}>
										Edit
									</button>
									<button
										type="button"
										class="font-medium text-red-700 hover:underline dark:text-red-400"
										onclick={() => (deletingAddress = a.id)}
									>
										Delete
									</button>
								{/if}
							</div>
						</li>
					{/each}
					<li>
						<button
							type="button"
							class="btn-outline h-full min-h-12 w-full text-sm"
							onclick={() => openAddress(null)}
						>
							+ Add address
						</button>
					</li>
				</ul>
			{:else}
				<p class="mt-1 text-sm text-slate-500 dark:text-slate-400">
					Add the customer first, then their addresses.
				</p>
			{/if}
		</section>

		<div class="mt-2 flex gap-2 sm:col-span-2">
			<button type="submit" class="btn-primary" disabled={busy}>
				{editingId === 'new' ? 'Add customer' : 'Save'}
			</button>
			<button type="button" class="btn-outline" onclick={() => (editOpen = false)}> Cancel </button>
		</div>
	</form>
</Modal>

{#if editing}
	<AddressDialog
		bind:open={addressOpen}
		customer={editing}
		address={addressEditing}
		onsaved={(c) => replaced(c)}
	/>
{/if}
