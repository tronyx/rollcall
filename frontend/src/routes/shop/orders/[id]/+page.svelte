<script lang="ts">
	import Notice from '#lib/components/Notice.svelte';
	import { goto } from '$app/navigation';
	import { unsaved } from '#lib/state/unsaved.svelte.ts';
	import { resolve } from '$app/paths';
	import { page } from '$app/state';
	import { api, ApiError } from '#lib/api/client.ts';
	import type {
		Customer,
		EmailKind,
		Filament,
		LibraryModel,
		NewOrder,
		Order,
		OrderLine,
		OrderStatus,
		OrderTotals as Totals,
		PaymentMethod,
		Print,
		PrintSuggestion,
		Product,
		TaxRate,
		TaxSettings
	} from '#lib/api/types.ts';
	import OrderTaxField from '#lib/components/shop/OrderTaxField.svelte';
	import AddressDialog from '#lib/components/AddressDialog.svelte';
	import EmailInvoiceDialog from '#lib/components/EmailInvoiceDialog.svelte';
	import OrderCredits from '#lib/components/OrderCredits.svelte';
	import OrderPayments from '#lib/components/OrderPayments.svelte';
	import OrderHeader from '#lib/components/shop/OrderHeader.svelte';
	import OrderItems, { filamentLabel } from '#lib/components/shop/OrderItems.svelte';
	import OrderDocuments from '#lib/components/shop/OrderDocuments.svelte';
	import OrderFilament from '#lib/components/shop/OrderFilament.svelte';
	import OrderHistory from '#lib/components/shop/OrderHistory.svelte';
	import QuoteLink from '#lib/components/shop/QuoteLink.svelte';
	import OrderStatusCard from '#lib/components/shop/OrderStatusCard.svelte';
	import { costs, dateOnly, localToday } from '#lib/util/format.ts';
	import CustomerEditDialog from '#lib/components/shop/CustomerEditDialog.svelte';
	import CustomerPicker from '#lib/components/shop/CustomerPicker.svelte';
	import { owes } from '#lib/util/customers.ts';
	import { billsTo, shipsTo } from '#lib/util/addresses.ts';
	import OrderCosts from '#lib/components/shop/OrderCosts.svelte';
	import OrderTotals from '#lib/components/shop/OrderTotals.svelte';
	import type { StockChange } from '#lib/components/shop/OrderItemPrinted.svelte';
	import { canWorkShop } from '#lib/state/prefs.svelte.ts';
	import {
		addressLines,
		blankOrder,
		DELIVERY_METHODS,
		discountTooBig,
		nextAction,
		orderName,
		toDraft
	} from '#lib/util/orders.ts';
	import { onMount } from 'svelte';
	import TellCustomer from '#lib/components/shop/TellCustomer.svelte';
	import { sendAll, type Ready } from '#lib/util/statusEmail.ts';
	import DepositField from '#lib/components/shop/DepositField.svelte';
	import Help from '#lib/components/Help.svelte';
	const uid = $props.id();

	const id = $derived(page.params.id ?? 'new');
	const isNew = $derived(id === 'new');

	let order = $state<Order | null>(null);
	let emailing = $state(false);
	/** What the email is about. */
	let about = $state<EmailKind>('invoice');
	/** The tick box to email the customer as the order moves on. */
	let telling = $state<TellCustomer>();
	let draft = $state<NewOrder | null>(null);
	let customers = $state<Customer[]>([]);
	let filaments = $state<Filament[]>([]);
	let models = $state<LibraryModel[]>([]);
	let products = $state<Product[]>([]);
	let prints = $state<Print[]>([]);
	// Finished prints that look made for this order, as the page opened:
	// kept while you count them, so each keeps its undo.
	let suggestions = $state<PrintSuggestion[]>([]);
	let methods = $state<PaymentMethod[]>([]);
	let taxSettings = $state<TaxSettings | null>(null);
	let taxRates = $state<TaxRate[]>([]);
	/** What the server works out for the form while tax is on, with a suggested rate. */
	let preview = $state<Totals | null>(null);
	let previewing = $state(false);
	let previewError = $state<string | null>(null);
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
			const [c, f, m, sold, settings, tax, rates] = await Promise.all([
				api.customers(),
				api.filaments(),
				api.models().catch(() => [] as LibraryModel[]),
				api.products().catch(() => [] as Product[]),
				api.settings(),
				// Without them, the order has the one typed Tax box.
				api.taxSettings().catch(() => null),
				api.taxRates().catch(() => [] as TaxRate[])
			]);
			taxSettings = tax;
			taxRates = Array.isArray(rates) ? rates : [];
			customers = c;
			filaments = [...f].sort((a, b) => filamentLabel(a).localeCompare(filamentLabel(b)));
			models = m;
			products = sold;
			if (id === 'new') {
				order = null;
				draft = blankOrder(settings.default_currency);
				const customer = new URLSearchParams(location.search).get('customer');
				const chosen = c.find((x) => x.id === customer);
				if (chosen) {
					draft.customer_id = chosen.id;
					useDefaults(draft, chosen);
				}
				blank = key(draft);
			} else {
				order = await api.order(id);
				draft = toDraft(order);
				prints = await api.prints({ limit: 100 }).catch(() => []);
				suggestions = (await api.printSuggestions().catch(() => [])).filter((s) =>
					s.parts.some((p) => p.order_id === id)
				);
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
			.itemSuggestions()
			.then((items) => (past = items))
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

	/** A quote has a day it's valid until. */
	const quoting = $derived((order?.status ?? draft?.status ?? 'quote') === 'quote');

	const overDiscount = $derived(draft ? discountTooBig(draft) : false);

	/** Tax is worked out: it's on, or this order's tax already was. */
	const taxOn = $derived(
		!!taxSettings?.enabled ||
			(!!order && ((order.tax_mode ?? 'manual') !== 'manual' || !!order.tax_details))
	);

	// While tax is on, the server works the form's sums out, a moment after
	// it stops changing; an answer to an older form is dropped.
	let asked = 0;
	const previewBody = $derived.by(() => {
		if (!taxOn || !draft) return null;
		const body = bodyOf(draft);
		// An item still being typed is no reason to refuse the sums.
		body.items = (body.items ?? []).map((i) => ({
			...i,
			description: i.description.trim() || 'Item',
			quantity: Math.max(1, i.quantity ?? 1),
			plates: Math.min(100, Math.max(1, i.plates ?? 1))
		}));
		return JSON.stringify(body);
	});
	$effect(() => {
		const body = previewBody;
		const mine = ++asked;
		if (!body) {
			preview = null;
			previewing = false;
			return;
		}
		previewing = true;
		const wait = setTimeout(async () => {
			try {
				const got = await api.orderTotals(JSON.parse(body), isNew ? null : id);
				if (mine !== asked) return;
				preview = got;
				previewError = null;
			} catch (e) {
				if (mine !== asked) return;
				preview = null;
				previewError = e instanceof ApiError ? e.message : 'Could not work out the tax.';
			} finally {
				if (mine === asked) previewing = false;
			}
		}, 300);
		return () => clearTimeout(wait);
	});

	// A new order whose tax nobody has chosen takes the tax suggested for
	// it: a rate, or none for an exempt customer. It's shown, and can be
	// changed.
	$effect(() => {
		const s = preview?.suggestion;
		const r = s?.rate;
		const why = s?.untaxed_reason;
		if (!isNew || !draft || !(r || why) || draft.tax_details || Number(draft.tax)) return;
		const untouched = key(draft) === blank;
		draft.tax_details = why
			? { mode: 'untaxed', untaxed_reason: why, untaxed_note: s?.untaxed_note ?? null }
			: { mode: 'rate', rate_id: r!.id };
		if (untouched) blank = key(draft);
	});

	/** The form as it's sent: numbers as numbers, blanks as nothing. */
	function bodyOf(d: NewOrder): NewOrder {
		return {
			...d,
			discount: Number(d.discount) || 0,
			shipping: Number(d.shipping) || 0,
			tax: Number(d.tax) || 0,
			ordered_on: d.ordered_on || null,
			due_date: d.due_date || null,
			payment_due_on: d.payment_due_on || null,
			valid_until: d.valid_until || null,
			deposit: d.deposit ?? null,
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

	// Changes on screen that aren't saved yet. What's printed, payments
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
	async function openEmail(what: EmailKind = 'invoice') {
		if (dirty && !(await saveNow())) return;
		about = what;
		emailing = true;
	}
	/** The invoice or packing slip link was followed: changes are saved first. */
	async function openInvoice(e: MouseEvent) {
		if (!dirty || !order) return;
		e.preventDefault();
		const to = (e.currentTarget as HTMLAnchorElement).getAttribute('href');
		if (to && (await saveNow())) await goto(to);
	}

	// A new quote from this order: its changes are saved first, so the copy
	// is what's on screen.
	async function duplicate() {
		if (!order) return;
		if (dirty && !(await saveNow())) return;
		busy = true;
		error = null;
		try {
			const made = await api.duplicateOrder(order.id);
			leaving = true;
			await goto(resolve('/shop/orders/[id]', { id: made.id }));
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not duplicate the order.';
		} finally {
			leaving = false;
			busy = false;
		}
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

	async function setStatus(status: OrderStatus, withNote = '', emails: Ready[] = []) {
		if (!order) return;
		busy = true;
		error = null;
		try {
			took(await api.setOrderStatus(order.id, status, withNote));
			if (draft) draft.status = order.status;
			note = '';
			if (emails.length) {
				const { orders, problem } = await sendAll(emails);
				if (orders.length) took(orders[orders.length - 1]);
				error = problem;
			}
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
		const emails = telling?.emails() ?? [];
		draft.carrier = shipCarrier.trim() || null;
		draft.tracking = shipTracking.trim() || null;
		if (dirty && !(await saveNow())) return;
		await setStatus('shipped', '', emails);
		shipping = false;
	}
	/** Pieces still to print, for a word before it goes out. */
	const unprinted = $derived(order ? Math.max(0, order.pieces - order.printed) : 0);
	async function stepOn(status: OrderStatus) {
		if (status === 'shipped') return startShipping();
		const emails = status === 'pickup' ? (telling?.emails() ?? []) : [];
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
		setStatus(status, '', emails);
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

	// Where it ships and where it bills: the customer's defaults when the
	// customer changes. Billing where it ships is no billing address.
	function useDefaults(d: NewOrder, c: Customer | null | undefined) {
		d.address_id = shipsTo(c)?.id ?? null;
		const bills = billsTo(c)?.id ?? null;
		d.billing_address_id = bills === d.address_id ? null : bills;
	}
	const chosen = $derived(customers.find((c) => c.id === draft?.customer_id) ?? null);
	const shipTo = $derived(chosen?.addresses.find((a) => a.id === draft?.address_id) ?? null);
	let lastCustomer: string | null | undefined = undefined;
	$effect(() => {
		const c = draft?.customer_id ?? null;
		if (!draft) return;
		if (lastCustomer !== undefined && c !== lastCustomer) {
			useDefaults(
				draft,
				customers.find((x) => x.id === c)
			);
		}
		lastCustomer = c;
	});
	let addressOpen = $state(false);
	function addressAdded(c: Customer, addressId: string) {
		customers = customers.map((x) => (x.id === c.id ? c : x));
		if (draft) draft.address_id = addressId;
	}

	// A new customer, added from here: named as typed in the picker.
	let newCustomerOpen = $state(false);
	let newCustomerName = $state('');
	function newCustomer(name: string) {
		newCustomerName = name;
		newCustomerOpen = true;
	}
	function customerAdded(c: Customer) {
		customers = [...customers.filter((x) => x.id !== c.id), c].sort((a, b) =>
			a.name.localeCompare(b.name)
		);
		if (draft) {
			draft.customer_id = c.id;
			useDefaults(draft, c);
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

	/** Keeps leftovers as stock, takes some for an item, or puts them back. */
	async function stock(itemId: string, what: StockChange) {
		if (!order) return;
		busy = true;
		error = null;
		try {
			if (what === 'return') took(await api.returnStock(order.id, itemId));
			else if ('keep' in what) took(await api.keepLeftover(order.id, itemId, what.keep));
			else took(await api.useStock(order.id, itemId, what.take));
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not change the stock.';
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
		onemail={() => openEmail()}
		onremind={() => openEmail('reminder')}
		ontell={() => openEmail(order?.status === 'pickup' ? 'pickup' : 'shipped')}
		onduplicate={duplicate}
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
			<div class="sm:col-span-3">
				<TellCustomer
					bind:this={telling}
					kind="shipped"
					orders={[
						{ ...order, carrier: shipCarrier.trim() || null, tracking: shipTracking.trim() || null }
					]}
				/>
			</div>
			{#if unprinted > 0}
				<p class="text-sm text-amber-800 sm:col-span-3 dark:text-amber-300">
					{unprinted} of {order.pieces} pieces aren't marked printed yet.
				</p>
			{/if}
		</form>
	{/if}

	{#if write && order && nextAction(order)?.status === 'pickup'}
		<div class="mb-4">
			<TellCustomer bind:this={telling} kind="pickup" orders={[order]} />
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
						<span class="field-label">Customer</span>
						<CustomerPicker
							{customers}
							value={draft.customer_id}
							onpick={(id) => {
								if (draft) draft.customer_id = id;
							}}
							onnew={write ? newCustomer : null}
							disabled={!write}
							class="mt-1"
						/>
						{#if chosen}
							<p class="mt-1 text-sm text-slate-600 dark:text-slate-300">
								{#if chosen.email}<a class="link-action" href="mailto:{chosen.email}">
										{chosen.email}
									</a>{/if}{#if chosen.email && chosen.phone}{' · '}{/if}{#if chosen.phone}<a
										class="link-action"
										href="tel:{chosen.phone}"
									>
										{chosen.phone}
									</a>{/if}
							</p>
							{#if owes(chosen)}
								<p class="text-sm font-semibold text-rose-700 dark:text-rose-400">
									Owes {costs(chosen.owed)}
								</p>
							{/if}
							<a
								class="link-action mt-1 inline-block text-sm"
								href={resolve('/shop/customers/[id]', { id: chosen.id })}
							>
								{chosen.name}'s page ›
							</a>
						{:else if write}
							<button
								type="button"
								class="link-action mt-1 text-sm"
								onclick={() => newCustomer('')}
							>
								+ New customer
							</button>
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
						{#if chosen && shipTo}
							<div class="mt-1 text-sm text-slate-600 dark:text-slate-300">
								{#each addressLines(shipTo, chosen.name) as line, n (n)}
									<p class="whitespace-pre-line">{line}</p>
								{/each}
							</div>
						{/if}
						{#if chosen && write}
							<button
								type="button"
								class="link-action mt-1 text-sm"
								onclick={() => (addressOpen = true)}
							>
								+ New address
							</button>
						{/if}
						{#if chosen && (chosen.addresses.length > 1 || draft.billing_address_id)}
							<label class="mt-3 block">
								<span class="field-label">Bill to</span>
								<select bind:value={draft.billing_address_id} class="field mt-1 w-full">
									<option value={null}>Same as where it ships</option>
									{#each chosen.addresses as a (a.id)}
										<option value={a.id}>
											{a.label}: {[a.line1, a.city].filter(Boolean).join(', ')}
										</option>
									{/each}
								</select>
							</label>
						{/if}
					</div>
					<div class="grid gap-3 sm:col-span-2 sm:grid-cols-2 lg:grid-cols-6">
						<label class={quoting ? 'block lg:col-span-3' : 'block lg:col-span-2'}>
							<span class="field-label">Ordered</span>
							<input type="date" bind:value={draft.ordered_on} required class="field mt-1 w-full" />
						</label>
						{#if quoting}
							<div class="lg:col-span-3">
								<span class="flex items-center gap-1">
									<label for="order-valid-until" class="field-label">Valid until</label>
									<Help id="order.valid_until" label="Valid until" />
								</span>
								<input
									id="order-valid-until"
									type="date"
									bind:value={draft.valid_until}
									class="field mt-1 w-full"
								/>
							</div>
						{/if}
						<label class={quoting ? 'block lg:col-span-3' : 'block lg:col-span-2'}>
							<span class="field-label">Due</span>
							<input type="date" bind:value={draft.due_date} class="field mt-1 w-full" />
						</label>
						<div class={quoting ? 'lg:col-span-3' : 'lg:col-span-2'}>
							<span class="flex items-center gap-1">
								<label for="order-pay-by" class="field-label">Pay by</label>
								<Help id="order.pay_by" label="Pay by" />
							</span>
							<input
								id="order-pay-by"
								type="date"
								bind:value={draft.payment_due_on}
								class="field mt-1 w-full"
							/>
						</div>
						<label class="block lg:col-span-3">
							<span class="field-label">Sold on</span>
							<input
								bind:value={draft.source}
								list="order-sources"
								placeholder="Etsy, a market stall…"
								class="field mt-1 w-full"
							/>
							<datalist id="order-sources">
								{#each ['Etsy', 'WooCommerce', 'eBay', 'Shopify', 'Amazon Handmade', 'Facebook Marketplace', 'In person', 'Commission'] as s (s)}
									<option value={s}></option>
								{/each}
							</datalist>
						</label>
						<label class="block lg:col-span-3">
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
				{products}
				onproduct={(p) => (products = [...products, p])}
				{past}
				{busy}
				{write}
				{prints}
				{suggestions}
				onprinted={markPrinted}
				onlink={link}
				onunlink={unlink}
				onstock={stock}
				onsuggested={async () => {
					if (order) took(await api.order(order.id));
				}}
				taxOn={taxOn && draft.tax_details?.mode === 'rate'}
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
					{#if !taxOn}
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
					{/if}
					<label class="block">
						<span class="field-label">Currency</span>
						<input bind:value={draft.currency} maxlength="3" class="field mt-1 w-full uppercase" />
					</label>
				</div>
				{#if taxOn}
					<OrderTaxField bind:draft {order} rates={taxRates} {preview} />
				{/if}
				<DepositField bind:deposit={draft.deposit} currency={draft.currency || 'USD'} />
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
			<OrderTotals {draft} {order} {preview} {previewing} {previewError} />

			{#if order}
				<QuoteLink {order} {methods} {write} {dirty} onchanged={took} />
				<OrderPayments {order} {methods} {write} onchanged={took} />
				<OrderCosts {order} {write} onchanged={took} />
				<OrderCredits {order} {methods} {write} onchanged={took} />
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
				<OrderFilament {order} />
				<OrderHistory {order} />
			{/if}
		</aside>
	</div>
{/if}

{#if chosen}
	<AddressDialog bind:open={addressOpen} customer={chosen} onsaved={addressAdded} />
{/if}
{#if write}
	<CustomerEditDialog
		bind:open={newCustomerOpen}
		name={newCustomerName}
		onsaved={customerAdded}
		onuse={customerAdded}
	/>
{/if}
{#if order}
	<EmailInvoiceDialog bind:open={emailing} {order} {about} onsent={took} />
{/if}
