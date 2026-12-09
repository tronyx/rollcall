<script lang="ts">
	import Notice from '#lib/components/Notice.svelte';
	import { resolve } from '$app/paths';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { Customer, NewCustomer } from '#lib/api/types.ts';
	import ConfirmInline from '#lib/components/ConfirmInline.svelte';
	import { canWrite } from '#lib/state/session.svelte.ts';
	import { costs } from '#lib/util/format.ts';
	import { onMount } from 'svelte';

	let customers = $state<Customer[] | null>(null);
	let error = $state<string | null>(null);
	let busy = $state(false);
	let q = $state('');
	/** The customer being changed, or 'new'. */
	let editing = $state<string | null>(null);
	let form = $state<NewCustomer>({ name: '' });
	let deleting = $state<string | null>(null);

	async function load() {
		try {
			customers = await api.customers();
		} catch (e) {
			error = e instanceof ApiError ? e.message : 'Could not load the customers.';
		}
	}
	onMount(load);

	function start(c: Customer | null) {
		editing = c?.id ?? 'new';
		form = c
			? { name: c.name, email: c.email, phone: c.phone, address: c.address, notes: c.notes }
			: { name: '', email: '', phone: '', address: '', notes: '' };
	}

	async function save(e: SubmitEvent) {
		e.preventDefault();
		if (!form.name.trim()) return;
		busy = true;
		error = null;
		try {
			if (editing === 'new') await api.createCustomer(form);
			else if (editing) await api.updateCustomer(editing, form);
			editing = null;
			await load();
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not save the customer.';
		} finally {
			busy = false;
		}
	}

	async function remove(id: string) {
		busy = true;
		try {
			await api.deleteCustomer(id);
			deleting = null;
			await load();
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not delete the customer.';
		} finally {
			busy = false;
		}
	}

	const shown = $derived.by(() => {
		const words = q.trim().toLowerCase().split(/\s+/).filter(Boolean);
		return (customers ?? []).filter((c) => {
			const hay = [c.name, c.email, c.phone, c.address, c.notes]
				.filter(Boolean)
				.join(' ')
				.toLowerCase();
			return words.every((w) => hay.includes(w));
		});
	});
	const write = $derived(canWrite());
</script>

<svelte:head><title>Customers · Rollcall</title></svelte:head>

<p class="mb-2 text-sm"><a href={resolve('/orders')} class="link-action">← Orders</a></p>
<header class="mb-4 flex flex-wrap items-center justify-between gap-3">
	<h1 class="text-xl font-bold tracking-tight">Customers</h1>
	{#if write}
		<button type="button" class="btn-primary shadow-sm" onclick={() => start(null)}>
			+ New customer
		</button>
	{/if}
</header>

{#if error}<div class="mb-3"><Notice kind="error">{error}</Notice></div>{/if}

{#snippet editor()}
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
		<label class="block sm:row-span-2">
			<span class="field-label">Shipping address</span>
			<textarea bind:value={form.address} rows="3" class="field mt-1 w-full"></textarea>
		</label>
		<label class="block">
			<span class="field-label">Notes</span>
			<input bind:value={form.notes} class="field mt-1 w-full" />
		</label>
		<div class="flex gap-2 sm:col-span-2">
			<button type="submit" class="btn-primary" disabled={busy}>
				{editing === 'new' ? 'Add customer' : 'Save'}
			</button>
			<button type="button" class="btn-outline" onclick={() => (editing = null)}>Cancel</button>
		</div>
	</form>
{/snippet}

{#if editing === 'new'}
	<section class="card mb-4">{@render editor()}</section>
{/if}

{#if !customers}
	{#if !error}<p class="py-12 text-center text-slate-500 dark:text-slate-400">Loading…</p>{/if}
{:else if !customers.length}
	<div class="card py-10 text-center">
		<p class="font-semibold">No customers yet</p>
		<p class="mt-1 text-sm text-slate-600 dark:text-slate-300">
			Add the people you sell to, or add them as you go from a new order.
		</p>
	</div>
{:else}
	<input
		type="search"
		bind:value={q}
		placeholder="Search name, email, address…"
		aria-label="Search customers"
		class="field mb-3 w-full"
	/>
	<ul class="card divide-y divide-slate-100 p-0 dark:divide-slate-800">
		{#each shown as c (c.id)}
			<li class="px-4 py-3">
				{#if editing === c.id}
					{@render editor()}
				{:else}
					<div class="flex flex-wrap items-start gap-x-4 gap-y-1">
						<div class="min-w-0 flex-1">
							<p class="font-medium">{c.name}</p>
							<p class="text-sm text-slate-600 dark:text-slate-300">
								{[c.email, c.phone].filter(Boolean).join(' · ')}
							</p>
							{#if c.address}<p
									class="text-sm whitespace-pre-line text-slate-500 dark:text-slate-400"
								>
									{c.address}
								</p>{/if}
						</div>
						<div class="text-right text-sm">
							<a
								class="link-action"
								href="{resolve('/orders')}?view=all&customer={encodeURIComponent(c.name)}"
							>
								{c.order_count === 1 ? '1 order' : `${c.order_count} orders`}
							</a>
							{#if Object.keys(c.spent).length}
								<p class="text-slate-600 tabular-nums dark:text-slate-300">{costs(c.spent)}</p>
							{/if}
						</div>
						{#if write}
							<div class="flex w-full flex-wrap gap-3 text-sm sm:w-auto">
								<a
									class="link-action"
									href="{resolve('/orders/[id]', { id: 'new' })}?customer={c.id}"
								>
									New order
								</a>
								<button type="button" class="link-action" onclick={() => start(c)}>Edit</button>
								{#if deleting === c.id}
									<ConfirmInline
										message="Delete {c.name}? Their orders stay."
										confirm="Delete"
										{busy}
										onconfirm={() => remove(c.id)}
										oncancel={() => (deleting = null)}
									/>
								{:else}
									<button
										type="button"
										class="font-medium text-red-700 hover:underline dark:text-red-400"
										onclick={() => (deleting = c.id)}
									>
										Delete
									</button>
								{/if}
							</div>
						{/if}
					</div>
				{/if}
			</li>
		{/each}
	</ul>
{/if}
