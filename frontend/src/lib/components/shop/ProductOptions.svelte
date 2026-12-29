<script lang="ts">
	// A product's options, such as its colors, as the form edits them: each
	// with its own SKU, filament, price and quantity prices.
	import type { Filament, ProductOption } from '#lib/api/types.ts';
	import Help from '#lib/components/Help.svelte';
	import { blankOption, type OptionDraft } from '#lib/util/products.ts';
	import { filamentLabel } from './OrderItems.svelte';

	let {
		options = $bindable(),
		currency,
		filaments,
		write,
		saved = [],
		busy = false,
		onstock
	}: {
		options: OptionDraft[];
		currency: string;
		filaments: Filament[];
		write: boolean;
		/** The options as saved, for their stock. */
		saved?: ProductOption[];
		busy?: boolean;
		/** Sets an option's stock, which saves by itself. */
		onstock?: (optionId: string, pieces: number) => void;
	} = $props();
	const stockOf = (o: OptionDraft) => saved.find((s) => s.id === o.id)?.stock;

	const uid = $props.id();
	const quiet =
		'rounded-lg px-3 py-2 text-sm font-medium text-slate-600 hover:bg-slate-100 dark:text-slate-300 dark:hover:bg-slate-800';

	/** Another option starts at the last one's price. */
	function add() {
		options.push(blankOption(options.at(-1)?.price ?? null));
	}
	function addPrice(o: OptionDraft) {
		const last = o.quantity_prices.at(-1)?.from;
		o.quantity_prices.push({ from: last ? last * 2 : 10, price: null });
	}
	function useForAll(from: OptionDraft) {
		for (const o of options)
			if (o !== from) o.quantity_prices = from.quantity_prices.map((b) => ({ ...b }));
	}
</script>

<fieldset class="card" disabled={!write}>
	<legend class="sr-only">Options</legend>
	<div class="mb-2 flex items-center gap-1">
		<h2 class="font-semibold">Options</h2>
		<Help id="product.options" label="Options" />
	</div>
	<ul class="space-y-3">
		{#each options as o, i (o)}
			<li>
				<div
					role="group"
					aria-label="Option {i + 1}"
					class="rounded-lg p-3 ring-1 ring-slate-200 dark:ring-line-strong"
				>
					<div
						class="grid gap-2 sm:grid-cols-2 sm:items-end lg:grid-cols-[minmax(0,1fr)_minmax(0,1fr)_minmax(0,1.4fr)_7rem]"
					>
						<label class="block">
							<span class="field-label">Option</span>
							<input
								bind:value={o.name}
								maxlength="100"
								required={options.length > 1}
								placeholder="Blue"
								class="field mt-1 w-full"
							/>
						</label>
						<label class="block">
							<span class="field-label">SKU</span>
							<input
								bind:value={o.sku}
								maxlength="100"
								autocomplete="off"
								spellcheck="false"
								placeholder="DRG-BLUE"
								class="field mt-1 w-full"
							/>
						</label>
						<label class="block">
							<span class="field-label">Filament</span>
							<select bind:value={o.filament_id} class="field mt-1 w-full">
								<option value={null}>Not chosen</option>
								{#each filaments as f (f.id)}
									<option value={f.id}>{filamentLabel(f)}</option>
								{/each}
							</select>
						</label>
						<label class="block">
							<span class="field-label">Price</span>
							<input
								type="number"
								min="0"
								step="0.01"
								required
								bind:value={o.price}
								class="field mt-1 w-full"
							/>
						</label>
					</div>
					{#if o.quantity_prices.length}
						<div class="mt-3 flex items-center gap-1">
							<p class="field-label">Quantity prices</p>
							<Help id="product.quantityPrices" label="Quantity prices" />
						</div>
						<ul class="mt-1 space-y-2">
							{#each o.quantity_prices as b, n (b)}
								<li class="flex flex-wrap items-center gap-2 text-sm">
									<label for="{uid}-from-{i}-{n}">From</label>
									<input
										id="{uid}-from-{i}-{n}"
										type="number"
										min="2"
										step="1"
										required
										bind:value={b.from}
										class="field w-16"
									/>
									<span>pieces,</span>
									<input
										id="{uid}-each-{i}-{n}"
										type="number"
										min="0"
										step="0.01"
										required
										bind:value={b.price}
										class="field w-20"
									/>
									<label for="{uid}-each-{i}-{n}">each</label>
									{#if write}
										<button
											type="button"
											class={quiet}
											aria-label="Remove the price from {b.from ?? 0} pieces"
											onclick={() => o.quantity_prices.splice(n, 1)}
										>
											Remove
										</button>
									{/if}
								</li>
							{/each}
						</ul>
					{/if}
					{#if stockOf(o) !== undefined}
						<!-- Saved by itself, so it's kept out of the form. -->
						<div class="mt-3 flex items-center gap-2 text-sm">
							<label for="{uid}-stock-{i}" class="field-label">In stock</label>
							<Help id="product.stock" label="In stock" />
							<input
								id="{uid}-stock-{i}"
								type="number"
								form=""
								min="0"
								max="100000"
								step="1"
								value={stockOf(o)}
								disabled={busy}
								class="field w-24 py-1"
								onchange={(e) =>
									o.id &&
									onstock?.(o.id, Math.max(0, Math.round(Number(e.currentTarget.value) || 0)))}
							/>
						</div>
					{/if}
					{#if write}
						<div class="mt-2 flex flex-wrap items-center gap-x-4 gap-y-1">
							<button type="button" class="link-action text-sm" onclick={() => addPrice(o)}>
								+ Quantity price
							</button>
							{#if o.quantity_prices.length && options.length > 1}
								<button type="button" class="link-action text-sm" onclick={() => useForAll(o)}>
									Use for every option
								</button>
							{/if}
							{#if options.length > 1}
								<button
									type="button"
									class="{quiet} ml-auto"
									aria-label="Remove {o.name || `option ${i + 1}`}"
									onclick={() => options.splice(i, 1)}
								>
									Remove
								</button>
							{/if}
						</div>
					{/if}
				</div>
			</li>
		{/each}
	</ul>
	<p class="mt-2 text-xs text-slate-500 dark:text-slate-400">
		Prices are in {currency.toUpperCase() || 'USD'}, for one piece.
	</p>
	{#if write}
		<button type="button" class="btn-add mt-3" onclick={add}>+ Add option</button>
	{/if}
</fieldset>
