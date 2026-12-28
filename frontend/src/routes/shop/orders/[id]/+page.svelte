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
	import OrderPayments from '#lib/components/OrderPayments.svelte';
	import OrderHeader from '#lib/components/shop/OrderHeader.svelte';
	import OrderItems, { filamentLabel } from '#lib/components/shop/OrderItems.svelte';
	import OrderPrinted from '#lib/components/shop/OrderPrinted.svelte';
	import OrderDocuments from '#lib/components/shop/OrderDocuments.svelte';
	import OrderHistory from '#lib/components/shop/OrderHistory.svelte';
	import OrderStatusCard from '#lib/components/shop/OrderStatusCard.svelte';
	import { dateOnly, localToday } from '#lib/util/format.ts';
	import OrderTotals from '#lib/components/shop/OrderTotals.svelte';
	import { canWorkShop } from '#lib/state/prefs.svelte.ts';
	import {
		blankOrder,
		DELIVERY_METHODS,
		discountTooBig,
		orderName,
		pastItems,
		toDraft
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

	/**
	 * An order this page changed by itself (its status, payments, prints):
	 * the form now goes from that version, so its next save isn't taken
	 * for one from a page opened before the change.
	 */
	function took(o: Order) {
		order = o;
		if (draft) draft.version = o.version;
	}

	// Set when a save is refused because the order changed after the page
	// opened: Reload shows it as it is now.
	let stale = $state(false);
	async function reload() {
		stale = false;
		error = null;
		await load();
	}

	const overDiscount = $derived(draft ? discountTooBig(draft) : false);

	/** The form as it's sent: numbers as numbers, blanks as nothing. */
	function bodyOf(d: NewOrder): NewOrder {
		return {
			...d,
			discount: Number(d.discount) || 0,
			shipping: Number(d.shipping) || 0,
			tax: Number(d.tax) || 0,
			ordered_on: d.ordered_on || null,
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
		stale = false;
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
			stale = err instanceof ApiError && err.status === 409;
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
	// A confirmed order keeps who it was for as they were; this puts the
	// customer's details as they are now on it.
	async function useCurrentDetails() {
		if (!order) return;
		busy = true;
		error = null;
		try {
			took(await api.refreshCustomerDetails(order.id));
		} catch (err) {
			error = err instanceof ApiError ? err.message : "Could not use the customer's details.";
		} finally {
			busy = false;
		}
	}

	async function setStatus(status: OrderStatus, withNote = '') {
		if (!order) return;
		busy = true;
		error = null;
		try {
			took(await api.setOrderStatus(order.id, status, withNote));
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
	async function stepOn(status: OrderStatus) {
		if (status === 'shipped') return startShipping();
		// The button follows the delivery method on screen, so a changed one
		// is saved before the order moves on.
		if ((status === 'pickup' || status === 'delivery') && dirty && !(await saveNow())) return;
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

	// Orders are never deleted: one that's done with is archived, which
	// hides it from the lists until it's unarchived.
	const archivable = $derived(
		!!order && ['quote', 'shipped', 'completed', 'cancelled'].includes(order.status)
	);
	async function archive(on: boolean) {
		if (!order) return;
		busy = true;
		error = null;
		try {
			took(await (on ? api.archiveOrder(order.id) : api.unarchiveOrder(order.id)));
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not archive the order.';
		} finally {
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
	// Enter in its fields adds the customer: they're inside the order's
	// form, where Enter would otherwise save the whole order.
	function addOnEnter(e: KeyboardEvent) {
		if (e.key !== 'Enter' || e.isComposing) return;
		e.preventDefault();
		if (!busy) addCustomer();
	}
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
			took(await api.markOrderPrinted(order.id, item.id, Math.max(0, want - fromPrints)));
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not mark it printed.';
		} finally {
			busy = false;
		}
	}

	/** Counts a print toward an item; true when it went through. */
	async function link(itemId: string, printId: string, pieces: number): Promise<boolean> {
		if (!order) return false;
		busy = true;
		error = null;
		try {
			took(await api.linkOrderPrint(order.id, itemId, printId, pieces));
			return true;
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not link the print.';
			return false;
		} finally {
			busy = false;
		}
	}
	async function unlink(itemId: string, printId: string) {
		if (!order) return;
		busy = true;
		try {
			took(await api.unlinkOrderPrint(order.id, itemId, printId));
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not unlink the print.';
		} finally {
			busy = false;
		}
	}

	const hint = 'text-xs text-slate-500 dark:text-slate-400';
	const write = $derived(canWorkShop());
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
	<OrderHeader
		order={order && draft ? { ...order, delivery_method: draft.delivery_method ?? 'ship' } : order}
		{busy}
		{write}
		oninvoice={openInvoice}
		onemail={openEmail}
		onstep={stepOn}
		onstatus={(s) => setStatus(s)}
	/>

	{#if error}
		<div class="mb-3">
			<Notice kind="error">
				{error}
				{#if stale}
					<button type="button" class="link-action ml-1" onclick={reload}>Reload</button>
				{/if}
			</Notice>
		</div>
	{/if}
	<!-- Gone again if the order stops shipping while it's open. -->
	{#if shipping && order && draft?.delivery_method === 'ship'}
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
				<button type="submit" class="btn-primary" disabled={busy}>Mark Shipped</button>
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
					Mark It Ready
				</button>
				or
				<button
					type="button"
					class="link-action font-semibold"
					disabled={busy}
					onclick={() => setStatus('assembling')}
				>
					Start Assembling It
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
								class="accent-accent-600"
							/>
							A quote
						</label>
						<label class="flex items-center gap-1.5">
							<input
								type="radio"
								bind:group={draft.status}
								value="confirmed"
								class="accent-accent-600"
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
								{#each customers.filter((c) => !c.archived_at || c.id === draft?.customer_id) as c (c.id)}<option
										value={c.id}
									>
										{c.name}
									</option>{/each}
							</select>
						</label>
						{#if !isNew && chosen}
							<a
								class="link-action mt-1 inline-block text-sm"
								href={resolve('/shop/customers/[id]', { id: chosen.id })}
							>
								{chosen.name}'s page ›
							</a>
						{/if}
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
									onkeydown={addOnEnter}
								/>
								<input
									bind:value={newEmail}
									type="email"
									placeholder="Email (optional)"
									aria-label="New customer's email"
									class="field"
									onkeydown={addOnEnter}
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
						{#if order?.customer_details.copied_at && order.customer_details.name}
							<p class="mt-1 text-xs text-slate-500 dark:text-slate-400">
								Its invoice keeps {order.customer_details.name}'s details as of {dateOnly(
									localToday(new Date(order.customer_details.copied_at))
								)}.
								{#if write}
									<button
										type="button"
										class="link-action"
										disabled={busy}
										onclick={useCurrentDetails}
									>
										Use their current details
									</button>
								{/if}
							</p>
						{/if}
					</div>
					<div>
						<label class="block">
							<span class="field-label">
								{draft.delivery_method === 'delivery'
									? 'Deliver to'
									: draft.delivery_method === 'pickup'
										? 'Address'
										: 'Ship to'}
							</span>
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
					<div class="grid gap-3 sm:col-span-2 sm:grid-cols-2 lg:grid-cols-4">
						<label class="block">
							<span class="field-label">Ordered</span>
							<input type="date" bind:value={draft.ordered_on} required class="field mt-1 w-full" />
						</label>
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

			<OrderItems
				bind:draft
				{order}
				{filaments}
				{models}
				{past}
				{busy}
				{write}
				onprinted={markPrinted}
			/>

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
				<div class="grid gap-3 sm:grid-cols-3">
					<label class="block">
						<span class="field-label">Delivery</span>
						<select bind:value={draft.delivery_method} class="field mt-1 w-full">
							{#each DELIVERY_METHODS as m (m.value)}
								<option value={m.value}>{m.label}</option>
							{/each}
						</select>
					</label>
					<!-- Only shipped orders have a carrier: a saved one stays, hidden,
					     when the order is picked up or dropped off instead. -->
					{#if draft.delivery_method === 'ship'}
						<label class="block">
							<span class="field-label">Carrier</span>
							<input
								bind:value={draft.carrier}
								list="order-carriers"
								placeholder="USPS, UPS…"
								class="field mt-1 w-full"
							/>
						</label>
						<label class="block">
							<span class="field-label">Tracking number</span>
							<input bind:value={draft.tracking} class="field mt-1 w-full" />
						</label>
					{/if}
					<datalist id="order-carriers">
						{#each ['USPS', 'UPS', 'FedEx', 'DHL', 'Royal Mail', 'Canada Post'] as c (c)}
							<option value={c}></option>
						{/each}
					</datalist>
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
						{#if order.archived_at}
							<span class="text-sm text-slate-500 dark:text-slate-400">Archived</span>
							<button
								type="button"
								class="link-action text-sm"
								disabled={busy}
								onclick={() => archive(false)}
							>
								Unarchive
							</button>
						{:else if archivable}
							<button
								type="button"
								class="link-action text-sm"
								disabled={busy}
								onclick={() => archive(true)}
							>
								Archive order
							</button>
						{/if}
					{/if}
				</div>
			{/if}
		</form>

		<aside class="space-y-4">
			<OrderTotals {draft} {order} />

			{#if order}
				<OrderPayments {order} {methods} {write} onchanged={took} />
			{/if}

			{#if order}
				<OrderStatusCard
					bind:moveTo
					bind:note
					{busy}
					{write}
					onstatus={(s, n) => setStatus(s, n)}
				/>
				<OrderDocuments {order} />
				<OrderHistory {order} />
			{/if}
		</aside>
	</div>

	{#if order?.items.length}
		<OrderPrinted
			{order}
			{prints}
			{busy}
			{write}
			onprinted={markPrinted}
			onlink={link}
			onunlink={unlink}
		/>
	{/if}
{/if}

{#if chosen}
	<AddressDialog bind:open={addressOpen} customer={chosen} onsaved={addressAdded} />
{/if}
{#if order}
	<EmailInvoiceDialog bind:open={emailing} {order} onsent={took} />
{/if}
