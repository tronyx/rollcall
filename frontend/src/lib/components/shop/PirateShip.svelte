<script lang="ts">
	// The orders as a file to upload at Pirate Ship: what each is sent in
	// and weighs, saved with the orders as the file is made.
	import { api, ApiError } from '#lib/api/client.ts';
	import type { Order, Package, Product } from '#lib/api/types.ts';
	import { orderName } from '#lib/util/orders.ts';
	import { packedWeight, sizeText } from '#lib/util/parcels.ts';
	import { untrack } from 'svelte';

	let { orders }: { orders: Order[] } = $props();

	let packages = $state<Package[] | null>(null);
	let products = $state<Product[]>([]);
	let packed = $state<Record<string, string>>(
		untrack(() => Object.fromEntries(orders.map((o) => [o.id, o.package_id ?? ''])))
	);
	/** Weights typed here or saved before; the others are worked out. */
	let typed = $state<Record<string, number | null>>(
		untrack(() =>
			Object.fromEntries(orders.filter((o) => o.weight_oz).map((o) => [o.id, o.weight_oz]))
		)
	);
	let busy = $state(false);
	let error = $state<string | null>(null);
	let done = $state(false);

	const sendable = $derived(orders.filter((o) => o.customer_details?.address));
	const homeless = $derived(orders.filter((o) => !o.customer_details?.address));
	const abroad = $derived(
		sendable.filter((o) => {
			const code = o.customer_details?.address?.country_code;
			return code && code !== 'US';
		})
	);

	const weightOf = (o: Order) =>
		o.id in typed
			? typed[o.id]
			: packedWeight(
					o,
					products,
					packages?.find((p) => p.id === packed[o.id])
				);

	async function load(e: Event & { currentTarget: HTMLDetailsElement }) {
		if (!e.currentTarget.open || packages) return;
		error = null;
		try {
			[packages, products] = await Promise.all([api.packages(), api.products()]);
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not load your package sizes.';
			packages = [];
		}
	}

	function packAll(id: string) {
		for (const o of sendable) packed[o.id] = id;
	}

	async function download() {
		busy = true;
		error = null;
		done = false;
		try {
			await api.setParcels(
				sendable.map((o) => ({
					order_id: o.id,
					package_id: packed[o.id] || null,
					weight_oz: weightOf(o) || null
				}))
			);
			const a = document.createElement('a');
			a.href = api.pirateShipUrl(sendable.map((o) => o.id));
			a.download = '';
			a.click();
			done = true;
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not make the file.';
		} finally {
			busy = false;
		}
	}

	const names = (list: Order[]) => list.map(orderName).join(', ');
</script>

{#snippet sizes()}
	<option value="">No package</option>
	{#each packages ?? [] as p (p.id)}
		<option value={p.id}>{p.name} ({sizeText(p)})</option>
	{/each}
{/snippet}

<details class="card mb-4 p-4" ontoggle={load}>
	<summary class="cursor-pointer font-semibold">Buy labels at Pirate Ship</summary>
	<p class="mt-2 text-sm text-slate-600 dark:text-slate-300">
		Download these orders as a file, upload it at Pirate Ship, and buy the labels there. Then type
		the tracking numbers below. Pirate Ship asks you once which column is which.
	</p>
	{#if packages}
		{#if !packages.length && !error}
			<p class="mt-2 text-sm text-slate-600 dark:text-slate-300">
				Add your boxes and mailers under Settings › Shop › Package sizes to have their sizes in the
				file.
			</p>
		{:else if sendable.length > 1}
			<label class="mt-3 block text-sm">
				<span class="field-label">Package, for all</span>
				<select
					class="field mt-1 w-full sm:w-72"
					value=""
					onchange={(e) => packAll(e.currentTarget.value)}
				>
					{@render sizes()}
				</select>
			</label>
		{/if}
		<ul class="mt-3 divide-y divide-slate-200 dark:divide-line-soft">
			{#each sendable as o (o.id)}
				<li class="flex flex-wrap items-end gap-3 py-2 text-sm">
					<p class="min-w-0 flex-1 basis-40 self-center font-semibold">
						{orderName(o)}{o.customer_name ? ` · ${o.customer_name}` : ''}
					</p>
					<label class="basis-56">
						<span class="field-label">Package for {orderName(o)}</span>
						<select class="field mt-1 w-full" bind:value={packed[o.id]}>{@render sizes()}</select>
					</label>
					<label class="basis-32">
						<span class="field-label">Weight for {orderName(o)} (oz)</span>
						<input
							type="number"
							min="0.01"
							max="16000"
							step="0.01"
							class="field mt-1 w-full"
							bind:value={() => weightOf(o), (v) => (typed[o.id] = v ?? null)}
						/>
					</label>
				</li>
			{/each}
		</ul>
		{#if sendable.some((o) => !weightOf(o))}
			<p class="mt-2 text-sm text-slate-600 dark:text-slate-300">
				A weight left empty can be typed at Pirate Ship. It fills in by itself when every item is a
				product with a weight.
			</p>
		{/if}
		{#if homeless.length}
			<p class="mt-2 text-sm text-amber-700 dark:text-amber-400">
				Left out, with no address: {names(homeless)}.
			</p>
		{/if}
		{#if abroad.length}
			<p class="mt-2 text-sm text-amber-700 dark:text-amber-400">
				Going abroad, so Pirate Ship needs customs details the file doesn't have: {names(abroad)}.
			</p>
		{/if}
		<button
			type="button"
			class="btn-primary mt-3"
			disabled={busy || !sendable.length}
			onclick={download}
		>
			Download the file ({sendable.length})
		</button>
	{/if}
	{#if done}
		<p class="mt-2 text-sm text-emerald-700 dark:text-emerald-400" role="status">
			The packages and weights are saved, and the file is downloading.
		</p>
	{/if}
	{#if error}<p class="mt-2 text-sm text-red-700 dark:text-red-400" role="alert">{error}</p>{/if}
</details>
