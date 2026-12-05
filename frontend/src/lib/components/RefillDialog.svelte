<script lang="ts">
	// "Buy again" (or "Refill" for filament that comes without a spool): more
	// of a filament you already have, as new sealed spools. The filament, the
	// kind, the empty spool weight, the shop and the currency come from the
	// spool it starts from; only what differs from one purchase to the next
	// is asked. Several spools make one entry with a count, and where a
	// sealed entry of it is already there, the new ones can join it.
	import { api, ApiError } from '#lib/api/client.ts';
	import type { Spool } from '#lib/api/types.ts';
	import { grams } from '#lib/util/format.ts';
	import ColorSwatch from './ColorSwatch.svelte';
	import DuplicateMerge from './DuplicateMerge.svelte';
	import Modal from './Modal.svelte';
	import { autofocus } from '#lib/actions/focus.ts';

	let {
		open = $bindable(false),
		spool,
		onCreated,
		onMerged
	}: {
		open: boolean;
		/** The spool to buy again: one of yours. */
		spool: Spool | null;
		onCreated: (s: Spool) => void;
		/** The new spools went into an existing sealed entry, which is `s` now. */
		onMerged: (s: Spool) => void;
	} = $props();

	const today = () => new Date().toISOString().slice(0, 10);
	let count = $state<number | null>(1);
	let weight = $state<number | null>(null);
	let price = $state<number | null>(null);
	let date = $state(today());
	let lot = $state('');
	let saving = $state(false);
	let error = $state<string | null>(null);
	// The new entry, while asking whether it joins a sealed one already there.
	let created = $state<Spool | null>(null);
	let duplicates = $state<Spool[]>([]);

	// Each opening starts from the spool it was opened for.
	$effect(() => {
		if (!open || !spool) return;
		count = 1;
		weight = spool.spool_weight_g;
		price = null;
		date = today();
		lot = '';
		error = null;
		created = null;
		duplicates = [];
	});

	const refill = $derived(!!spool?.is_refill);
	const n = $derived(Math.max(1, Math.floor(count ?? 1) || 1));

	async function save(e: SubmitEvent) {
		e.preventDefault();
		if (!spool || !weight || weight <= 0) return;
		saving = true;
		error = null;
		try {
			const made = await api.createSpool({
				filament_id: spool.filament_id,
				status: 'sealed',
				spool_count: n,
				initial_weight_g: Math.round(weight * n * 10) / 10,
				tare_weight_g: spool.tare_weight_g,
				is_refill: spool.is_refill,
				purchase_price: price === null || Number.isNaN(price) ? null : price,
				currency: spool.currency,
				purchase_date: date || null,
				vendor: spool.vendor,
				acquisition: 'bought',
				lot_number: lot.trim() || null
			});
			const dups = await api.spoolDuplicates(made.id).catch(() => []);
			if (dups.length > 0) {
				created = made;
				duplicates = dups;
				return;
			}
			onCreated(made);
			open = false;
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not add the spool.';
		} finally {
			saving = false;
		}
	}

	function closed() {
		// Closed without choosing: the new spools stay an entry of their own.
		if (created) onCreated(created);
		created = null;
	}

	const input =
		'mt-1 w-full rounded-lg border-0 bg-white px-3 py-2 text-sm shadow-sm ring-1 ring-slate-300 focus:ring-2 focus:ring-orange-500 dark:bg-slate-800 dark:ring-slate-700';
	const label = 'block text-xs font-medium text-slate-600 dark:text-slate-300';
</script>

<Modal bind:open title={created ? 'Added' : refill ? 'Refill' : 'Buy again'} onclose={closed}>
	{#if spool}
		<div class="mb-4 flex items-center gap-3">
			<ColorSwatch
				hex={spool.color_hex}
				secondary={spool.color_hex_secondary}
				label="{spool.color_name} swatch"
			/>
			<div class="min-w-0">
				<p class="truncate font-semibold">{spool.color_name}</p>
				<p class="truncate text-sm text-slate-600 dark:text-slate-400">
					{spool.brand_name} · {spool.material_code}{spool.product_name
						? ` · ${spool.product_name}`
						: ''}
				</p>
			</div>
		</div>
		{#if created}
			<DuplicateMerge
				spool={created}
				candidates={duplicates}
				fresh
				onMerged={(merged) => {
					created = null;
					onMerged(merged);
					open = false;
				}}
				onSkip={() => (open = false)}
			/>
		{:else}
			<form onsubmit={save} class="grid grid-cols-2 gap-3">
				<label>
					<span class={label}>How many</span>
					<input
						type="number"
						inputmode="numeric"
						min="1"
						max="999"
						step="1"
						required
						bind:value={count}
						class={input}
						use:autofocus
					/>
				</label>
				<label>
					<span class={label}>Filament on each (g)</span>
					<input
						type="number"
						inputmode="decimal"
						min="1"
						step="1"
						required
						bind:value={weight}
						class={input}
					/>
				</label>
				<label>
					<span class={label}>Price{n > 1 ? `, all ${n}` : ''} ({spool.currency})</span>
					<input
						type="number"
						inputmode="decimal"
						min="0"
						step="0.01"
						bind:value={price}
						class={input}
					/>
				</label>
				<label>
					<span class={label}>Bought on</span>
					<input type="date" bind:value={date} class={input} />
				</label>
				<label class="col-span-2">
					<span class={label}>Lot number (optional)</span>
					<input type="text" bind:value={lot} class={input} autocomplete="off" />
				</label>
				<p class="col-span-2 text-xs text-slate-600 dark:text-slate-300">
					{n > 1 ? `Adds ${n} sealed spools as one entry` : 'Adds one sealed spool'} of this filament{spool.vendor
						? `, from ${spool.vendor}`
						: ''}.
					{#if refill}
						It's a refill, for the same reusable spool{spool.tare_weight_g != null
							? ` (${grams(spool.tare_weight_g)} empty)`
							: ''}.
					{:else if spool.tare_weight_g != null}
						The empty spool weighs {grams(spool.tare_weight_g)}, as before.
					{/if}
					{#if spool.status === 'empty' || spool.status === 'archived'}
						The used-up one stays as it is, with its history.
					{/if}
				</p>
				{#if error}<p class="col-span-2 text-sm text-red-600 dark:text-red-400" role="alert">
						{error}
					</p>{/if}
				<div class="col-span-2 flex justify-end gap-2">
					<button
						type="button"
						onclick={() => (open = false)}
						class="rounded-lg px-4 py-2 text-sm font-semibold ring-1 ring-slate-300 dark:ring-slate-700"
					>
						Cancel
					</button>
					<button
						type="submit"
						disabled={saving}
						class="rounded-lg bg-orange-700 px-4 py-2 text-sm font-semibold text-white hover:bg-orange-800 disabled:opacity-50"
					>
						{saving ? 'Adding…' : n > 1 ? `Add ${n} spools` : 'Add spool'}
					</button>
				</div>
			</form>
		{/if}
	{/if}
</Modal>
