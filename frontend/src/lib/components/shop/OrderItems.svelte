<script lang="ts" module>
	import type { Filament } from '#lib/api/types.ts';

	/** How a filament is named in an item's list. */
	export function filamentLabel(f: Filament): string {
		return `${f.brand_name} ${f.material_code} ${f.color_name}`;
	}
</script>

<script lang="ts">
	// An order's items, as the form edits them: what, how many, the price,
	// and the filament and model each is printed from. Under a saved item is
	// what's printed of it, which saves by itself.
	import { api, ApiError } from '#lib/api/client.ts';
	import type {
		LibraryModel,
		NewOrder,
		Order,
		OrderLine,
		Print,
		PrintSuggestion,
		Product
	} from '#lib/api/types.ts';
	import Help from '#lib/components/Help.svelte';
	import Notice from '#lib/components/Notice.svelte';
	import { money } from '#lib/util/format.ts';
	import { slicedPlates } from '#lib/util/orders.ts';
	import {
		fillItem,
		productBody,
		productChoices,
		productFromItem,
		productPrice,
		quantityChanged
	} from '#lib/util/products.ts';
	import OrderItemPrinted, { type StockChange } from './OrderItemPrinted.svelte';
	import PrintSuggestionNote from './PrintSuggestionNote.svelte';
	import ProductPicker from './ProductPicker.svelte';

	let {
		draft = $bindable(),
		order,
		filaments,
		models,
		products = [],
		onproduct,
		past,
		busy,
		write,
		prints,
		suggestions = [],
		onprinted,
		onstock,
		onlink,
		onunlink,
		onsuggested = () => {},
		taxOn = false
	}: {
		/** The order's form. */
		draft: NewOrder;
		/** The order as saved; null while a new one is being made. */
		order: Order | null;
		filaments: Filament[];
		models: LibraryModel[];
		/** What the shop sells, for an item to be sold from. */
		products?: Product[];
		/** An item was saved as this new product. */
		onproduct: (p: Product) => void;
		/** Items sold before, offered while typing an item's name. */
		past: { description: string; unit_price: number }[];
		busy: boolean;
		write: boolean;
		/** Your recent prints, to count toward an item. */
		prints: Print[];
		/** Finished prints that look made for this order. */
		suggestions?: PrintSuggestion[];
		/** How many of a saved item are printed now, by hand. */
		onprinted: (item: OrderLine, printed: number) => void;
		onstock: (itemId: string, what: StockChange) => void;
		/** Counts a print toward an item; true when it went through. */
		onlink: (itemId: string, printId: string, pieces: number) => Promise<boolean>;
		onunlink: (itemId: string, printId: string) => void;
		/** After a suggestion is counted, marked or undone. */
		onsuggested?: () => void;
		/** Tax is worked out: each item can be left out of it. */
		taxOn?: boolean;
	} = $props();

	const uid = $props.id();

	/** A name picked from earlier items brings its last price, if none is set yet. */
	function pickedPast(i: number) {
		const item = draft.items?.[i];
		if (!item || Number(item.unit_price) > 0) return;
		const hit = past.find((p) => p.description === item.description.trim());
		if (hit) item.unit_price = hit.unit_price;
	}

	// Archived products only for the items that have one already.
	const choices = $derived(
		productChoices(
			products,
			new Set((draft.items ?? []).map((i) => i.product_option_id).filter((x) => x != null))
		)
	);
	const choiceOf = (id: string | null | undefined) => choices.find((c) => c.id === id);

	function pickProduct(i: number, id: string | null) {
		const item = draft.items?.[i];
		if (!item) return;
		const to = choiceOf(id);
		if (to) fillItem(item, to, choiceOf(item.product_option_id), draft.currency);
		// The item stays as it is, no longer the product's.
		else {
			item.product_option_id = null;
			item.remember_product = undefined;
		}
	}

	// The item being saved as a product, and why one was refused.
	let making = $state<number | null>(null);
	let refused = $state<{ at: number; why: string } | null>(null);

	/** Makes a product of an item, and sells the item from it. */
	async function saveAsProduct(i: number) {
		const item = draft.items?.[i];
		if (!item) return;
		making = i;
		refused = null;
		try {
			const made = await api.createProduct(productBody(productFromItem(item, draft.currency)));
			onproduct(made);
			item.product_option_id = made.options[0].id;
		} catch (e) {
			refused = {
				at: i,
				why: e instanceof ApiError ? e.message : 'Could not save the product.'
			};
		} finally {
			making = null;
		}
	}

	function addItem() {
		draft.items?.push({ id: null, description: '', quantity: 1, plates: 1, unit_price: 0 });
	}
	function removeItem(i: number) {
		draft.items?.splice(i, 1);
	}
	async function pickModel(i: number, modelId: string) {
		const item = draft.items?.[i];
		if (!item) return;
		item.model_id = modelId || null;
		const m = models.find((x) => x.id === modelId);
		if (m && !item.description.trim()) item.description = m.name;
		if (!m) return;
		// A model sliced into several plates brings how many.
		try {
			const plates = slicedPlates((await api.model(m.id)).files);
			if (plates && item.model_id === m.id) item.plates = plates;
		} catch {
			// Without its files, the plates stay as they are.
		}
	}
</script>

<fieldset class="card" disabled={!write}>
	<legend class="sr-only">Items</legend>
	<h2 class="mb-2 font-semibold">Items</h2>
	{#if order && suggestions.length}
		<div class="mb-4 space-y-2" role="group" aria-label="Prints to count">
			{#each suggestions as s (s.print_id)}
				<PrintSuggestionNote suggestion={s} {write} showPrint onchange={onsuggested} />
			{/each}
		</div>
	{/if}
	<datalist id="past-items">
		{#each past as p (p.description)}
			<option value={p.description}>
				{money(p.unit_price, draft.currency || 'USD')} each
			</option>
		{/each}
	</datalist>
	<ul class="space-y-3">
		{#each draft.items ?? [] as item, i (i)}
			{@const saved = order?.items.find((x) => x.id === item.id)}
			{@const choice = choiceOf(item.product_option_id)}
			{@const usual = productPrice(item, choice, draft.currency)}
			<li class="rounded-lg p-3 ring-1 ring-slate-200 dark:ring-line-strong">
				{#if choices.length}
					<div class="mb-2">
						<span class="flex items-center gap-1">
							<span class="field-label">Product</span>
							<Help id="order.product" label="Product" />
						</span>
						<ProductPicker
							{choices}
							value={item.product_option_id}
							onpick={(id) => pickProduct(i, id)}
							disabled={!write}
							class="mt-1 w-full"
						/>
						{#if saved?.from_listing && item.product_option_id}
							{@const kept = saved.remembered_option_id === item.product_option_id}
							<span class="mt-1.5 flex items-center gap-1">
								<label class="flex items-center gap-2 text-sm">
									<input
										type="checkbox"
										class="size-4 shrink-0 rounded accent-accent-600"
										checked={item.remember_product ?? kept}
										onchange={(e) => {
											// As it was, there's nothing to save.
											const on = e.currentTarget.checked;
											item.remember_product = on === kept ? undefined : on;
										}}
									/>
									Use it for this Etsy listing's next orders
								</label>
								<Help id="order.remember" label="Use it for this Etsy listing's next orders" />
							</span>
						{/if}
					</div>
				{/if}
				<div class="grid gap-2 sm:grid-cols-[minmax(0,1fr)_5rem_7rem_auto] sm:items-end">
					<label class="block">
						<span class="field-label">What</span>
						<input
							bind:value={item.description}
							onchange={() => pickedPast(i)}
							list="past-items"
							required
							placeholder="Articulated dragon"
							class="field mt-1 w-full"
						/>
					</label>
					<label class="block">
						<span class="field-label">How many</span>
						<input
							type="number"
							min="1"
							step="1"
							bind:value={
								() => item.quantity, (n) => quantityChanged(item, n ?? null, choice, draft.currency)
							}
							class="field mt-1 w-full"
						/>
					</label>
					<label class="block">
						<span class="field-label">Price each</span>
						<input
							type="number"
							min="0"
							step="0.01"
							bind:value={item.unit_price}
							class="field mt-1 w-full"
						/>
					</label>
					<button
						type="button"
						class="rounded-lg px-3 py-2 text-sm font-medium text-slate-600 hover:bg-slate-100 dark:text-slate-300 dark:hover:bg-slate-800"
						aria-label="Remove {item.description || 'this item'}"
						onclick={() => removeItem(i)}
					>
						Remove
					</button>
				</div>
				<!-- Agreed prices of orders past Quote aren't questioned. -->
				{#if write && usual !== null && usual !== Number(item.unit_price) && (!saved || order?.status === 'quote')}
					<p class="mt-1 text-xs text-slate-600 dark:text-slate-400">
						The product's price is {money(usual, draft.currency || 'USD')} each.
						<button type="button" class="link-action" onclick={() => (item.unit_price = usual)}>
							Use it
						</button>
					</p>
				{/if}
				<div class="mt-2 grid gap-2 sm:grid-cols-[minmax(0,1fr)_minmax(0,1fr)_5rem] sm:items-end">
					<label class="block">
						<span class="field-label">Filament</span>
						<select bind:value={item.filament_id} class="field mt-1 w-full">
							<option value={null}>Not chosen</option>
							{#each filaments as f (f.id)}
								<option value={f.id}>{filamentLabel(f)}</option>
							{/each}
						</select>
					</label>
					{#if models.length}
						<label class="block">
							<span class="field-label">Model</span>
							<select
								value={item.model_id ?? ''}
								onchange={(e) => pickModel(i, e.currentTarget.value)}
								class="field mt-1 w-full"
							>
								<option value="">None</option>
								{#each models as m (m.id)}<option value={m.id}>{m.name}</option>{/each}
							</select>
						</label>
					{/if}
					<div class="block">
						<span class="flex items-center gap-1">
							<label for="{uid}-order-plates-{i}" class="field-label">
								Plates<span class="sr-only"> per piece</span>
							</label>
							<Help id="order.plates" label="Plates per piece" />
						</span>
						<input
							id="{uid}-order-plates-{i}"
							type="number"
							min="1"
							max="100"
							step="1"
							bind:value={item.plates}
							class="field mt-1 w-full"
						/>
					</div>
				</div>
				<div class="mt-2 flex flex-wrap items-end gap-x-4 gap-y-2">
					<div class="w-full sm:w-48">
						<span class="flex items-center gap-1">
							<label for="{uid}-order-sku-{i}" class="field-label">SKU</label>
							<Help id="order.sku" label="SKU" />
						</span>
						<input
							id="{uid}-order-sku-{i}"
							bind:value={item.sku}
							maxlength="100"
							autocomplete="off"
							spellcheck="false"
							placeholder="DRG-BLUE"
							class="field mt-1 w-full"
						/>
					</div>
					{#if taxOn}
						<label class="flex w-fit items-center gap-2 pb-2.5 text-sm">
							<input
								type="checkbox"
								class="size-4 rounded accent-accent-600"
								checked={item.taxable !== false}
								onchange={(e) => (item.taxable = e.currentTarget.checked)}
							/>
							<span class="font-medium">Taxed</span>
						</label>
					{/if}
					{#if write && !item.product_option_id && item.description.trim()}
						<button
							type="button"
							class="link-action pb-2.5 text-sm sm:ml-auto"
							disabled={making !== null}
							onclick={() => saveAsProduct(i)}
						>
							Save as product
						</button>
					{/if}
				</div>
				{#if refused?.at === i}
					<div class="mt-2"><Notice kind="error">{refused.why}</Notice></div>
				{/if}
				{#if saved}
					{#key saved.id}
						<OrderItemPrinted
							item={saved}
							{prints}
							{busy}
							{write}
							{onprinted}
							{onlink}
							{onunlink}
							takes={['confirmed', 'printing', 'assembling'].includes(order?.status ?? '')}
							{onstock}
						/>
					{/key}
				{/if}
			</li>
		{/each}
	</ul>
	<button type="button" class="btn-add mt-3" onclick={addItem}>+ Add item</button>
</fieldset>
