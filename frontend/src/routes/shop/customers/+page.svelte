<script lang="ts">
	// Everyone you sell to, as rows: what they ordered and owe, with tabs,
	// a search and a sort kept in the address, so Back finds the same list.
	import ListSkeleton from '#lib/components/ListSkeleton.svelte';
	import Notice from '#lib/components/Notice.svelte';
	import PageTitle from '#lib/components/PageTitle.svelte';
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { Customer } from '#lib/api/types.ts';
	import CustomerEditDialog from '#lib/components/shop/CustomerEditDialog.svelte';
	import CustomerImportDialog from '#lib/components/shop/CustomerImportDialog.svelte';
	import { onLiveChange } from '#lib/state/live.ts';
	import { canWorkShop } from '#lib/state/prefs.svelte.ts';
	import { costs, dateOnly } from '#lib/util/format.ts';
	import {
		CUSTOMER_SORTS,
		CUSTOMER_VIEWS,
		customerMatches,
		inCustomerView,
		owes,
		sortCustomers,
		type CustomerSort,
		contactOf,
		customerName,
		allTags,
		hasTag
	} from '#lib/util/customers.ts';
	import { onMount } from 'svelte';
	import { shipsTo } from '#lib/util/addresses.ts';

	let customers = $state<Customer[] | null>(null);
	let error = $state<string | null>(null);
	let view = $state<string>('all');
	let q = $state('');
	let sort = $state<CustomerSort>('name');
	let tag = $state('');
	let adding = $state(false);
	let importing = $state(false);
	let ready = false;

	async function load() {
		error = null;
		try {
			customers = await api.customers();
		} catch (e) {
			error = e instanceof ApiError ? e.message : 'Could not load the customers.';
		}
	}

	onMount(() => {
		const params = new URLSearchParams(location.search);
		const v = params.get('view');
		if (CUSTOMER_VIEWS.some((x) => x.id === v)) view = v!;
		const s = params.get('sort');
		if (CUSTOMER_SORTS.some((x) => x.id === s)) sort = s as CustomerSort;
		q = params.get('q') ?? '';
		tag = params.get('tag') ?? '';
		ready = true;
		load();
		// Etsy brings customers with its orders, so either can change the list.
		return onLiveChange(['customers', 'orders'], () => load());
	});

	// The tab, search and sort in the address, left out at their defaults.
	$effect(() => {
		const wanted = { view, q: q.trim(), sort, tag };
		if (!ready) return;
		const url = new URL(location.href);
		for (const [k, v] of Object.entries(wanted)) {
			const plain = (k === 'view' && v === 'all') || (k === 'sort' && v === 'name') || !v;
			if (plain) url.searchParams.delete(k);
			else url.searchParams.set(k, v);
		}
		if (url.href !== location.href) history.replaceState(history.state, '', url);
	});

	/** A customer just added: on to their page. */
	function added(c: Customer) {
		goto(resolve('/shop/customers/[id]', { id: c.id }));
	}

	const current = $derived((customers ?? []).filter((c) => !c.archived_at));
	const counts = $derived(
		Object.fromEntries(
			CUSTOMER_VIEWS.map((v) => [
				v.id,
				(customers ?? []).filter((c) => inCustomerView(c, v.id)).length
			])
		)
	);
	const shown = $derived(
		sortCustomers(
			(customers ?? []).filter(
				(c) => inCustomerView(c, view) && customerMatches(c, q) && (!tag || hasTag(c, tag))
			),
			sort
		)
	);
	/** What everyone still owes, by currency. */
	const owedAll = $derived.by(() => {
		const sum: Record<string, number> = {};
		for (const c of current)
			for (const [cur, v] of Object.entries(c.owed)) sum[cur] = (sum[cur] ?? 0) + v;
		return sum;
	});
	const openAll = $derived(current.reduce((n, c) => n + c.open_orders, 0));
	const newLately = $derived.by(() => {
		const since = Date.now() - 30 * 24 * 3600 * 1000;
		return current.filter((c) => Date.parse(c.created_at) >= since).length;
	});
	const write = $derived(canWorkShop());
	const tags = $derived(allTags(customers ?? []));

	/** Up to two letters for the circle on a customer's row. */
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
	/** Where they are, from their first address. */
	function place(c: Customer) {
		const a = shipsTo(c);
		return a ? [a.city, a.region].filter(Boolean).join(', ') : '';
	}
</script>

<svelte:head><title>Customers · Rollcall</title></svelte:head>

<header class="mb-4 flex flex-wrap items-end justify-between gap-3">
	<PageTitle eyebrow="Shop" title="Customers" />
	<div class="flex flex-wrap gap-2">
		<!-- Everyone, archived too, whatever the list shows. -->
		<a href={api.customersCsvUrl()} download class="btn-outline">Download CSV</a>
		{#if write}
			<button type="button" class="btn-outline" onclick={() => (importing = true)}>Import</button>
			<button type="button" class="btn-primary" onclick={() => (adding = true)}>
				+ New customer
			</button>
		{/if}
	</div>
</header>

{#if error}
	<Notice kind="error">
		<p>{error}</p>
		<button type="button" class="link-action mt-1" onclick={load}>Try again</button>
	</Notice>
{:else if !customers}
	<ListSkeleton rows label="Loading customers…" />
{:else if !customers.length}
	<div class="card py-10 text-center">
		<p class="font-semibold">No customers yet</p>
		<p class="mt-1 text-sm text-slate-600 dark:text-slate-300">
			Add the people you sell to, import them from a file, or add them as you go from a new order.
			Etsy buyers come in with their orders.
		</p>
		{#if write}
			<button type="button" class="btn-primary mt-4" onclick={() => (adding = true)}>
				+ New customer
			</button>
		{/if}
	</div>
{:else}
	<dl class="mb-5 grid grid-cols-2 gap-3 lg:grid-cols-4">
		<div class="stat-tile">
			<dt class="stat-label">Customers</dt>
			<dd class="stat-value">{current.length}</dd>
		</div>
		<div class="stat-tile">
			<dt class="stat-label">Owed to you</dt>
			<dd class="stat-value">{costs(owedAll) || 'Nothing'}</dd>
		</div>
		<div class="stat-tile">
			<dt class="stat-label">Open orders</dt>
			<dd class="stat-value">{openAll}</dd>
		</div>
		<div class="stat-tile">
			<dt class="stat-label">New, 30 days</dt>
			<dd class="stat-value">{newLately}</dd>
		</div>
	</dl>
	<div class="mb-3 flex flex-wrap gap-1" role="group" aria-label="Show">
		{#each CUSTOMER_VIEWS as v (v.id)}
			<button
				type="button"
				aria-pressed={view === v.id}
				onclick={() => (view = v.id)}
				class="pill-tab {view === v.id ? 'pill-tab-on' : ''}"
			>
				{v.label} <span class="tabular-nums opacity-80">{counts[v.id]}</span>
			</button>
		{/each}
	</div>
	{#if tags.length}
		<div class="mb-3 flex flex-wrap items-center gap-1" role="group" aria-label="Tags">
			{#each tags as t (t.tag)}
				{@const on = tag.toLowerCase() === t.tag.toLowerCase()}
				<button
					type="button"
					aria-pressed={on}
					onclick={() => (tag = on ? '' : t.tag)}
					class="pill-tab {on ? 'pill-tab-on' : ''}"
				>
					{t.tag} <span class="tabular-nums opacity-80">{t.count}</span>
				</button>
			{/each}
		</div>
	{/if}
	<div class="mb-3 flex flex-wrap items-center gap-2">
		<input
			type="search"
			bind:value={q}
			placeholder="Search name, email, phone, address…"
			aria-label="Search customers"
			data-shortcut="search"
			class="field min-w-48 flex-1"
		/>
		<label class="flex items-center gap-2 text-sm">
			<span class="text-slate-600 dark:text-slate-300">Sort</span>
			<select bind:value={sort} aria-label="Sort" class="field">
				{#each CUSTOMER_SORTS as s (s.id)}<option value={s.id}>{s.label}</option>{/each}
			</select>
		</label>
	</div>
	<p class="sr-only" aria-live="polite">
		{shown.length === 1 ? '1 customer' : `${shown.length} customers`}
	</p>
	{#if shown.length}
		<ul class="card divide-y divide-slate-100 p-0 dark:divide-line-soft">
			{#each shown as c (c.id)}
				<li>
					<a
						href={resolve('/shop/customers/[id]', { id: c.id })}
						class="flex items-center gap-3 px-4 py-3 hover:bg-slate-50 dark:hover:bg-white/5"
					>
						<span
							class="flex size-10 shrink-0 items-center justify-center rounded-full bg-accent-100 font-mono text-sm font-bold text-accent-800 ring-1 ring-accent-200 dark:bg-accent-950 dark:text-accent-200 dark:ring-accent-900"
							aria-hidden="true"
						>
							{initials(customerName(c))}
						</span>
						<span class="min-w-0 flex-1">
							<span class="block truncate font-semibold">{customerName(c)}</span>
							<span class="block truncate text-sm text-slate-600 dark:text-slate-300">
								{[contactOf(c), c.email, place(c)].filter(Boolean).join(' · ') || ' '}
							</span>
							{#if c.tags?.length}
								<span class="mt-1 flex flex-wrap gap-1">
									{#each c.tags as t (t)}<span class="tag-chip">{t}</span>{/each}
								</span>
							{/if}
						</span>
						<span
							class="hidden w-24 text-right text-sm text-slate-600 tabular-nums sm:block dark:text-slate-300"
						>
							{ordersText(c)}
						</span>
						<span
							class="hidden w-28 text-right text-sm text-slate-600 md:block dark:text-slate-300"
						>
							{c.last_ordered_on ? dateOnly(c.last_ordered_on) : ''}
						</span>
						<span class="w-32 text-right">
							<span class="block font-mono font-semibold tabular-nums">{costs(c.spent)}</span>
							{#if owes(c)}
								<span class="block text-xs font-semibold text-rose-700 dark:text-rose-400">
									Owes {costs(c.owed)}
								</span>
							{/if}
						</span>
					</a>
				</li>
			{/each}
		</ul>
	{:else}
		<p class="py-8 text-center text-slate-500 dark:text-slate-400">No customer matches that.</p>
	{/if}
{/if}

{#if write}
	<CustomerEditDialog bind:open={adding} onsaved={added} />
	<CustomerImportDialog bind:open={importing} onimported={load} />
{/if}
