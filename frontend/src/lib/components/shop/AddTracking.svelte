<script lang="ts">
	// Reads the files Pirate Ship exports after the labels are bought, finds
	// the order each label is for, and hands them to the shipping page.
	// Labels that fit no order for certain are asked about here first.
	import Modal from '#lib/components/Modal.svelte';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { Order } from '#lib/api/types.ts';
	import {
		matchLabels,
		readLabels,
		toShip,
		type Label,
		type Matched,
		type Shipment
	} from '#lib/util/labels.ts';
	import { orderName } from '#lib/util/orders.ts';

	let {
		open = $bindable(false),
		onready
	}: {
		open: boolean;
		/** The orders to ship, and what their labels fill in. */
		onready: (orders: Order[], labels: Record<string, Shipment>) => void;
	} = $props();

	let fileInput = $state<HTMLInputElement | null>(null);
	let matched = $state.raw<Matched | null>(null);
	/** The order picked for each label asked about, by tracking number. */
	let picked = $state<Record<string, string>>({});
	let busy = $state(false);
	let error = $state<string | null>(null);

	const going = $derived.by(() => {
		if (!matched) return toShip([]);
		const chosen = matched.ask.flatMap(({ label }) => {
			const order = matched!.open.find((o) => o.id === picked[label.tracking]);
			return order ? [{ order, label }] : [];
		});
		return toShip([...matched.found, ...chosen]);
	});
	const count = $derived(going.orders.length);

	async function choose(files: File[]) {
		matched = null;
		picked = {};
		error = null;
		if (!files.length) return;
		busy = true;
		try {
			const labels: Label[] = [];
			for (const f of files) {
				try {
					labels.push(...(await readLabels(f)));
				} catch (e) {
					throw new Error(`${f.name}: ${e instanceof Error ? e.message : ''}`, { cause: e });
				}
			}
			if (!labels.length) throw new Error('There are no labels in it.');
			matched = matchLabels(labels, await api.orders({ status: 'ready,shipped,completed' }));
			// Nothing to ask or say: straight on to the shipping page.
			if (count && !matched.ask.length && !matched.done.length && !matched.bad.length) go();
		} catch (e) {
			error = e instanceof ApiError || e instanceof Error ? e.message : 'That didn’t work.';
		} finally {
			busy = false;
		}
	}

	function go() {
		const { orders, labels } = going;
		close();
		onready(orders, labels);
	}

	function close() {
		open = false;
		matched = null;
		picked = {};
		error = null;
		if (fileInput) fileInput.value = '';
	}

	const who = (l: Label) => [l.name || 'No name', l.zip].filter(Boolean).join(', ');
	/** Every order ready to ship, the ones that fit first. */
	const choices = (fits: Order[]) => [
		...fits,
		...(matched?.open ?? []).filter((o) => !fits.includes(o))
	];
</script>

<Modal bind:open title="Add tracking from Pirate Ship" width="xl" onclose={close}>
	<label class="block">
		<span class="field-label">Files from Pirate Ship</span>
		<input
			bind:this={fileInput}
			type="file"
			multiple
			accept=".xlsx,.csv,text/csv,application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
			disabled={busy}
			onchange={(e) => choose([...(e.currentTarget.files ?? [])])}
			class="mt-1 block w-full text-sm file:mr-3 file:rounded-lg file:border-0 file:bg-white file:px-3 file:py-1.5 file:text-sm file:font-medium file:ring-1 file:ring-line-strong dark:file:bg-slate-800 dark:file:text-slate-100"
		/>
	</label>
	<p class="mt-2 text-xs text-slate-500 dark:text-slate-400">
		The export of the labels you bought, as Excel or CSV. You can pick several. Rollcall finds each
		label's order by its number, or by name and ZIP code. Nothing is saved until you mark the orders
		shipped.
	</p>
	{#if error}<p class="mt-3 text-sm text-red-700 dark:text-red-400" role="alert">{error}</p>{/if}
	{#if matched}
		<div class="mt-4 space-y-4 text-sm">
			{#if matched.found.length}
				<section>
					<h3 class="font-semibold">Found</h3>
					<ul>
						{#each matched.found as f (f.label.tracking)}
							<li>{orderName(f.order)} · {who(f.label)} · {f.label.tracking}</li>
						{/each}
					</ul>
				</section>
			{/if}
			{#if matched.ask.length}
				<section>
					<h3 class="font-semibold">Which order are these for?</h3>
					<ul class="divide-y divide-slate-200 dark:divide-line-soft">
						{#each matched.ask as a (a.label.tracking)}
							<li class="py-2">
								<p>{who(a.label)} · {a.label.tracking}</p>
								<p class="text-slate-600 dark:text-slate-300">{a.why}</p>
								{#if matched.open.length}
									<select
										class="field mt-1 w-full"
										aria-label="Order for {who(a.label)}, {a.label.tracking}"
										bind:value={picked[a.label.tracking]}
									>
										<option value={undefined}>Leave it out</option>
										{#each choices(a.fits) as o (o.id)}
											<option value={o.id}>
												{orderName(o)}{o.customer_name ? ` · ${o.customer_name}` : ''}
											</option>
										{/each}
									</select>
								{/if}
							</li>
						{/each}
					</ul>
				</section>
			{/if}
			{#if matched.done.length}
				<section>
					<h3 class="font-semibold">Shipped already</h3>
					<ul>
						{#each matched.done as f (f.label.tracking)}
							<li>{orderName(f.order)} · {who(f.label)} · {f.label.tracking}</li>
						{/each}
					</ul>
				</section>
			{/if}
			{#if matched.bad.length}
				<section>
					<h3 class="font-semibold">Left out</h3>
					<ul>
						{#each matched.bad as l, i (i)}<li>{who(l)}: {l.problem}.</li>{/each}
					</ul>
				</section>
			{/if}
		</div>
	{/if}
	<div class="mt-4 flex gap-2">
		<button type="button" class="btn-primary" disabled={busy || !count} onclick={go}>
			{count ? `Go on with ${count} ${count === 1 ? 'order' : 'orders'}` : 'Go on'}
		</button>
		<button type="button" class="btn-outline" onclick={close}>Cancel</button>
	</div>
</Modal>
