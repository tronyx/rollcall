<script lang="ts">
	import Notice from '#lib/components/Notice.svelte';
	import PageTitle from '#lib/components/PageTitle.svelte';
	import { resolve } from '$app/paths';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { Customer } from '#lib/api/types.ts';
	import CustomerEditDialog from '#lib/components/shop/CustomerEditDialog.svelte';
	import { canWorkShop } from '#lib/state/prefs.svelte.ts';
	import { costs } from '#lib/util/format.ts';
	import { addressLines } from '#lib/util/orders.ts';
	import { onMount } from 'svelte';

	let customers = $state<Customer[] | null>(null);
	let error = $state<string | null>(null);
	let q = $state('');
	/** Archived customers are left out unless asked for. */
	let showArchived = $state(false);
	let adding = $state(false);

	async function load() {
		try {
			customers = await api.customers();
		} catch (e) {
			error = e instanceof ApiError ? e.message : 'Could not load the customers.';
		}
	}
	onMount(load);

	/** A customer added or changed in the pop-up. */
	function saved(c: Customer) {
		const list = customers ?? [];
		customers = list.some((x) => x.id === c.id)
			? list.map((x) => (x.id === c.id ? c : x))
			: [...list, c].sort((a, b) => a.name.localeCompare(b.name));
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
		<button type="button" class="btn-primary" onclick={() => (adding = true)}>
			+ New customer
		</button>
	{/if}
</header>

{#if error}<div class="mb-3"><Notice kind="error">{error}</Notice></div>{/if}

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
				<a
					href={resolve('/shop/customers/[id]', { id: c.id })}
					class="card flex h-full w-full flex-col gap-3 text-left transition hover:ring-accent-300 hover:shadow-md motion-safe:hover:-translate-y-0.5 dark:hover:ring-accent-800"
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
				</a>
			</li>
		{:else}
			<li class="card col-span-full py-6 text-center text-sm text-slate-500 dark:text-slate-400">
				No customer matches that.
			</li>
		{/each}
	</ul>
{/if}

{#if write}
	<CustomerEditDialog bind:open={adding} onsaved={saved} />
{/if}
