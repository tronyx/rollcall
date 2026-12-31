<script lang="ts">
	import Notice from '#lib/components/Notice.svelte';
	import LoadMore from '#lib/components/LoadMore.svelte';
	import TellCustomer from '#lib/components/shop/TellCustomer.svelte';
	import { sendAll } from '#lib/util/statusEmail.ts';
	import AddTracking from '#lib/components/shop/AddTracking.svelte';
	import OrderImportDialog from '#lib/components/shop/OrderImportDialog.svelte';
	import ShipSeveral from '#lib/components/shop/ShipSeveral.svelte';
	import PageTitle from '#lib/components/PageTitle.svelte';
	import { resolve } from '$app/paths';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { Order, OrderSort, OrderView } from '#lib/api/types.ts';
	import { OrderList } from '#lib/state/orderBoard.svelte.ts';
	import { canWorkShop, prefs } from '#lib/state/prefs.svelte.ts';
	import { customerName } from '#lib/util/customers.ts';
	import { dateOnly, money } from '#lib/util/format.ts';
	import type { Shipment } from '#lib/util/labels.ts';
	import {
		FIRST_VIEW,
		nextStep,
		OPEN_STATUSES,
		orderName,
		overdue,
		paymentLate,
		quoteAccepted,
		quoteExpired,
		SORTS,
		statusOf,
		VIEWS
	} from '#lib/util/orders.ts';
	import { orderLinesToQueue, queueEntriesFor, type OrderLineToQueue } from '#lib/util/queue.ts';
	import { onDestroy, onMount } from 'svelte';

	const list = new OrderList();
	const orders = $derived(list.orders);
	const error = $derived(list.error);
	let actionError = $state<string | null>(null);
	let busy = $state(false);
	let view = $state<OrderView>(FIRST_VIEW);
	let sort = $state<OrderSort>(SORTS[0].id);
	let q = $state('');
	/** The orders ticked, to move on together. */
	let selected = $state<string[]>([]);
	/** One customer's orders only, from a customer's page or card. */
	let customerId = $state<string | null>(null);
	let customer = $state<string | null>(null);
	/** Open orders' items still to print and not queued, to queue from a row. */
	let toQueue = $state<OrderLineToQueue[]>([]);

	/** Loads the tab, sort and search chosen, from the top. */
	function show() {
		clearTimeout(typing);
		return list.show({
			view,
			sort,
			q: q.trim() || undefined,
			customer_id: customerId ?? undefined
		});
	}

	// The queue's pieces are shared out over every open order, whichever
	// are on the page. The page works without it.
	async function loadToQueue() {
		if (!canWorkShop()) return;
		try {
			const [open, queue] = await Promise.all([
				api.orders({ status: OPEN_STATUSES.join(',') }),
				api.queue()
			]);
			toQueue = orderLinesToQueue(open, queue);
		} catch {
			toQueue = [];
		}
	}

	async function refresh() {
		await Promise.all([list.refresh(), loadToQueue()]);
	}

	// A search waits until the typing stops.
	let typing: ReturnType<typeof setTimeout> | undefined;
	function search() {
		remember('q', q.trim() || null);
		clearTimeout(typing);
		typing = setTimeout(show, 250);
	}
	onDestroy(() => clearTimeout(typing));

	onMount(() => {
		const params = new URLSearchParams(location.search);
		const wanted = params.get('view');
		view = VIEWS.find((v) => v.id === wanted)?.id ?? view;
		const sorted = params.get('sort');
		sort = SORTS.find((s) => s.id === sorted)?.id ?? sort;
		q = params.get('q') ?? params.get('customer') ?? '';
		customerId = params.get('customer_id');
		show();
		loadToQueue();
		if (customerId)
			api
				.customer(customerId)
				.then((c) => (customer = customerName(c)))
				.catch(() => {});
	});

	/** Puts a choice in the address, or takes out one left at its default,
	 * so a reload or a link keeps it. */
	function remember(key: string, value: string | null) {
		const url = new URL(location.href);
		if (value) url.searchParams.set(key, value);
		else url.searchParams.delete(key);
		if (key === 'q') url.searchParams.delete('customer');
		history.replaceState(history.state, '', url);
	}

	function pick(id: OrderView) {
		view = id;
		selected = [];
		remember('view', id === FIRST_VIEW ? null : id);
		show();
	}

	function sortBy(id: OrderSort) {
		sort = id;
		remember('sort', id === SORTS[0].id ? null : id);
		show();
	}

	async function act(f: () => Promise<unknown>) {
		busy = true;
		actionError = null;
		try {
			await f();
		} catch (e) {
			actionError = e instanceof ApiError ? e.message : 'That didn’t go through.';
		} finally {
			busy = false;
			await refresh();
		}
	}

	/** Moves orders on to their next step, one after another. */
	function moveOn(list: Order[]) {
		// Only the orders ticked have the tick box to email them.
		const emails = list === picked ? (telling?.emails() ?? []) : [];
		act(async () => {
			for (const o of list) {
				const step = nextStep(o);
				if (step) await api.setOrderStatus(o.id, step.status);
			}
			selected = [];
			if (emails.length) actionError = (await sendAll(emails)).problem;
		});
	}

	function queueFor(lines: OrderLineToQueue[]) {
		act(async () => {
			for (const l of lines) for (const e of queueEntriesFor([l])) await api.addToQueue(e);
		});
	}

	function toggle(id: string) {
		selected = selected.includes(id) ? selected.filter((x) => x !== id) : [...selected, id];
	}

	function everyCustomer() {
		customerId = null;
		const url = new URL(location.href);
		url.searchParams.delete('customer_id');
		history.replaceState(history.state, '', url);
		show();
	}

	const shown = $derived(orders ?? []);
	const board = $derived(list.board);
	const late = $derived(board?.late ?? 0);
	const toPrint = $derived(board?.to_print_pieces ?? 0);
	/** Each order's lines to queue. */
	const linesOf = $derived.by(() => {
		const by = new Map<string, OrderLineToQueue[]>();
		for (const l of toQueue) by.set(l.order_id, [...(by.get(l.order_id) ?? []), l]);
		return by;
	});
	// The orders ticked, and their next step when they share one. Shipping
	// asks for tracking numbers, so it opens the Ship panel instead.
	const picked = $derived(shown.filter((o) => selected.includes(o.id)));
	const together = $derived.by(() => {
		const steps = picked.map(nextStep);
		const first = steps[0];
		if (!first || first.status === 'shipped') return null;
		return steps.every((s) => s?.status === first.status && s.label === first.label) ? first : null;
	});
	/** Every order ticked is ready to ship. */
	const shippable = $derived(
		picked.length > 0 && picked.every((o) => nextStep(o)?.status === 'shipped')
	);
	let shippingNow = $state(false);
	let importing = $state(false);
	let addingTracking = $state(false);
	/** The orders whose labels were read from Pirate Ship's files, on
	 * whichever tab they are. */
	let labelled = $state.raw<{ orders: Order[]; labels: Record<string, Shipment> } | null>(null);
	let telling = $state<TellCustomer>();

	function itemsLine(o: Order): string {
		const parts = o.items.map((i) =>
			i.quantity > 1 ? `${i.quantity} × ${i.description}` : i.description
		);
		return parts.length > 3
			? `${parts.slice(0, 3).join(', ')} and ${parts.length - 3} more`
			: parts.join(', ');
	}
</script>

<svelte:head><title>Orders · Rollcall</title></svelte:head>

<header class="mb-4 flex flex-wrap items-end justify-between gap-3">
	<PageTitle eyebrow="Shop" title="Orders" />
	<div class="flex flex-wrap gap-2">
		{#if canWorkShop()}
			<button type="button" class="btn-outline" data-write onclick={() => (importing = true)}>
				Import
			</button>
			<button type="button" class="btn-outline" data-write onclick={() => (addingTracking = true)}>
				Add tracking
			</button>
			<a href={resolve('/shop/orders/[id]', { id: 'new' })} class="btn-primary" data-write>
				+ New order
			</a>
		{/if}
	</div>
</header>

<!-- Only when the server said so: a failed load isn't "turned off". -->
{#if prefs.ordersKnown && !prefs.orders && !error}
	<div class="mb-3">
		<Notice kind="info">
			Orders is turned off for your account, so it isn't in the menu.
			<span data-write>
				Turn it on in
				<a class="font-semibold underline" href="{resolve('/settings')}#orders">Settings › Shop</a>.
			</span>
		</Notice>
	</div>
{/if}

{#if error}
	<Notice kind="error">
		<p>{error}</p>
		<button type="button" class="link-action mt-1" onclick={refresh}>Try again</button>
	</Notice>
{:else if !orders || !board}
	<p class="py-12 text-center text-slate-500 dark:text-slate-400">Loading orders…</p>
{:else}
	{#if board.orders}
		<div class="mb-5 grid grid-cols-2 gap-3 lg:grid-cols-4">
			<div class="stat-tile">
				<div class="stat-label">Open orders</div>
				<div class="stat-value">{board.views.open}</div>
			</div>
			<div class="stat-tile">
				<div class="stat-label">Still to print</div>
				<div class="stat-value">
					{toPrint}
					<span class="text-sm font-medium text-slate-500 dark:text-slate-400">
						{toPrint === 1 ? 'piece' : 'pieces'}
					</span>
				</div>
			</div>
			<div
				class="stat-tile {late
					? 'bg-red-50 ring-red-300 dark:bg-red-950/40 dark:ring-red-800'
					: ''}"
			>
				<div class="stat-label">Past due</div>
				<div class="stat-value {late ? 'text-red-700 dark:text-red-400' : ''}">
					{#if late}<span aria-hidden="true">⚠</span>{/if}
					{late}
				</div>
			</div>
			<div class="stat-tile">
				<div class="stat-label">Quotes</div>
				<div class="stat-value">{board.views.quotes}</div>
			</div>
		</div>
	{/if}
	<div class="mb-4 flex flex-wrap items-center gap-2">
		<div class="flex flex-wrap gap-1" role="group" aria-label="Show">
			{#each VIEWS as v (v.id)}
				<button
					type="button"
					aria-pressed={view === v.id}
					onclick={() => pick(v.id)}
					class="pill-tab {view === v.id ? 'pill-tab-on' : ''}"
				>
					{v.label} <span class="tabular-nums opacity-80">{board.views[v.id]}</span>
				</button>
			{/each}
		</div>
		<input
			type="search"
			bind:value={q}
			placeholder="Search customer, item, #12…"
			aria-label="Search orders"
			class="field min-w-48 flex-1"
			oninput={search}
		/>
		<label class="flex items-center gap-2 text-sm">
			<span class="text-slate-600 dark:text-slate-300">Sort</span>
			<select
				class="field"
				aria-label="Sort"
				value={sort}
				onchange={(e) => sortBy(e.currentTarget.value as OrderSort)}
			>
				{#each SORTS as s (s.id)}
					<option value={s.id}>{s.label}</option>
				{/each}
			</select>
		</label>
		{#if customerId}
			<div role="group" aria-label="Filter" class="flex basis-full">
				<span
					class="inline-flex items-center gap-1 rounded-full bg-accent-50 py-0.5 pr-1 pl-3 text-sm font-medium text-accent-800 ring-1 ring-accent-200 dark:bg-accent-950/40 dark:text-accent-300 dark:ring-accent-800"
				>
					<span>{`Customer: ${customer ?? 'this customer'}`}</span>
					<button
						type="button"
						class="grid size-6 place-items-center rounded-full hover:bg-accent-100 dark:hover:bg-accent-900"
						aria-label="Show every customer"
						onclick={everyCustomer}
					>
						<span aria-hidden="true">×</span>
					</button>
				</span>
			</div>
		{/if}
	</div>

	{#if actionError}
		<div class="mb-3"><Notice kind="error">{actionError}</Notice></div>
	{/if}
	{#if labelled}
		{#key labelled}
			<ShipSeveral
				orders={labelled.orders}
				labels={labelled.labels}
				ondone={(problem) => {
					actionError = problem;
					refresh();
				}}
				onclose={() => {
					labelled = null;
					selected = [];
				}}
			/>
		{/key}
	{/if}

	{#if !board.orders}
		<div class="card py-10 text-center">
			<p class="font-semibold">No orders yet</p>
			<p class="mt-1 text-sm text-slate-600 dark:text-slate-300" data-write>
				Add one for each sale: who it's for, what to print, and what it costs. Link the prints you
				make for it to see what it cost you and what you made. Import brings in the orders you have
				from another shop's file.
			</p>
		</div>
	{:else if !shown.length}
		<p class="py-8 text-center text-slate-500 dark:text-slate-400">No orders here.</p>
	{:else}
		{#if picked.length && canWorkShop()}
			<div
				class="sticky top-2 z-10 mb-3 flex flex-wrap items-center gap-3 rounded-lg bg-accent-50 px-3 py-2 text-sm ring-1 ring-accent-200 dark:bg-accent-950/60 dark:ring-accent-800"
				role="group"
				aria-label="Selected orders"
				data-write
			>
				<span class="font-semibold">{picked.length} selected</span>
				{#if together}
					<button
						type="button"
						class="btn-primary px-3 py-1.5"
						disabled={busy}
						onclick={() => moveOn(picked)}
					>
						{together.label} ({picked.length})
					</button>
				{:else if shippable}
					<button
						type="button"
						class="btn-primary px-3 py-1.5"
						disabled={busy}
						onclick={() => (shippingNow = true)}
					>
						Ship ({picked.length})
					</button>
				{:else}
					<span class="text-slate-600 dark:text-slate-300">
						Pick orders at the same stage to move them on together.
					</span>
				{/if}
				<a
					href="{resolve('/shop/orders/slips')}?ids={picked.map((o) => o.id).join(',')}"
					class="btn-outline px-3 py-1.5"
				>
					Packing slips ({picked.length})
				</a>
				<button type="button" class="link-action" onclick={() => (selected = [])}>Clear</button>
				{#if together?.status === 'pickup'}
					<div class="basis-full">
						<TellCustomer bind:this={telling} kind="pickup" orders={picked} />
					</div>
				{/if}
			</div>
		{/if}
		{#if shippingNow && shippable && !labelled}
			<ShipSeveral
				orders={picked}
				ondone={(problem) => {
					actionError = problem;
					refresh();
				}}
				onclose={() => {
					shippingNow = false;
					selected = [];
				}}
			/>
		{/if}
		<ul class="grid gap-3 {list.loading ? 'opacity-60' : ''}" aria-busy={list.loading}>
			{#each shown as o (o.id)}
				{@const s = statusOf(o.status)}
				{@const step = nextStep(o)}
				{@const lines = linesOf.get(o.id) ?? []}
				{@const left = lines.reduce((n, l) => n + l.left, 0)}
				{@const showPieces = o.pieces && o.status !== 'quote' && o.status !== 'cancelled'}
				<li>
					<a
						href={resolve('/shop/orders/[id]', { id: o.id })}
						class="card flex flex-wrap items-start gap-x-4 gap-y-3 transition hover:shadow-md hover:ring-accent-300 motion-safe:hover:-translate-y-0.5 dark:hover:ring-accent-800 {overdue(
							o
						)
							? 'border-l-4 border-red-500 dark:border-red-500'
							: ''}"
					>
						<span class="block min-w-0 flex-1 basis-64">
							<span class="flex flex-wrap items-center gap-2">
								<span
									class="font-mono text-sm font-semibold text-accent-700 tabular-nums dark:text-accent-400"
									data-testid="order-number"
								>
									{orderName(o)}
								</span>
								<span
									class="inline-flex items-center gap-1.5 rounded-full px-2.5 py-0.5 text-xs font-semibold {s.badge}"
								>
									<span class="size-1.5 rounded-full bg-current" aria-hidden="true"></span>
									{s.label}
								</span>
								{#if o.paid_at}
									<span
										class="rounded-full px-2 py-0.5 text-xs font-semibold text-emerald-800 ring-1 ring-emerald-300 dark:text-emerald-300 dark:ring-emerald-800"
									>
										Paid
									</span>
								{:else if o.amount_paid > 0}
									<span
										class="rounded-full px-2 py-0.5 text-xs font-semibold text-amber-800 ring-1 ring-amber-300 dark:text-amber-300 dark:ring-amber-800"
									>
										<span aria-hidden="true">◐</span> Part paid
									</span>
								{:else if o.balance > 0 && (o.status === 'shipped' || o.status === 'completed')}
									<!-- Why a shipped order is still on the Open tab. -->
									<span
										class="rounded-full px-2 py-0.5 text-xs font-semibold text-rose-800 ring-1 ring-rose-300 dark:text-rose-300 dark:ring-rose-800"
									>
										Unpaid
									</span>
								{/if}
								{#if o.deposit && o.deposit.due > 0}
									<span
										class="rounded-full px-2 py-0.5 text-xs font-semibold text-amber-800 ring-1 ring-amber-300 dark:text-amber-300 dark:ring-amber-800"
									>
										Deposit to pay
									</span>
								{/if}
							</span>
							<span class="mt-1.5 block truncate text-base font-semibold">
								{o.customer_name ?? 'No customer'}{#if o.source}<span
										class="font-normal text-slate-500 dark:text-slate-400"
									>
										{' · '}{o.source}
									</span>{/if}
							</span>
							<span class="block truncate text-sm text-slate-600 dark:text-slate-300">
								{itemsLine(o) || 'No items'}
							</span>
							{#if showPieces || o.due_date || paymentLate(o) || quoteExpired(o) || quoteAccepted(o)}
								<span class="mt-3 flex flex-wrap items-center gap-x-4 gap-y-2 text-sm">
									{#if showPieces}
										<span class="flex min-w-0 flex-1 basis-40 items-center gap-2">
											<span
												class="h-2 max-w-48 flex-1 overflow-hidden rounded-full bg-slate-200 dark:bg-slate-700"
												aria-hidden="true"
											>
												<span
													class="block h-full rounded-full {o.printed >= o.pieces
														? 'bg-emerald-600 dark:bg-emerald-500'
														: 'bg-accent-600 dark:bg-accent-500'}"
													style="width: {Math.min(100, (o.printed / o.pieces) * 100)}%"
												></span>
											</span>
											<span
												class="font-mono text-xs whitespace-nowrap text-slate-600 tabular-nums dark:text-slate-300"
											>
												{o.printed} of {o.pieces} printed
											</span>
										</span>
									{/if}
									{#if o.due_date}
										<span
											class={overdue(o)
												? 'rounded-full bg-red-50 px-2.5 py-0.5 font-semibold text-red-700 ring-1 ring-red-300 dark:bg-red-950/50 dark:text-red-300 dark:ring-red-800'
												: 'text-slate-600 dark:text-slate-300'}
										>
											{#if overdue(o)}<span aria-hidden="true">⚠</span> Late:{/if}
											Due {dateOnly(o.due_date)}
										</span>
									{/if}
									{#if quoteAccepted(o)}
										<span
											class="rounded-full px-2.5 py-0.5 font-semibold text-emerald-800 ring-1 ring-emerald-300 dark:text-emerald-300 dark:ring-emerald-800"
										>
											Accepted
										</span>
									{/if}
									{#if quoteExpired(o)}
										<span
											class="rounded-full px-2.5 py-0.5 font-semibold text-amber-800 ring-1 ring-amber-300 dark:text-amber-300 dark:ring-amber-800"
										>
											<span aria-hidden="true">⚠</span> Quote expired {dateOnly(
												o.valid_until ?? null
											)}
										</span>
									{/if}
									{#if paymentLate(o)}
										<span
											class="rounded-full bg-red-50 px-2.5 py-0.5 font-semibold text-red-700 ring-1 ring-red-300 dark:bg-red-950/50 dark:text-red-300 dark:ring-red-800"
										>
											<span aria-hidden="true">⚠</span> Payment late: Pay by {dateOnly(
												o.payment_due_on ?? null
											)}
										</span>
									{/if}
								</span>
							{/if}
						</span>
						<span
							class="ml-auto self-center text-right font-mono text-xl font-semibold tracking-tight tabular-nums sm:text-2xl"
						>
							{money(o.total, o.currency)}
						</span>
					</a>
					{#if canWorkShop()}
						<div class="mt-1 flex flex-wrap items-center gap-x-4 gap-y-1 px-3 text-sm" data-write>
							<label class="flex items-center gap-1.5">
								<input
									type="checkbox"
									checked={selected.includes(o.id)}
									onchange={() => toggle(o.id)}
									aria-label="Select {orderName(o)}"
								/>
							</label>
							{#if step?.status === 'shipped'}
								<a href={resolve('/shop/orders/[id]', { id: o.id })} class="link-action">Ship…</a>
							{:else if step}
								<button
									type="button"
									class="link-action"
									disabled={busy}
									onclick={() => moveOn([o])}
								>
									{step.label}
								</button>
							{/if}
							{#if left && o.status !== 'quote'}
								<button
									type="button"
									class="link-action"
									disabled={busy}
									onclick={() => queueFor(lines)}
								>
									Queue {left}
								</button>
							{/if}
						</div>
					{/if}
				</li>
			{/each}
		</ul>
		{#if list.next}
			<LoadMore
				class="mt-4"
				shown={shown.length}
				total={list.total}
				noun="orders"
				loading={list.loadingMore}
				error={list.moreError}
				onmore={() => list.more()}
			/>
		{/if}
	{/if}
{/if}

{#if canWorkShop()}
	<OrderImportDialog bind:open={importing} onimported={refresh} />
	<AddTracking
		bind:open={addingTracking}
		onready={(orders, labels) => (labelled = { orders, labels })}
	/>
{/if}
