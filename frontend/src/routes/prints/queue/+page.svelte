<script lang="ts">
	import { changed, unsaved } from '#lib/state/unsaved.svelte.ts';
	import { resolve } from '$app/paths';
	import { onMount } from 'svelte';
	import { api, ApiError, serverUrl } from '#lib/api/client.ts';
	import type { LibraryModel, Order, Printer, QueueEntry } from '#lib/api/types.ts';
	import ColorSwatch from '#lib/components/ColorSwatch.svelte';
	import PageTitle from '#lib/components/PageTitle.svelte';
	import { onLiveChange } from '#lib/state/live.ts';
	import { prefs } from '#lib/state/prefs.svelte.ts';
	import { duration } from '#lib/util/format.ts';
	import { OPEN_STATUSES, orderName } from '#lib/util/orders.ts';
	import { moved, needLine, orderLinesToQueue, timeLeft } from '#lib/util/queue.ts';
	import Help from '#lib/components/Help.svelte';
	const uid = $props.id();

	let queue = $state<QueueEntry[]>([]);
	let models = $state<LibraryModel[]>([]);
	let printers = $state<Printer[]>([]);
	let orders = $state<Order[]>([]);
	let loaded = $state(false);
	let error = $state<string | null>(null);
	let busy = $state(false);

	// Adding a model.
	let modelId = $state('');
	let copies = $state(1);
	let plate = $state<number | null>(null);
	let printerId = $state('');
	let note = $state('');

	// The entry being changed, and its fields.
	let editing = $state<string | null>(null);
	let form = $state({
		copies: 1,
		plate: null as number | null,
		printer: '',
		note: '',
		byHand: 0,
		piecesEach: 1
	});

	const toGo = $derived(queue.filter((e) => e.done < e.copies));
	const done = $derived(queue.filter((e) => e.done >= e.copies));
	const fromOrders = $derived(prefs.orders ? orderLinesToQueue(orders, queue) : []);
	// The order items to queue, model by model, so one run can serve several.
	const byModel = $derived.by(() => {
		const groups: { model_id: string; model_name: string | null; lines: typeof fromOrders }[] = [];
		for (const l of fromOrders) {
			const g = groups.find((g) => g.model_id === l.model_id);
			if (g) g.lines.push(l);
			else groups.push({ model_id: l.model_id, model_name: l.model_name, lines: [l] });
		}
		return groups;
	});

	/** Queues order items of one model as one entry, its copies worked out
	 * from the pieces a copy makes. */
	function queueFor(model_id: string, lines: typeof fromOrders) {
		act(() =>
			api.addToQueue({
				model_id,
				for_items: lines.map((l) => ({ order_item_id: l.line_id, pieces: l.left }))
			})
		);
	}
	const hoursLeft = $derived(
		toGo.map(timeLeft).reduce<number | null>((a, t) => (t == null ? a : (a ?? 0) + t), null)
	);

	async function load() {
		try {
			queue = await api.queue();
			error = null;
		} catch (e) {
			error = e instanceof ApiError ? e.message : 'Could not load the queue.';
		} finally {
			loaded = true;
		}
	}

	onMount(() => {
		load();
		api
			.models()
			.then((m) => (models = m))
			.catch(() => {});
		api
			.printers()
			.then((p) => (printers = p))
			.catch(() => {});
		return onLiveChange(['prints', 'spools', 'models', 'queue'], () => {
			if (!busy && !editing) load();
		});
	});

	// Open orders' items to queue, with the Shop on. Whether it is may only
	// be known after the page opens, as when it's opened from its address.
	function loadOrders() {
		api
			.orders({ status: OPEN_STATUSES.join(',') })
			.then((o) => (orders = o))
			.catch(() => {});
	}
	$effect(() => {
		if (!prefs.orders) return;
		loadOrders();
		return onLiveChange(['orders'], loadOrders);
	});

	async function act(fn: () => Promise<unknown>) {
		busy = true;
		error = null;
		try {
			await fn();
			await load();
		} catch (e) {
			error = e instanceof ApiError ? e.message : 'That did not work.';
		} finally {
			busy = false;
		}
	}

	// The printer stays picked after adding, for the next entry, so it
	// isn't counted.
	unsaved(
		() => !!modelId || Number(copies) !== 1 || plate != null || !!note.trim(),
		'the new queue entry'
	);
	// The entry as its form opened, to tell whether anything's changed.
	let opened: unknown = null;
	unsaved(() => editing !== null && changed(form, opened), 'the queue entry');

	function add(e: SubmitEvent) {
		e.preventDefault();
		if (!modelId) return;
		act(async () => {
			await api.addToQueue({
				model_id: modelId,
				copies: Math.max(1, Math.round(Number(copies) || 1)),
				plate: Number(plate) > 0 ? Math.round(Number(plate)) : null,
				printer_id: printerId || null,
				note: note.trim() || null
			});
			modelId = '';
			copies = 1;
			plate = null;
			note = '';
		});
	}

	function startEdit(e: QueueEntry) {
		editing = e.id;
		form = {
			copies: e.copies,
			plate: e.plate,
			printer: e.printer_id ?? '',
			note: e.note ?? '',
			byHand: e.done_by_hand,
			piecesEach: e.pieces_each
		};
		opened = $state.snapshot(form);
	}

	function save(ev: SubmitEvent, e: QueueEntry) {
		ev.preventDefault();
		const c = Math.max(1, Math.round(Number(form.copies) || 1));
		act(async () => {
			await api.updateQueueEntry(e.id, {
				copies: c,
				plate: Number(form.plate) > 0 ? Math.round(Number(form.plate)) : null,
				printer_id: form.printer || null,
				note: form.note.trim() || null,
				done_by_hand: Math.min(c, Math.max(0, Math.round(Number(form.byHand) || 0))),
				pieces_each: Math.min(1000, Math.max(1, Math.round(Number(form.piecesEach) || 1)))
			});
			editing = null;
		});
	}

	function move(id: string, by: -1 | 1) {
		const ids = moved(
			queue.map((e) => e.id),
			id,
			by
		);
		act(() => api.reorderQueue(ids));
	}

	function clearDone() {
		act(() => Promise.all(done.map((e) => api.removeFromQueue(e.id))));
	}

	const chip = 'rounded-full px-2 py-0.5 text-xs font-semibold';
</script>

<svelte:head>
	<title>Print queue · Rollcall</title>
</svelte:head>

<header class="mb-4 flex flex-wrap items-end justify-between gap-3">
	<div>
		<a href={resolve('/prints')} class="link-action text-sm">← Prints</a>
		<PageTitle eyebrow="Prints" title="Queue" />
		<p class="mt-1 text-sm text-slate-600 dark:text-slate-400">
			{#if toGo.length}
				{toGo.length} to print{hoursLeft
					? `, about ${duration(hoursLeft)} by the slicer's estimates`
					: ''}.
			{:else}
				What to print next, in your order.
			{/if}
			Prints of a model tick off its copies by themselves.
		</p>
	</div>
	{#if done.length}
		<button
			type="button"
			data-write
			class="btn-outline px-4 py-2 font-semibold"
			disabled={busy}
			onclick={clearDone}
		>
			Clear {done.length} done
		</button>
	{/if}
</header>

{#if error}<p class="mb-3 text-sm text-red-600 dark:text-red-400" role="alert">{error}</p>{/if}

<form class="card mb-6 grid gap-3 p-4 sm:grid-cols-6" data-write onsubmit={add}>
	<label class="sm:col-span-2">
		<span class="field-label">Model</span>
		<select class="field mt-1 w-full" bind:value={modelId} required>
			<option value="" disabled>Pick a model…</option>
			{#each models as m (m.id)}
				<option value={m.id}>{m.name}</option>
			{/each}
		</select>
	</label>
	<label>
		<span class="field-label">Copies</span>
		<input
			type="number"
			min="1"
			max="1000"
			step="1"
			class="field mt-1 w-full"
			bind:value={copies}
		/>
	</label>
	<label>
		<span class="field-label">Plate</span>
		<input
			type="number"
			min="1"
			step="1"
			class="field mt-1 w-full"
			bind:value={plate}
			placeholder="All"
		/>
	</label>
	<label class="sm:col-span-2">
		<span class="field-label">Printer</span>
		<select class="field mt-1 w-full" bind:value={printerId}>
			<option value="">Any printer</option>
			{#each printers as p (p.id)}
				<option value={p.id}>{p.name}</option>
			{/each}
		</select>
	</label>
	<label class="sm:col-span-5">
		<span class="field-label">Note</span>
		<input
			class="field mt-1 w-full"
			maxlength="500"
			bind:value={note}
			placeholder="Like: in silk gold"
		/>
	</label>
	<button type="submit" class="btn-primary self-end" disabled={busy || !modelId}>
		Add to queue
	</button>
</form>

{#if !loaded}
	<p class="py-12 text-center text-slate-500 dark:text-slate-400">Loading…</p>
{:else if !queue.length}
	<p class="card p-6 text-center text-slate-600 dark:text-slate-400">
		Nothing queued.
		<span data-write>Add a model above, or with <strong>Add to queue</strong> on its page.</span>
	</p>
{:else}
	<ol class="space-y-3">
		{#each queue as e, i (e.id)}
			{@const finished = e.done >= e.copies}
			<li class="card p-4 {finished ? 'opacity-70' : ''}">
				<div class="flex flex-wrap items-start gap-3">
					<span class="w-6 pt-1 text-right text-sm font-semibold text-slate-500 tabular-nums">
						{i + 1}
					</span>
					{#if e.thumbnail_url}
						<img
							src={serverUrl(e.thumbnail_url)}
							alt=""
							class="size-14 rounded-lg bg-slate-100 object-cover dark:bg-slate-800"
						/>
					{/if}
					<div class="min-w-0 flex-1">
						<a
							href={resolve('/models/[id]', { id: e.model_id })}
							class="font-semibold hover:underline"
						>
							{e.model_name}
						</a>
						<p class="text-sm text-slate-600 dark:text-slate-400">
							{e.plate ? `Plate ${e.plate}` : 'All plates'}{e.printer_name
								? ` · on ${e.printer_name}`
								: ''}{e.seconds_each ? ` · ${duration(e.seconds_each)} each` : ''}{e.pieces_each > 1
								? ` · ${e.pieces_each} pieces a copy`
								: ''}
						</p>
						{#if e.for_items.length}
							<p class="text-sm text-slate-700 dark:text-slate-300">
								For
								{#each e.for_items as f, k (f.order_item_id)}{k ? ', ' : ''}<a
										href={resolve('/shop/orders/[id]', { id: f.order_id })}
										class="hover:underline"
									>
										{orderName(f)}
									</a>{f.customer_name ? ` · ${f.customer_name}` : ''} ({f.pieces}){/each}
							</p>
						{/if}
						{#if e.note}<p class="text-sm text-slate-700 dark:text-slate-300">{e.note}</p>{/if}
						{#if e.needs.length}
							<ul class="mt-1 flex flex-wrap gap-x-3 gap-y-1 text-sm">
								{#each e.needs as n, k (k)}
									<li
										class="flex items-center gap-1.5 {n.short_g > 0
											? 'text-red-700 dark:text-red-400'
											: 'text-slate-700 dark:text-slate-300'}"
									>
										{#if n.color_hex}<ColorSwatch hex={n.color_hex} size="xs" />{/if}
										{needLine(n)}
									</li>
								{/each}
							</ul>
						{/if}
					</div>
					<div class="flex flex-col items-end gap-1">
						<span class="text-sm font-semibold tabular-nums">{e.done} of {e.copies}</span>
						{#if finished}
							<span
								class="{chip} bg-emerald-100 text-emerald-800 dark:bg-emerald-950 dark:text-emerald-300"
							>
								Done
							</span>
						{:else if e.covered === true}
							<span
								class="{chip} bg-emerald-100 text-emerald-800 dark:bg-emerald-950 dark:text-emerald-300"
							>
								Spools cover it
							</span>
						{:else if e.covered === false}
							<span class="{chip} bg-red-100 text-red-800 dark:bg-red-950 dark:text-red-300">
								Short of filament
							</span>
						{/if}
					</div>
				</div>
				<div
					class="mt-2 h-1.5 overflow-hidden rounded-full bg-slate-200 dark:bg-slate-800"
					role="progressbar"
					aria-label="{e.model_name}: {e.done} of {e.copies} done"
					aria-valuemin={0}
					aria-valuemax={e.copies}
					aria-valuenow={e.done}
				>
					<div class="h-full bg-accent-500" style="width: {(100 * e.done) / e.copies}%"></div>
				</div>
				{#if editing === e.id}
					<form class="mt-3 grid gap-3 sm:grid-cols-6" onsubmit={(ev) => save(ev, e)}>
						<label>
							<span class="field-label">Copies</span>
							<input
								type="number"
								min="1"
								max="1000"
								class="field mt-1 w-full"
								bind:value={form.copies}
							/>
						</label>
						<label>
							<span class="field-label">Plate</span>
							<input
								type="number"
								min="1"
								class="field mt-1 w-full"
								bind:value={form.plate}
								placeholder="All"
							/>
						</label>
						<label class="sm:col-span-2">
							<span class="field-label">Printer</span>
							<select class="field mt-1 w-full" bind:value={form.printer}>
								<option value="">Any printer</option>
								{#each printers as p (p.id)}
									<option value={p.id}>{p.name}</option>
								{/each}
							</select>
						</label>
						<div class="sm:col-span-2">
							<span class="flex items-center gap-1">
								<label for="{uid}-queue-doneByHand" class="field-label">Done by hand</label>
								<Help id="queue.doneByHand" label="Done by hand" />
							</span>
							<input
								id="{uid}-queue-doneByHand"
								type="number"
								min="0"
								max={form.copies}
								class="field mt-1 w-full"
								bind:value={form.byHand}
								title="Copies printed before you queued it, or without Rollcall seeing it."
							/>
						</div>
						<label>
							<span class="field-label">Pieces a copy</span>
							<input
								type="number"
								min="1"
								max="1000"
								class="field mt-1 w-full"
								bind:value={form.piecesEach}
							/>
						</label>
						<label class="sm:col-span-3">
							<span class="field-label">Note</span>
							<input class="field mt-1 w-full" maxlength="500" bind:value={form.note} />
						</label>
						<div class="flex items-end gap-2 sm:col-span-2">
							<button type="submit" class="btn-primary" disabled={busy}>Save</button>
							<button type="button" class="btn-outline px-3 py-2" onclick={() => (editing = null)}>
								Cancel
							</button>
						</div>
					</form>
				{:else}
					<div class="mt-2 flex flex-wrap gap-3 text-sm" data-write>
						<button
							type="button"
							class="link-action"
							disabled={busy || i === 0}
							aria-label="Move {e.model_name} up"
							onclick={() => move(e.id, -1)}
						>
							↑ Up
						</button>
						<button
							type="button"
							class="link-action"
							disabled={busy || i === queue.length - 1}
							aria-label="Move {e.model_name} down"
							onclick={() => move(e.id, 1)}
						>
							↓ Down
						</button>
						<button type="button" class="link-action" onclick={() => startEdit(e)}>Change</button>
						<button
							type="button"
							class="link-action text-red-700 dark:text-red-400"
							disabled={busy}
							aria-label="Take {e.model_name} off the queue"
							onclick={() => act(() => api.removeFromQueue(e.id))}
						>
							Remove
						</button>
					</div>
				{/if}
			</li>
		{/each}
	</ol>
{/if}

{#if byModel.length}
	<section class="mt-8">
		<h2 class="stat-label mb-2">For your orders</h2>
		<ul class="card divide-y divide-slate-200 dark:divide-line-soft">
			{#each byModel as g (g.model_id)}
				<li class="p-3 text-sm">
					{#if g.lines.length > 1}
						<div class="mb-1 flex flex-wrap items-center justify-between gap-2">
							<span class="font-semibold">{g.model_name}</span>
							<button
								type="button"
								data-write
								class="link-action"
								disabled={busy}
								onclick={() => queueFor(g.model_id, g.lines)}
							>
								Queue all {g.lines.reduce((n, l) => n + l.left, 0)} together
							</button>
						</div>
					{/if}
					<ul class="space-y-1">
						{#each g.lines as l (l.line_id)}
							<li class="flex flex-wrap items-center justify-between gap-2">
								<span>
									<a
										href={resolve('/shop/orders/[id]', { id: l.order_id })}
										class="font-semibold hover:underline"
									>
										{orderName(l)}
									</a>{l.customer_name ? ` · ${l.customer_name}` : ''}: {l.description}
									<span class="text-slate-500 dark:text-slate-400">({l.left} to print)</span>
								</span>
								<button
									type="button"
									data-write
									class="link-action"
									disabled={busy}
									onclick={() => queueFor(l.model_id, [l])}
								>
									Queue {l.left}
								</button>
							</li>
						{/each}
					</ul>
				</li>
			{/each}
		</ul>
	</section>
{/if}
