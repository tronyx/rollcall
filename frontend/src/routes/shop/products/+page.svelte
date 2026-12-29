<script lang="ts">
	// What the shop sells, as rows: how each is printed, its options and
	// prices, with a tab and a search kept in the address.
	import ColorSwatch from '#lib/components/ColorSwatch.svelte';
	import ListSkeleton from '#lib/components/ListSkeleton.svelte';
	import Notice from '#lib/components/Notice.svelte';
	import PageTitle from '#lib/components/PageTitle.svelte';
	import { resolve } from '$app/paths';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { Product } from '#lib/api/types.ts';
	import { onLiveChange } from '#lib/state/live.ts';
	import { canWorkShop } from '#lib/state/prefs.svelte.ts';
	import { priceRange, printedAs, productMatches } from '#lib/util/products.ts';
	import { onMount } from 'svelte';

	let products = $state<Product[] | null>(null);
	let error = $state<string | null>(null);
	let archived = $state(false);
	let q = $state('');
	let ready = false;

	async function load() {
		error = null;
		try {
			products = await api.products();
		} catch (e) {
			error = e instanceof ApiError ? e.message : 'Could not load the products.';
		}
	}

	onMount(() => {
		const params = new URLSearchParams(location.search);
		archived = params.get('view') === 'archived';
		q = params.get('q') ?? '';
		ready = true;
		load();
		// Models and filaments bring their names and colors, orders the stock.
		return onLiveChange(['products', 'models', 'filaments', 'orders'], () => load());
	});

	$effect(() => {
		const wanted = { view: archived ? 'archived' : '', q: q.trim() };
		if (!ready) return;
		const url = new URL(location.href);
		for (const [k, v] of Object.entries(wanted)) {
			if (v) url.searchParams.set(k, v);
			else url.searchParams.delete(k);
		}
		if (url.href !== location.href) history.replaceState(history.state, '', url);
	});

	const write = $derived(canWorkShop());
	const tabs = $derived(
		[false, true].map((on) => ({
			on,
			label: on ? 'Archived' : 'Products',
			count: (products ?? []).filter((p) => !!p.archived_at === on).length
		}))
	);
	const shown = $derived(
		(products ?? []).filter((p) => !!p.archived_at === archived && productMatches(p, q.trim()))
	);
	const newHref = resolve('/shop/products/[id]', { id: 'new' });

	/** The most colors shown on a row. */
	const MOST = 8;
	const colors = (p: Product) => [
		...new Set(p.options.map((o) => o.color_hex).filter((c): c is string => !!c))
	];
	/** Its options by name, or the SKU of its only one. */
	function detail(p: Product): string {
		const [first] = p.options;
		const options =
			p.options.length > 1 ? `${p.options.length} options` : [first?.name, first?.sku];
		const stock = p.options.reduce((n, o) => n + o.stock, 0);
		return [
			stock > 0 && `${stock} in stock`,
			options,
			printedAs(p),
			p.model_name !== p.name && p.model_name
		]
			.flat()
			.filter(Boolean)
			.join(' · ');
	}
</script>

<svelte:head><title>Products · Rollcall</title></svelte:head>

<header class="mb-4 flex flex-wrap items-end justify-between gap-3">
	<PageTitle eyebrow="Shop" title="Products" />
	{#if write}<a href={newHref} class="btn-primary">+ New product</a>{/if}
</header>

{#if error}
	<Notice kind="error">
		<p>{error}</p>
		<button type="button" class="link-action mt-1" onclick={load}>Try again</button>
	</Notice>
{:else if !products}
	<ListSkeleton rows label="Loading products…" />
{:else if !products.length}
	<div class="card py-10 text-center">
		<p class="font-semibold">No products yet</p>
		<p class="mx-auto mt-1 max-w-prose text-sm text-slate-600 dark:text-slate-300">
			Keep what you sell in one place: the model it's printed from, and its colors with their SKUs
			and prices.
		</p>
		{#if write}<a href={newHref} class="btn-primary mt-4 inline-block">+ New product</a>{/if}
	</div>
{:else}
	<div class="mb-3 flex flex-wrap items-center gap-2">
		<div class="flex flex-wrap gap-1" role="group" aria-label="Show">
			{#each tabs as t (t.label)}
				<button
					type="button"
					aria-pressed={archived === t.on}
					onclick={() => (archived = t.on)}
					class="pill-tab {archived === t.on ? 'pill-tab-on' : ''}"
				>
					{t.label} <span class="tabular-nums opacity-80">{t.count}</span>
				</button>
			{/each}
		</div>
		<input
			type="search"
			bind:value={q}
			placeholder="Search name, SKU, filament…"
			aria-label="Search products"
			data-shortcut="search"
			class="field min-w-48 flex-1"
		/>
	</div>
	<p class="sr-only" aria-live="polite">
		{shown.length === 1 ? '1 product' : `${shown.length} products`}
	</p>
	{#if shown.length}
		<ul class="card divide-y divide-slate-100 p-0 dark:divide-line-soft">
			{#each shown as p (p.id)}
				{@const all = colors(p)}
				<li>
					<a
						href={resolve('/shop/products/[id]', { id: p.id })}
						class="flex flex-wrap items-center gap-x-3 gap-y-1 px-4 py-3 hover:bg-slate-50 dark:hover:bg-white/5"
					>
						<span class="min-w-0 flex-1">
							<span class="block truncate font-semibold">{p.name}</span>
							<span class="block truncate text-sm text-slate-600 dark:text-slate-300">
								{detail(p)}
							</span>
						</span>
						{#if all.length}
							<span class="hidden items-center gap-1 sm:flex">
								{#each all.slice(0, MOST) as hex (hex)}<ColorSwatch {hex} size="xs" />{/each}
								{#if all.length > MOST}
									<span class="text-xs text-slate-500 dark:text-slate-400">
										+{all.length - MOST}
									</span>
								{/if}
							</span>
						{/if}
						<span class="text-right font-mono font-semibold tabular-nums">{priceRange(p)}</span>
					</a>
				</li>
			{/each}
		</ul>
	{:else}
		<p class="py-8 text-center text-slate-500 dark:text-slate-400">
			{q.trim() ? 'No product matches that.' : archived ? 'Nothing archived.' : 'All archived.'}
		</p>
	{/if}
{/if}
