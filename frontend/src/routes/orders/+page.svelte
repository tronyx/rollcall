<script lang="ts">
	import Notice from '#lib/components/Notice.svelte';
	import { resolve } from '$app/paths';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { Order } from '#lib/api/types.ts';
	import { prefs } from '#lib/state/prefs.svelte.ts';
	import { dateOnly, money } from '#lib/util/format.ts';
	import { orderName, overdue, statusOf, VIEWS } from '#lib/util/orders.ts';
	import { onMount } from 'svelte';

	let orders = $state<Order[] | null>(null);
	let error = $state<string | null>(null);
	let view = $state('open');
	let q = $state('');

	async function load() {
		error = null;
		try {
			orders = await api.orders();
		} catch (e) {
			error = e instanceof ApiError ? e.message : 'Could not load the orders.';
		}
	}

	onMount(() => {
		const params = new URLSearchParams(location.search);
		const wanted = params.get('view');
		if (VIEWS.some((v) => v.id === wanted)) view = wanted!;
		q = params.get('customer') ?? '';
		load();
	});

	function pick(id: string) {
		view = id;
		const url = new URL(location.href);
		if (id === 'open') url.searchParams.delete('view');
		else url.searchParams.set('view', id);
		history.replaceState(history.state, '', url);
	}

	const counts = $derived(
		Object.fromEntries(
			VIEWS.map((v) => [
				v.id,
				(orders ?? []).filter((o) => !v.statuses.length || v.statuses.includes(o.status)).length
			])
		)
	);
	const shown = $derived.by(() => {
		const statuses = VIEWS.find((v) => v.id === view)?.statuses ?? [];
		const words = q.trim().toLowerCase().split(/\s+/).filter(Boolean);
		return (orders ?? []).filter((o) => {
			if (statuses.length && !statuses.includes(o.status)) return false;
			if (!words.length) return true;
			const hay = [
				o.customer_name,
				o.source,
				o.external_ref,
				o.notes,
				o.tracking,
				...o.items.map((i) => i.description)
			]
				.filter(Boolean)
				.join(' ')
				.toLowerCase();
			return words.every((w) =>
				/^#\d+$/.test(w) ? Number(w.slice(1)) === o.number : hay.includes(w)
			);
		});
	});
	// What the open orders still need: pieces left to print, and how many are late.
	const open = $derived(
		(orders ?? []).filter((o) => ['confirmed', 'printing', 'ready', 'pickup'].includes(o.status))
	);
	const late = $derived(open.filter((o) => overdue(o)).length);
	const toPrint = $derived(open.reduce((n, o) => n + Math.max(0, o.pieces - o.printed), 0));

	function itemsLine(o: Order): string {
		const parts = o.items.map((i) =>
			i.quantity > 1 ? `${i.quantity} × ${i.description}` : i.description
		);
		return parts.length > 3
			? `${parts.slice(0, 3).join(', ')} and ${parts.length - 3} more`
			: parts.join(', ');
	}
</script>

<svelte:head><title>Orders · Rollcall</title></svelte:head>

<header class="mb-4 flex flex-wrap items-center justify-between gap-3">
	<h1 class="text-xl font-bold tracking-tight">Orders</h1>
	<div class="flex flex-wrap gap-2">
		<a href={resolve('/orders/sales')} class="btn-outline font-semibold">Sales</a>
		<a href={resolve('/customers')} class="btn-outline font-semibold">Customers</a>
		<a href={resolve('/orders/[id]', { id: 'new' })} class="btn-primary shadow-sm" data-write>
			+ New order
		</a>
	</div>
</header>

<!-- Only when the server said so: a failed load isn't "turned off". -->
{#if prefs.ordersKnown && !prefs.orders && !error}
	<div class="mb-3">
		<Notice kind="info">
			Orders is turned off for your account, so it isn't in the menu. Turn it on in
			<a class="font-semibold underline" href="{resolve('/settings')}#orders">Settings › Orders</a>.
		</Notice>
	</div>
{/if}

{#if error}
	<Notice kind="error">
		<p>{error}</p>
		<button type="button" class="link-action mt-1" onclick={load}>Try again</button>
	</Notice>
{:else if !orders}
	<p class="py-12 text-center text-slate-500 dark:text-slate-400">Loading orders…</p>
{:else}
	{#if open.length}
		<p class="mb-3 text-sm text-slate-600 dark:text-slate-300">
			{open.length === 1 ? '1 open order' : `${open.length} open orders`}{toPrint
				? `, ${toPrint} ${toPrint === 1 ? 'piece' : 'pieces'} still to print`
				: ''}{#if late}, <span class="font-semibold text-rose-700 dark:text-rose-400">
					{late} past due
				</span>{/if}.
		</p>
	{/if}
	<div class="mb-4 flex flex-wrap items-center gap-2">
		<div class="flex flex-wrap gap-1" role="group" aria-label="Show">
			{#each VIEWS as v (v.id)}
				<button
					type="button"
					aria-pressed={view === v.id}
					onclick={() => pick(v.id)}
					class="rounded-full px-3 py-1.5 text-sm font-medium {view === v.id
						? 'bg-orange-700 text-white'
						: 'text-slate-700 ring-1 ring-slate-300 hover:bg-slate-50 dark:text-slate-200 dark:ring-slate-700 dark:hover:bg-slate-800'}"
				>
					{v.label} <span class="tabular-nums opacity-80">{counts[v.id]}</span>
				</button>
			{/each}
		</div>
		<input
			type="search"
			bind:value={q}
			placeholder="Search customer, item, #12…"
			aria-label="Search orders"
			class="field min-w-48 flex-1"
		/>
	</div>

	{#if !orders.length}
		<div class="card py-10 text-center">
			<p class="font-semibold">No orders yet</p>
			<p class="mt-1 text-sm text-slate-600 dark:text-slate-300">
				Add one for each sale: who it's for, what to print, and what it costs. Link the prints you
				make for it to see what it cost you and what you made.
			</p>
		</div>
	{:else if !shown.length}
		<p class="py-8 text-center text-slate-500 dark:text-slate-400">No orders here.</p>
	{:else}
		<ul class="card divide-y divide-slate-100 p-0 dark:divide-slate-800">
			{#each shown as o (o.id)}
				{@const s = statusOf(o.status)}
				<li>
					<a
						href={resolve('/orders/[id]', { id: o.id })}
						class="flex flex-wrap items-center gap-x-4 gap-y-1 px-4 py-3 hover:bg-slate-50 dark:hover:bg-slate-800/60"
					>
						<span class="w-12 font-semibold tabular-nums">{orderName(o)}</span>
						<span class="min-w-0 flex-1">
							<span class="block truncate font-medium">
								{o.customer_name ?? 'No customer'}{#if o.source}<span
										class="font-normal text-slate-500 dark:text-slate-400"
									>
										{' · '}{o.source}
									</span>{/if}
							</span>
							<span class="block truncate text-sm text-slate-600 dark:text-slate-300">
								{itemsLine(o) || 'No items'}
							</span>
						</span>
						<span class="flex w-full flex-wrap items-center gap-2 text-sm sm:w-auto">
							{#if o.pieces && o.status !== 'quote' && o.status !== 'cancelled'}
								<span class="text-slate-600 tabular-nums dark:text-slate-300">
									{o.printed} of {o.pieces} printed
								</span>
							{/if}
							{#if o.due_date}
								<span
									class={overdue(o)
										? 'font-semibold text-rose-700 dark:text-rose-400'
										: 'text-slate-600 dark:text-slate-300'}
								>
									{#if overdue(o)}<span aria-hidden="true">⚠</span> Late:{/if}
									Due {dateOnly(o.due_date)}
								</span>
							{/if}
							<span class="rounded-full px-2 py-0.5 text-xs font-semibold {s.badge}">
								{s.label}
							</span>
							{#if o.paid_at}
								<span
									class="rounded-full px-2 py-0.5 text-xs font-semibold text-emerald-800 ring-1 ring-emerald-300 dark:text-emerald-300 dark:ring-emerald-800"
								>
									Paid
								</span>
							{:else if o.amount_paid > 0}
								<span
									class="rounded-full px-2 py-0.5 text-xs font-semibold text-amber-800 ring-1 ring-amber-300 dark:text-amber-300 dark:ring-amber-800"
								>
									<span aria-hidden="true">◐</span> Part paid
								</span>
							{/if}
							<span class="ml-auto w-24 text-right font-semibold tabular-nums">
								{money(o.total, o.currency)}
							</span>
						</span>
					</a>
				</li>
			{/each}
		</ul>
	{/if}
{/if}
