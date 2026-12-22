<script lang="ts">
	import Notice from '#lib/components/Notice.svelte';
	import { goto } from '$app/navigation';
	import { unsaved } from '#lib/state/unsaved.svelte.ts';
	import { resolve } from '$app/paths';
	import { page } from '$app/state';
	import { api, ApiError } from '#lib/api/client.ts';
	import type {
		Customer,
		Filament,
		LibraryModel,
		NewOrder,
		Order,
		OrderLine,
		OrderStatus,
		PaymentMethod,
		Print
	} from '#lib/api/types.ts';
	import AddressDialog from '#lib/components/AddressDialog.svelte';
	import EmailInvoiceDialog from '#lib/components/EmailInvoiceDialog.svelte';
	import ColorSwatch from '#lib/components/ColorSwatch.svelte';
	import ConfirmInline from '#lib/components/ConfirmInline.svelte';
	import OrderPayments from '#lib/components/OrderPayments.svelte';
	import { canWrite } from '#lib/state/session.svelte.ts';
	import { dateTime, dayOf, grams, money, printedAt } from '#lib/util/format.ts';
	import {
		blankOrder,
		discountTooBig,
		nextStep,
		otherStep,
		orderName,
		pastItems,
		platesDone,
		slicedPlates,
		STATUSES,
		statusOf,
		toDraft,
		totals
	} from '#lib/util/orders.ts';
	import { onMount } from 'svelte';
	import Help from '#lib/components/Help.svelte';
	const uid = $props.id();

	const id = $derived(page.params.id ?? 'new');
	const isNew = $derived(id === 'new');

	let order = $state<Order | null>(null);
	let emailing = $state(false);
	let draft = $state<NewOrder | null>(null);
	let customers = $state<Customer[]>([]);
	let filaments = $state<Filament[]>([]);
	let models = $state<LibraryModel[]>([]);
	let prints = $state<Print[]>([]);
	let methods = $state<PaymentMethod[]>([]);
	/** Items sold before, offered while typing an item's name. */
	let past = $state<{ description: string; unit_price: number }[]>([]);
	let loadError = $state<string | null>(null);
	let error = $state<string | null>(null);
	let busy = $state(false);
	let saved = $state(false);
	let confirmDelete = $state(false);
	// A new order's form as it was first shown, to tell whether it's changed.
	let blank = $state('');
	// Set while the page moves on by itself (after adding or deleting the
	// order), so leaving doesn't ask about unsaved changes.
	let leaving = false;

	async function load() {
		loadError = null;
		try {
			const [c, f, m, settings] = await Promise.all([
				api.customers(),
				api.filaments(),
				api.models().catch(() => [] as LibraryModel[]),
				api.settings()
			]);
			customers = c;
			filaments = [...f].sort((a, b) => filamentLabel(a).localeCompare(filamentLabel(b)));
			models = m;
			if (id === 'new') {
				order = null;
				draft = blankOrder(settings.default_currency);
				const customer = new URLSearchParams(location.search).get('customer');
				const chosen = c.find((x) => x.id === customer);
				if (chosen) {
					draft.customer_id = chosen.id;
					draft.address_id = chosen.addresses[0]?.id ?? null;
				}
				blank = key(draft);
			} else {
				order = await api.order(id);
				draft = toDraft(order);
				prints = await api.prints({ limit: 100 }).catch(() => []);
				methods = await api.paymentMethods().catch(() => []);
			}
		} catch (e) {
			loadError = e instanceof ApiError ? e.message : 'Could not load the order.';
		}
	}
	onMount(() => {
		load();
		// Only suggestions: the page works without them.
		api
			.orders()
			.then((all) => (past = pastItems(all)))
			.catch(() => {});
	});

	/** A name picked from earlier items brings its last price, if none is set yet. */
	function pickedPast(i: number) {
		const item = draft?.items?.[i];
		if (!item || Number(item.unit_price) > 0) return;
		const hit = past.find((p) => p.description === item.description.trim());
		if (hit) item.unit_price = hit.unit_price;
	}

	function filamentLabel(f: Filament): string {
		return `${f.brand_name} ${f.material_code} ${f.color_name}`;
	}

	const sums = $derived(draft ? totals(draft) : { subtotal: 0, total: 0 });
	const overDiscount = $derived(draft ? discountTooBig(draft) : false);
	const step = $derived(order ? nextStep(order) : null);
	const other = $derived(order ? otherStep(order) : null);

	function addItem() {
		draft?.items?.push({ id: null, description: '', quantity: 1, plates: 1, unit_price: 0 });
	}
	function removeItem(i: number) {
		draft?.items?.splice(i, 1);
	}
	async function pickModel(i: number, modelId: string) {
		const item = draft?.items?.[i];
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

	/** The form as it's sent: numbers as numbers, blanks as nothing. */
	function bodyOf(d: NewOrder): NewOrder {
		return {
			...d,
			discount: Number(d.discount) || 0,
			shipping: Number(d.shipping) || 0,
			tax: Number(d.tax) || 0,
			due_date: d.due_date || null,
			items: (d.items ?? []).map((i) => ({
				...i,
				quantity: Math.round(Number(i.quantity) || 0),
				plates: Math.round(Number(i.plates) || 1),
				unit_price: Number(i.unit_price) || 0,
				model_id: i.model_id || null,
				filament_id: i.filament_id || null
			}))
		};
	}
	const key = (d: NewOrder) => JSON.stringify(bodyOf(d));

	// Changes on screen that aren't saved yet. The Printed ticks, payments
	// and status buttons save at once, so only the form counts.
	const dirty = $derived.by(() => {
		if (!draft) return false;
		if (isNew) return key(draft) !== blank;
		return order ? key(draft) !== key(toDraft(order)) : false;
	});

	/** Saves the form; true when it went through. */
	async function saveNow(): Promise<boolean> {
		if (!draft) return false;
		const body = bodyOf(draft);
		if ((body.items ?? []).some((i) => (i.quantity ?? 0) < 1)) {
			error = 'Each item needs a quantity of at least 1. To drop one, press Remove.';
			return false;
		}
		if ((body.items ?? []).some((i) => (i.plates ?? 1) < 1 || (i.plates ?? 1) > 100)) {
			error = 'An item is printed on 1 to 100 plates.';
			return false;
		}
		if (discountTooBig(body)) {
			error = 'The discount is more than the order comes to, with shipping and tax.';
			return false;
		}
		busy = true;
		error = null;
		saved = false;
		try {
			if (isNew) {
				const made = await api.createOrder(body);
				leaving = true;
				await goto(resolve('/shop/orders/[id]', { id: made.id }), { replaceState: true });
				leaving = false;
				await load();
			} else {
				order = await api.updateOrder(id, body);
				draft = toDraft(order);
				saved = true;
			}
			return true;
		} catch (err) {
			leaving = false;
			error = err instanceof ApiError ? err.message : 'Could not save the order.';
			return false;
		} finally {
			busy = false;
		}
	}

	async function save(e: SubmitEvent) {
		e.preventDefault();
		await saveNow();
	}

	// Email and the invoice show the saved order, so changes are saved first.
	async function openEmail() {
		if (dirty && !(await saveNow())) return;
		emailing = true;
	}
	async function openInvoice(e: MouseEvent) {
		if (!dirty || !order) return;
		e.preventDefault();
		if (await saveNow()) await goto(resolve('/shop/orders/[id]/invoice', { id: order.id }));
	}

	unsaved(() => !leaving && dirty && write, 'this order');

	let moveTo = $state<OrderStatus>('confirmed');
	// The status picker starts at the order's own status.
	$effect(() => {
		if (order) moveTo = order.status;
	});
	let note = $state('');
	async function setStatus(status: OrderStatus, withNote = '') {
		if (!order) return;
		busy = true;
		error = null;
		try {
			order = await api.setOrderStatus(order.id, status, withNote);
			if (draft) draft.status = order.status;
			note = '';
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not change the status.';
		} finally {
			busy = false;
		}
	}

	// Mark shipped asks for the carrier and tracking number on the spot.
	let shipping = $state(false);
	let shipCarrier = $state('');
	let shipTracking = $state('');
	function startShipping() {
		shipCarrier = draft?.carrier ?? '';
		shipTracking = draft?.tracking ?? '';
		shipping = true;
	}
	async function ship(e: SubmitEvent) {
		e.preventDefault();
		if (!draft) return;
		draft.carrier = shipCarrier.trim() || null;
		draft.tracking = shipTracking.trim() || null;
		if (dirty && !(await saveNow())) return;
		await setStatus('shipped');
		shipping = false;
	}
	/** Pieces still to print, for a word before it goes out. */
	const unprinted = $derived(order ? Math.max(0, order.pieces - order.printed) : 0);
	/** Every piece is printed but the order isn't marked ready yet. */
	const allPrinted = $derived(
		!!order &&
			order.pieces > 0 &&
			unprinted === 0 &&
			(order.status === 'confirmed' || order.status === 'printing')
	);
	function stepOn(status: OrderStatus) {
		if (status === 'shipped') return startShipping();
		if (
			status === 'completed' &&
			unprinted > 0 &&
			!confirm(
				`${unprinted} of ${order?.pieces} pieces aren't marked printed. Mark it completed anyway?`
			)
		)
			return;
		setStatus(status);
	}

	async function remove() {
		if (!order) return;
		busy = true;
		try {
			await api.deleteOrder(order.id);
			leaving = true;
			await goto(resolve('/shop/orders'));
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not delete the order.';
			busy = false;
		}
	}

	// Where it ships: one of the customer's addresses, the first one when
	// the customer changes.
	const chosen = $derived(customers.find((c) => c.id === draft?.customer_id) ?? null);
	let lastCustomer: string | null | undefined = undefined;
	$effect(() => {
		const c = draft?.customer_id ?? null;
		if (!draft) return;
		if (lastCustomer !== undefined && c !== lastCustomer) {
			draft.address_id = customers.find((x) => x.id === c)?.addresses[0]?.id ?? null;
		}
		lastCustomer = c;
	});
	let addressOpen = $state(false);
	function addressAdded(c: Customer, addressId: string) {
		customers = customers.map((x) => (x.id === c.id ? c : x));
		if (draft) draft.address_id = addressId;
	}

	// A new customer, added from here.
	let addingCustomer = $state(false);
	let newName = $state('');
	let newEmail = $state('');
	async function addCustomer() {
		if (!newName.trim() || !draft) return;
		busy = true;
		error = null;
		try {
			const c = await api.createCustomer({ name: newName, email: newEmail || null });
			customers = [...customers, c].sort((a, b) => a.name.localeCompare(b.name));
			draft.customer_id = c.id;
			addingCustomer = false;
			newName = '';
			newEmail = '';
			// Straight on to where it ships.
			addressOpen = true;
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not add the customer.';
		} finally {
			busy = false;
		}
	}

	// Pieces marked printed by hand: what's asked for, less what counted
	// prints already made.
	async function markPrinted(item: OrderLine, printed: number) {
		if (!order) return;
		const fromPrints = item.printed - item.printed_by_hand;
		const want = Math.min(item.quantity, Math.max(0, Math.round(Number(printed) || 0)));
		busy = true;
		error = null;
		try {
			order = await api.markOrderPrinted(order.id, item.id, Math.max(0, want - fromPrints));
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not mark it printed.';
		} finally {
			busy = false;
		}
	}

	// Prints counted toward an item.
	let linkPrint = $state<Record<string, string>>({});
	let linkPieces = $state<Record<string, number>>({});
	async function link(itemId: string) {
		if (!order || !linkPrint[itemId]) return;
		busy = true;
		error = null;
		try {
			order = await api.linkOrderPrint(
				order.id,
				itemId,
				linkPrint[itemId],
				Math.max(1, Math.round(Number(linkPieces[itemId]) || 1))
			);
			linkPrint[itemId] = '';
			linkPieces[itemId] = 1;
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not link the print.';
		} finally {
			busy = false;
		}
	}
	async function unlink(itemId: string, printId: string) {
		if (!order) return;
		busy = true;
		try {
			order = await api.unlinkOrderPrint(order.id, itemId, printId);
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not unlink the print.';
		} finally {
			busy = false;
		}
	}
	// Prints a slice still waits on can't be counted yet; newest first.
	const linkable = $derived(prints.filter((p) => !p.awaiting_print));

	const hint = 'text-xs text-slate-500 dark:text-slate-400';
	const write = $derived(canWrite());
</script>

<svelte:head>
	<title>{order ? `Order ${orderName(order)}` : 'New order'} · Rollcall</title>
</svelte:head>

<p class="mb-2 text-sm">
	<a href={resolve('/shop/orders')} class="link-action tap-pad inline-block">← Orders</a>
</p>

{#if loadError}
	<Notice kind="error">{loadError}</Notice>
{:else if !draft}
	<p class="py-12 text-center text-slate-500 dark:text-slate-400">Loading…</p>
{:else}
	<header class="mb-4 flex flex-wrap items-end justify-between gap-3">
		<div>
			<p class="eyebrow">Order</p>
			<div class="flex flex-wrap items-center gap-3">
				<h1 class="text-2xl font-extrabold tracking-tight sm:text-3xl">
					{order ? `Order ${orderName(order)}` : 'New order'}
				</h1>
				{#if order}
					{@const s = statusOf(order.status)}
					<span class="rounded-full px-2.5 py-0.5 text-sm font-semibold {s.badge}">{s.label}</span>
					{#if order.paid_at}
						<span
							class="rounded-full px-2.5 py-0.5 text-sm font-semibold text-emerald-800 ring-1 ring-emerald-300 dark:text-emerald-300 dark:ring-emerald-800"
						>
							Paid
						</span>
					{:else if order.amount_paid > 0}
						<span
							class="rounded-full px-2.5 py-0.5 text-sm font-semibold text-amber-800 ring-1 ring-amber-300 dark:text-amber-300 dark:ring-amber-800"
						>
							<span aria-hidden="true">◐</span> Part paid
						</span>
					{/if}
				{/if}
			</div>
		</div>
		{#if order}
			<div class="flex flex-wrap gap-2">
				<a
					href={resolve('/shop/orders/[id]/invoice', { id: order.id })}
					class="btn-outline font-semibold"
					onclick={openInvoice}
				>
					{order.status === 'quote' ? 'Quote' : 'Invoice'}
				</a>
				{#if write}
					<button
						type="button"
						class="btn-outline font-semibold"
						disabled={busy}
						onclick={openEmail}
					>
						Email
					</button>
				{/if}
				{#if step && write}
					<button
						type="button"
						class="btn-primary"
						disabled={busy}
						onclick={() => stepOn(step.status)}
					>
						{step.label}
					</button>
				{/if}
				{#if other && write}
					<button
						type="button"
						class="btn-outline font-semibold"
						disabled={busy}
						onclick={() => setStatus(other.status)}
					>
						{other.label}
					</button>
				{/if}
			</div>
		{/if}
	</header>

	{#if error}<div class="mb-3"><Notice kind="error">{error}</Notice></div>{/if}
	{#if shipping && order}
		<form class="card mb-4 grid gap-3 sm:grid-cols-[1fr_1fr_auto] sm:items-end" onsubmit={ship}>
			<label class="block">
				<span class="field-label">Carrier</span>
				<input bind:value={shipCarrier} list="order-carriers" class="field mt-1 w-full" />
			</label>
			<label class="block">
				<span class="field-label">Tracking number</span>
				<input bind:value={shipTracking} class="field mt-1 w-full" />
			</label>
			<div class="flex gap-2">
				<button type="submit" class="btn-primary" disabled={busy}>Mark shipped</button>
				<button type="button" class="btn-outline" onclick={() => (shipping = false)}>Cancel</button>
			</div>
			{#if unprinted > 0}
				<p class="text-sm text-amber-800 sm:col-span-3 dark:text-amber-300">
					{unprinted} of {order.pieces} pieces aren't marked printed yet.
				</p>
			{/if}
		</form>
	{:else if allPrinted && write}
		<div class="mb-4">
			<Notice kind="info">
				Everything on this order is printed.
				<button
					type="button"
					class="link-action ml-1 font-semibold"
					disabled={busy}
					onclick={() => setStatus('ready')}
				>
					Mark it ready
				</button>
				or
				<button
					type="button"
					class="link-action font-semibold"
					disabled={busy}
					onclick={() => setStatus('assembling')}
				>
					start assembling it
				</button>
			</Notice>
		</div>
	{/if}

	<div class="grid gap-4 lg:grid-cols-[minmax(0,1fr)_20rem]">
		<form onsubmit={save} class="space-y-4">
			<fieldset class="card space-y-3" disabled={!write}>
				<legend class="sr-only">Who and where from</legend>
				{#if isNew}
					<div
						class="flex flex-wrap items-center gap-x-4 gap-y-1 text-sm"
						role="radiogroup"
						aria-label="Start as"
					>
						<span class="field-label">Start as</span>
						<label class="flex items-center gap-1.5">
							<input
								type="radio"
								bind:group={draft.status}
								value="quote"
								class="accent-orange-600"
							/>
							A quote
						</label>
						<label class="flex items-center gap-1.5">
							<input
								type="radio"
								bind:group={draft.status}
								value="confirmed"
								class="accent-orange-600"
							/>
							A confirmed order
						</label>
					</div>
				{/if}
				<div class="grid gap-3 sm:grid-cols-2">
					<div>
						<label class="block">
							<span class="field-label">Customer</span>
							<select bind:value={draft.customer_id} class="field mt-1 w-full">
								<option value={null}>No customer</option>
								{#each customers as c (c.id)}<option value={c.id}>{c.name}</option>{/each}
							</select>
						</label>
						<!-- Only while making an order: an existing order's customers
						     and addresses are kept under Customers. -->
						{#if isNew && !addingCustomer}
							<button
								type="button"
								class="link-action mt-1 text-sm"
								onclick={() => (addingCustomer = true)}
							>
								+ New customer
							</button>
						{:else if isNew}
							<div class="mt-2 grid gap-2 rounded-lg bg-slate-50 p-2 dark:bg-slate-800/60">
								<input
									bind:value={newName}
									placeholder="Name"
									aria-label="New customer's name"
									class="field"
								/>
								<input
									bind:value={newEmail}
									type="email"
									placeholder="Email (optional)"
									aria-label="New customer's email"
									class="field"
								/>
								<div class="flex gap-2">
									<button
										type="button"
										class="btn-primary"
										disabled={busy || !newName.trim()}
										onclick={addCustomer}
									>
										Add customer
									</button>
									<button
										type="button"
										class="btn-outline"
										onclick={() => (addingCustomer = false)}
									>
										Cancel
									</button>
								</div>
							</div>
						{/if}
					</div>
					<div>
						<label class="block">
							<span class="field-label">Ship to</span>
							<select bind:value={draft.address_id} class="field mt-1 w-full" disabled={!chosen}>
								<option value={null}>{chosen ? 'No address' : 'Pick a customer first'}</option>
								{#each chosen?.addresses ?? [] as a (a.id)}
									<option value={a.id}>
										{a.label}: {[a.line1, a.city].filter(Boolean).join(', ')}
									</option>
								{/each}
							</select>
						</label>
						{#if chosen && isNew}
							<button
								type="button"
								class="link-action mt-1 text-sm"
								onclick={() => (addressOpen = true)}
							>
								+ New address
							</button>
						{/if}
					</div>
					<div class="grid gap-3 sm:col-span-2 sm:grid-cols-3">
						<label class="block">
							<span class="field-label">Due</span>
							<input type="date" bind:value={draft.due_date} class="field mt-1 w-full" />
						</label>
						<label class="block">
							<span class="field-label">Sold on</span>
							<input
								bind:value={draft.source}
								list="order-sources"
								placeholder="Etsy, a market stall…"
								class="field mt-1 w-full"
							/>
							<datalist id="order-sources">
								{#each ['Etsy', 'eBay', 'Shopify', 'Amazon Handmade', 'Facebook Marketplace', 'In person', 'Commission'] as s (s)}
									<option value={s}></option>
								{/each}
							</datalist>
						</label>
						<label class="block">
							<span class="field-label">Its order number there</span>
							<input bind:value={draft.external_ref} class="field mt-1 w-full" />
						</label>
					</div>
				</div>
			</fieldset>

			<fieldset class="card" disabled={!write}>
				<legend class="sr-only">Items</legend>
				<h2 class="mb-2 font-semibold">Items</h2>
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
						<li class="rounded-lg p-3 ring-1 ring-slate-200 dark:ring-line-strong">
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
										bind:value={item.quantity}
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
							<div
								class="mt-2 grid gap-2 sm:grid-cols-[minmax(0,1fr)_minmax(0,1fr)_5rem] sm:items-end"
							>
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
							{#if saved}
								<label class="mt-2 flex w-fit items-center gap-2 text-sm">
									<input
										type="checkbox"
										class="size-4 accent-emerald-600"
										checked={saved.printed >= saved.quantity}
										disabled={busy}
										onchange={(e) =>
											markPrinted(saved, e.currentTarget.checked ? saved.quantity : 0)}
									/>
									<span class="font-medium">Printed</span>
									<span
										class="tabular-nums {saved.printed >= saved.quantity
											? 'text-emerald-700 dark:text-emerald-400'
											: 'text-slate-500 dark:text-slate-400'}"
									>
										{Math.min(saved.printed, saved.quantity)} of {saved.quantity}
									</span>
								</label>
							{/if}
						</li>
					{/each}
				</ul>
				<button type="button" class="btn-add mt-3" onclick={addItem}>+ Add item</button>
			</fieldset>

			<fieldset class="card space-y-3" disabled={!write}>
				<legend class="sr-only">Money and shipping</legend>
				<div class="grid gap-3 sm:grid-cols-4">
					<div class="block">
						<span class="flex items-center gap-1">
							<label for="{uid}-order-discount" class="field-label">Discount</label>
							<Help id="order.discount" label="Discount" />
						</span>
						<input
							id="{uid}-order-discount"
							type="number"
							min="0"
							step="0.01"
							bind:value={draft.discount}
							aria-invalid={overDiscount}
							aria-describedby={overDiscount ? 'discount-over' : undefined}
							class="field mt-1 w-full"
						/>
						{#if overDiscount}
							<span id="discount-over" class="mt-1 block text-xs text-red-600 dark:text-red-400">
								More than the order comes to.
							</span>
						{/if}
					</div>
					<label class="block">
						<span class="field-label">Shipping charged</span>
						<input
							type="number"
							min="0"
							step="0.01"
							bind:value={draft.shipping}
							class="field mt-1 w-full"
						/>
					</label>
					<label class="block">
						<span class="field-label">Tax</span>
						<input
							type="number"
							min="0"
							step="0.01"
							bind:value={draft.tax}
							class="field mt-1 w-full"
						/>
					</label>
					<label class="block">
						<span class="field-label">Currency</span>
						<input bind:value={draft.currency} maxlength="3" class="field mt-1 w-full uppercase" />
					</label>
				</div>
				<div class="grid gap-3 sm:grid-cols-2">
					<label class="block">
						<span class="field-label">Carrier</span>
						<input
							bind:value={draft.carrier}
							list="order-carriers"
							placeholder="USPS, UPS…"
							class="field mt-1 w-full"
						/>
						<datalist id="order-carriers">
							{#each ['USPS', 'UPS', 'FedEx', 'DHL', 'Royal Mail', 'Canada Post', 'Pickup'] as c (c)}
								<option value={c}></option>
							{/each}
						</datalist>
					</label>
					<label class="block">
						<span class="field-label">Tracking number</span>
						<input bind:value={draft.tracking} class="field mt-1 w-full" />
					</label>
				</div>
				<div class="grid gap-3 sm:grid-cols-2">
					<label class="block">
						<span class="field-label">Notes</span>
						<textarea bind:value={draft.notes} rows="2" class="field mt-1 w-full"></textarea>
						<span class="block {hint}">Just for you: they stay off the invoice.</span>
					</label>
					<div class="block">
						<span class="flex items-center gap-1">
							<label for="{uid}-order-invoiceNote" class="field-label">Note on the invoice</label>
							<Help id="order.invoiceNote" label="Note on the invoice" />
						</span>
						<textarea
							id="{uid}-order-invoiceNote"
							bind:value={draft.invoice_note}
							rows="2"
							placeholder="Your usual note, from Settings"
							class="field mt-1 w-full"></textarea>
					</div>
				</div>
			</fieldset>

			{#if write}
				<div
					class="flex flex-wrap items-center gap-3 {dirty && !isNew
						? 'sticky bottom-0 z-10 -mx-2 rounded-t-xl border-t border-slate-200 bg-white/95 px-2 py-2 shadow-lg backdrop-blur-sm dark:border-line-strong dark:bg-slate-900/95'
						: ''}"
				>
					<button type="submit" class="btn-primary" disabled={busy}>
						{isNew ? 'Add order' : 'Save changes'}
					</button>
					{#if dirty && !isNew}<span
							class="text-sm font-medium text-amber-800 dark:text-amber-300"
							role="status"
						>
							Unsaved changes
						</span>{:else if saved}<span
							class="text-sm text-emerald-700 dark:text-emerald-400"
							role="status"
						>
							Saved.
						</span>{/if}
					{#if order && !dirty}
						<span class="mr-auto"></span>
						{#if confirmDelete}
							<ConfirmInline
								message="Delete this order? Its prints stay."
								confirm="Delete order"
								{busy}
								onconfirm={remove}
								oncancel={() => (confirmDelete = false)}
							/>
						{:else}
							<button
								type="button"
								class="text-sm font-medium text-red-700 hover:underline dark:text-red-400"
								onclick={() => (confirmDelete = true)}
							>
								Delete order
							</button>
						{/if}
					{/if}
				</div>
			{/if}
		</form>

		<aside class="space-y-4">
			<section class="card" aria-label="Totals">
				<dl class="space-y-1 text-sm">
					<div class="flex justify-between">
						<dt>Items</dt>
						<dd class="tabular-nums">{money(sums.subtotal, draft.currency || 'USD')}</dd>
					</div>
					{#if Number(draft.discount)}
						<div class="flex justify-between">
							<dt>Discount</dt>
							<dd class="tabular-nums">
								−{money(Number(draft.discount), draft.currency || 'USD')}
							</dd>
						</div>
					{/if}
					{#if Number(draft.shipping)}
						<div class="flex justify-between">
							<dt>Shipping</dt>
							<dd class="tabular-nums">{money(Number(draft.shipping), draft.currency || 'USD')}</dd>
						</div>
					{/if}
					{#if Number(draft.tax)}
						<div class="flex justify-between">
							<dt>Tax</dt>
							<dd class="tabular-nums">{money(Number(draft.tax), draft.currency || 'USD')}</dd>
						</div>
					{/if}
					<div
						class="flex justify-between border-t border-slate-200 pt-1 font-semibold dark:border-line-strong"
					>
						<dt>Total</dt>
						<dd class="tabular-nums">{money(sums.total, draft.currency || 'USD')}</dd>
					</div>
				</dl>
				{#if order}
					<dl class="mt-3 space-y-1 border-t border-slate-200 pt-3 text-sm dark:border-line-strong">
						<div class="flex justify-between">
							<dt>Printed</dt>
							<dd class="tabular-nums">{order.printed} of {order.pieces}</dd>
						</div>
						{#if order.cost != null}
							<div class="flex justify-between">
								<dt>Filament and power</dt>
								<dd class="tabular-nums">
									{money(order.cost, order.currency)}
									<span class={hint}>({grams(order.grams)})</span>
								</dd>
							</div>
							<div class="flex justify-between font-semibold">
								<dt>Made</dt>
								<dd
									class="tabular-nums {order.profit != null && order.profit < 0
										? 'text-rose-700 dark:text-rose-400'
										: ''}"
								>
									{money(order.profit ?? 0, order.currency)}
								</dd>
							</div>
							<p class={hint}>
								The items, less the discount and what the linked prints cost. Shipping and tax pass
								through.
							</p>
						{:else}
							<p class={hint}>
								Link the prints you make for it to see what it cost and what you made.
							</p>
						{/if}
					</dl>
				{/if}
			</section>

			{#if order}
				<OrderPayments {order} {methods} {write} onchanged={(o) => (order = o)} />
			{/if}

			{#if order && write}
				<section class="card" aria-label="Status">
					<h2 class="mb-2 font-semibold">Status</h2>
					<div class="grid gap-2">
						<select bind:value={moveTo} class="field" aria-label="Move to">
							{#each STATUSES as s (s.value)}<option value={s.value}>{s.label}</option>{/each}
						</select>
						<input
							bind:value={note}
							placeholder="Note (optional)"
							aria-label="Note"
							class="field"
						/>
						<button
							type="button"
							class="btn-outline font-semibold"
							disabled={busy}
							onclick={() => setStatus(moveTo, note)}
						>
							Set status
						</button>
					</div>
				</section>
			{/if}

			{#if order?.events.length}
				<section class="card" aria-label="History">
					<h2 class="mb-2 font-semibold">History</h2>
					<ol class="space-y-2 text-sm">
						{#each [...order.events].reverse() as ev, n (n)}
							<li>
								<span class="font-medium">{statusOf(ev.status).label}</span>
								<span class={hint}>{dateTime(ev.created_at)}</span>
								{#if ev.note}<p class="text-slate-600 dark:text-slate-300">{ev.note}</p>{/if}
							</li>
						{/each}
					</ol>
				</section>
			{/if}
		</aside>
	</div>

	{#if order?.items.length}
		<section class="card mt-4" aria-label="What's printed">
			<h2 class="mb-1 font-semibold">What's printed</h2>
			<p class="mb-3 {hint}">
				Tick an item off when it's printed, or say how many are done. You can also count a print
				toward an item, with how many of it the print made; what the print took and cost goes toward
				the order. For a model printed one plate at a time, give the item its plates: each print
				counted toward it is then a plate, and a piece is printed once all its plates are.
			</p>
			<ul class="space-y-4">
				{#each order.items as item (item.id)}
					{@const plateText = platesDone(item)}
					{@const unit = item.plates > 1 ? 'plate' : 'piece'}
					<li>
						<div class="flex flex-wrap items-center gap-2">
							{#if write}
								<input
									type="checkbox"
									class="size-5 accent-emerald-600"
									checked={item.printed >= item.quantity}
									disabled={busy}
									aria-label="{item.description} printed"
									onchange={(e) => markPrinted(item, e.currentTarget.checked ? item.quantity : 0)}
								/>
							{/if}
							{#if item.color_hex}<ColorSwatch
									hex={item.color_hex}
									size="custom"
									class="size-4"
								/>{/if}
							<span class="font-medium">{item.description}</span>
							<span
								class="flex items-center gap-1 text-sm tabular-nums {item.printed >= item.quantity
									? 'text-emerald-700 dark:text-emerald-400'
									: 'text-slate-600 dark:text-slate-300'}"
							>
								{#if write && item.quantity > 1}
									<input
										type="number"
										min={item.printed - item.printed_by_hand}
										max={item.quantity}
										step="1"
										value={Math.min(item.printed, item.quantity)}
										disabled={busy}
										aria-label="How many {item.description} are printed"
										class="field w-20 py-1"
										onchange={(e) => markPrinted(item, Number(e.currentTarget.value))}
									/>
								{:else}
									{Math.min(item.printed, item.quantity)}
								{/if}
								of {item.quantity} printed
							</span>
							{#if plateText}<span class="text-sm tabular-nums {hint}">{plateText}</span>{/if}
							{#if item.filament_name}<span class={hint}>{item.filament_name}</span>{/if}
						</div>
						{#if item.prints.length}
							<ul class="mt-1 ml-1 space-y-1 text-sm">
								{#each item.prints as p (p.print_id)}
									<li class="flex flex-wrap items-center gap-2">
										<span class={p.failed ? 'line-through' : ''}>{p.name}</span>
										<!-- Its pieces of all the plate made, and its share of the
										     plate's grams. -->
										<span
											class={hint}
											title={p.share_grams !== p.grams
												? `This order's share of the print's ${grams(p.grams)}`
												: undefined}
										>
											{p.pieces}{p.plate_pieces != null ? ` of ${p.plate_pieces}` : ''}
											{(p.plate_pieces ?? p.pieces) === 1 ? unit : `${unit}s`} · {grams(
												p.share_grams
											)}{p.finished_at ? ` · ${dayOf(p.finished_at)}` : ''}{p.failed
												? ' · failed'
												: ''}
										</span>
										{#if p.plate_objects != null && item.plates <= 1}
											<!-- Found, not set: the order is charged the whole plate
											     until the print's pieces are. -->
											<a
												href={resolve('/prints')}
												class="text-xs font-medium text-orange-700 hover:underline dark:text-orange-400"
											>
												{p.plate_objects}
												{p.plate_objects === 1 ? 'object' : 'objects'} on the plate: set its pieces to
												share the plate
											</a>
										{/if}
										{#if write}
											<button
												type="button"
												class="text-xs font-medium text-slate-500 hover:underline dark:text-slate-400"
												disabled={busy}
												onclick={() => unlink(item.id, p.print_id)}
											>
												Unlink
											</button>
										{/if}
									</li>
								{/each}
							</ul>
						{/if}
						{#if write}
							<div class="mt-2 flex flex-wrap items-center gap-2">
								<select
									bind:value={linkPrint[item.id]}
									class="field max-w-80 min-w-0 flex-1"
									aria-label="Print for {item.description}"
								>
									<option value="">Pick a print…</option>
									{#each linkable as p (p.id)}
										<option value={p.id}>{p.name} · {dayOf(printedAt(p))}</option>
									{/each}
								</select>
								<input
									type="number"
									min="1"
									step="1"
									placeholder="1"
									bind:value={linkPieces[item.id]}
									class="field w-20"
									aria-label={item.plates > 1 ? 'Plates it printed' : 'Pieces it made'}
								/>
								<button
									type="button"
									class="btn-outline font-semibold"
									disabled={busy || !linkPrint[item.id]}
									onclick={() => link(item.id)}
								>
									Count it
								</button>
							</div>
						{/if}
					</li>
				{/each}
			</ul>
		</section>
	{/if}
{/if}

{#if chosen}
	<AddressDialog bind:open={addressOpen} customer={chosen} onsaved={addressAdded} />
{/if}
{#if order}
	<EmailInvoiceDialog bind:open={emailing} {order} onsent={(o) => (order = o)} />
{/if}
