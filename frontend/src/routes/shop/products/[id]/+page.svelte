<script lang="ts">
	// One product, or a new one: what it's called, the model it's printed
	// from and how, and its options.
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import { page } from '$app/state';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { Filament, LibraryModel, Product } from '#lib/api/types.ts';
	import ConfirmInline from '#lib/components/ConfirmInline.svelte';
	import Help from '#lib/components/Help.svelte';
	import NotFound from '#lib/components/NotFound.svelte';
	import Notice from '#lib/components/Notice.svelte';
	import PageTitle from '#lib/components/PageTitle.svelte';
	import { filamentLabel } from '#lib/components/shop/OrderItems.svelte';
	import ProductOptions from '#lib/components/shop/ProductOptions.svelte';
	import { canWorkShop } from '#lib/state/prefs.svelte.ts';
	import { unsaved } from '#lib/state/unsaved.svelte.ts';
	import { slicedPlates } from '#lib/util/orders.ts';
	import {
		blankProduct,
		productBody,
		productFromSearch,
		productProblem,
		toProductDraft,
		type ProductDraft
	} from '#lib/util/products.ts';
	import { onMount } from 'svelte';

	const uid = $props.id();
	const id = $derived(page.params.id ?? 'new');
	const isNew = $derived(id === 'new');

	let product = $state<Product | null>(null);
	let draft = $state<ProductDraft | null>(null);
	let filaments = $state<Filament[]>([]);
	let models = $state<LibraryModel[]>([]);
	let missing = $state(false);
	let loadError = $state<string | null>(null);
	let error = $state<string | null>(null);
	// Refused because it changed after the page opened: Reload shows it now.
	let stale = $state(false);
	let busy = $state(false);
	let saved = $state(false);
	let deleting = $state(false);
	/** The form as it was last loaded or saved, to tell whether it's changed. */
	let clean = $state('');
	// Set while the page moves on by itself, so leaving doesn't ask.
	let leaving = false;

	const key = (d: ProductDraft) => JSON.stringify(productBody(d));

	function show(p: Product) {
		product = p;
		draft = toProductDraft(p);
		clean = key(draft);
	}

	async function load() {
		loadError = null;
		error = null;
		stale = false;
		missing = false;
		try {
			const [f, m] = await Promise.all([
				api.filaments(),
				api.models().catch(() => [] as LibraryModel[])
			]);
			filaments = [...f].sort((a, b) => filamentLabel(a).localeCompare(filamentLabel(b)));
			models = m;
			if (isNew) {
				product = null;
				const { default_currency } = await api.settings();
				clean = key(blankProduct(default_currency));
				// The price calculator fills in what it worked out.
				draft = productFromSearch(location.search, default_currency);
				if (!models.some((x) => x.id === draft?.model_id)) draft.model_id = null;
			} else show(await api.product(id));
		} catch (e) {
			if (e instanceof ApiError && e.status === 404) missing = true;
			else loadError = e instanceof ApiError ? e.message : 'Could not load the product.';
		}
	}
	onMount(load);

	const write = $derived(canWorkShop());
	const dirty = $derived(!!draft && key(draft) !== clean);
	unsaved(() => !leaving && dirty && write, 'this product');

	/** A model sliced into several plates brings how many, and its name. */
	async function pickModel(modelId: string) {
		if (!draft) return;
		draft.model_id = modelId || null;
		const m = models.find((x) => x.id === modelId);
		if (!m) return;
		if (!draft.name.trim()) draft.name = m.name;
		try {
			const plates = slicedPlates((await api.model(m.id)).files);
			if (plates && draft.model_id === m.id) {
				draft.plates = plates;
				platesChanged();
			}
		} catch {
			// Without its files, the plates stay as they are.
		}
	}
	/** A piece printed on several plates can't be one of several on a plate. */
	function platesChanged() {
		if (draft && Number(draft.plates) > 1) draft.pieces_per_plate = 1;
	}

	async function save(e: SubmitEvent) {
		e.preventDefault();
		if (!draft) return;
		stale = false;
		saved = false;
		error = productProblem(draft);
		if (error) return;
		busy = true;
		const body = productBody(draft);
		try {
			if (isNew) {
				const made = await api.createProduct(body);
				leaving = true;
				await goto(resolve('/shop/products/[id]', { id: made.id }), { replaceState: true });
				show(made);
			} else {
				show(await api.updateProduct(id, body));
			}
			saved = true;
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not save the product.';
			// A SKU that's taken is refused in the same way: only a newer
			// version is worth loading again.
			if (!isNew && err instanceof ApiError && err.status === 409) {
				const now = await api.product(id).catch(() => null);
				stale = !!now && now.version !== body.version;
			}
		} finally {
			leaving = false;
			busy = false;
		}
	}

	async function archive(on: boolean) {
		busy = true;
		error = null;
		try {
			show(await (on ? api.archiveProduct(id) : api.unarchiveProduct(id)));
			saved = false;
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not change the product.';
		} finally {
			busy = false;
		}
	}

	/** Leaves what's typed in the form as it is. */
	async function setStock(optionId: string, pieces: number) {
		busy = true;
		error = null;
		try {
			product = await api.setOptionStock(id, optionId, pieces);
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not set the stock.';
		} finally {
			busy = false;
		}
	}

	async function remove() {
		busy = true;
		error = null;
		try {
			await api.deleteProduct(id);
			leaving = true;
			await goto(resolve('/shop/products'));
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not delete the product.';
			deleting = false;
		} finally {
			leaving = false;
			busy = false;
		}
	}
</script>

<svelte:head>
	<title>{product ? product.name : 'New product'} · Rollcall</title>
</svelte:head>

<p class="mb-2 text-sm">
	<a href={resolve('/shop/products')} class="link-action tap-pad inline-block">← Products</a>
</p>

{#if missing}
	<NotFound title="This product isn't here" href={resolve('/shop/products')} back="All products">
		It may have been deleted, or the link may be old.
	</NotFound>
{:else if loadError}
	<Notice kind="error">
		<p>{loadError}</p>
		<button type="button" class="link-action mt-1" onclick={load}>Try again</button>
	</Notice>
{:else if !draft}
	<p class="py-12 text-center text-slate-500 dark:text-slate-400">Loading…</p>
{:else}
	<header class="mb-4">
		<PageTitle
			eyebrow={product?.archived_at ? 'Archived product' : 'Product'}
			title={product ? product.name : 'New product'}
		/>
	</header>
	{#if error}
		<div class="mb-3">
			<Notice kind="error">
				{error}
				{#if stale}
					<button type="button" class="link-action ml-1" onclick={load}>Reload</button>
				{/if}
			</Notice>
		</div>
	{/if}
	<form class="max-w-4xl space-y-4" onsubmit={save}>
		<fieldset class="card" disabled={!write}>
			<legend class="sr-only">Product</legend>
			<div class="grid gap-3 sm:grid-cols-2">
				<label class="block">
					<span class="field-label">Name</span>
					<input
						bind:value={draft.name}
						required
						maxlength="200"
						placeholder="Articulated dragon"
						class="field mt-1 w-full"
					/>
				</label>
				<label class="block">
					<span class="field-label">Model</span>
					<select
						value={draft.model_id ?? ''}
						onchange={(e) => pickModel(e.currentTarget.value)}
						class="field mt-1 w-full"
					>
						<option value="">None</option>
						{#each models as m (m.id)}<option value={m.id}>{m.name}</option>{/each}
					</select>
				</label>
			</div>
			<div class="mt-3 grid grid-cols-2 gap-3 sm:grid-cols-3">
				<div>
					<span class="flex items-center gap-1">
						<label for="{uid}-plates" class="field-label">Plates per piece</label>
						<Help id="order.plates" label="Plates per piece" />
					</span>
					<input
						id="{uid}-plates"
						type="number"
						min="1"
						max="100"
						step="1"
						required
						bind:value={draft.plates}
						onchange={platesChanged}
						class="field mt-1 w-full"
					/>
				</div>
				<div>
					<span class="flex items-center gap-1">
						<label for="{uid}-pieces" class="field-label">Pieces per plate</label>
						<Help id="product.pieces" label="Pieces per plate" />
					</span>
					<input
						id="{uid}-pieces"
						type="number"
						min="1"
						max="1000"
						step="1"
						required
						disabled={Number(draft.plates) > 1}
						bind:value={draft.pieces_per_plate}
						class="field mt-1 w-full"
					/>
				</div>
				<label class="block">
					<span class="field-label">Currency</span>
					<input
						bind:value={draft.currency}
						required
						minlength="3"
						maxlength="3"
						class="field mt-1 w-full uppercase"
					/>
				</label>
			</div>
			<div class="mt-3 grid grid-cols-2 gap-3 sm:grid-cols-3">
				<label class="block">
					<span class="field-label">Packaging per piece</span>
					<input
						type="number"
						min="0"
						step="0.01"
						bind:value={draft.packaging}
						placeholder="0.00"
						class="field mt-1 w-full"
					/>
				</label>
				<label class="block">
					<span class="field-label">Your minutes per piece</span>
					<input
						type="number"
						min="0"
						max="15000"
						step="0.01"
						bind:value={draft.labor_minutes}
						placeholder="0"
						class="field mt-1 w-full"
					/>
				</label>
				<label class="block">
					<span class="field-label">Weight per piece (oz)</span>
					<input
						type="number"
						min="0.01"
						max="16000"
						step="0.01"
						bind:value={draft.weight_oz}
						class="field mt-1 w-full"
					/>
				</label>
			</div>
			<p class="mt-1 text-xs text-slate-500 dark:text-slate-400">
				What packing one costs you, and your time for it. New orders start their costs from these.
				The weight fills in what an order weighs for Pirate Ship.
			</p>
			<label class="mt-3 block">
				<span class="field-label">Notes (only you see them)</span>
				<textarea
					bind:value={draft.notes}
					rows="2"
					maxlength="5000"
					placeholder="How to finish or pack it"
					class="field mt-1 w-full"></textarea>
			</label>
		</fieldset>

		<ProductOptions
			bind:options={draft.options}
			currency={draft.currency}
			{filaments}
			{write}
			saved={product?.options}
			{busy}
			onstock={setStock}
		/>

		{#if write}
			<div
				class="flex flex-wrap items-center gap-3 {dirty && !isNew
					? 'sticky bottom-0 z-10 -mx-2 rounded-t-xl border-t border-slate-200 bg-white/95 px-2 py-2 shadow-lg backdrop-blur-sm dark:border-line-strong dark:bg-slate-900/95'
					: ''}"
			>
				<button type="submit" class="btn-primary" disabled={busy}>
					{isNew ? 'Add product' : 'Save changes'}
				</button>
				{#if dirty && !isNew}
					<span class="text-sm font-medium text-amber-800 dark:text-amber-300" role="status">
						Unsaved changes
					</span>
				{:else if saved}
					<span class="text-sm text-emerald-700 dark:text-emerald-400" role="status">Saved.</span>
				{/if}
				{#if product && !dirty}
					<span class="mr-auto text-sm text-slate-600 dark:text-slate-300">
						{#if product.order_count}
							In {product.order_count === 1 ? '1 order' : `${product.order_count} orders`}
						{/if}
					</span>
					<button
						type="button"
						class="link-action text-sm"
						disabled={busy}
						onclick={() => archive(!product?.archived_at)}
					>
						{product.archived_at ? 'Unarchive' : 'Archive'}
					</button>
					{#if product.order_count}
						<!-- Sold: only archived, so its orders keep it. -->
					{:else if deleting}
						<ConfirmInline
							message="Delete {product.name}?"
							{busy}
							onconfirm={remove}
							oncancel={() => (deleting = false)}
						/>
					{:else}
						<button
							type="button"
							class="text-sm font-medium text-red-700 hover:underline dark:text-red-400"
							onclick={() => (deleting = true)}
						>
							Delete
						</button>
					{/if}
				{/if}
			</div>
		{/if}
	</form>
{/if}
