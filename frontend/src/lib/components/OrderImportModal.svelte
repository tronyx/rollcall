<script lang="ts">
	import { api, ApiError } from '#lib/api/client.ts';
	import type { Finish, Location, Material, OrderItem, Spool } from '#lib/api/types.ts';
	import { FINISHES, materialCode } from '#lib/util/finish.ts';
	import MaterialPicker from './MaterialPicker.svelte';
	import { inTreeOrder, locationLabel, placeable, roomNote } from '#lib/util/locations.ts';

	let {
		open = $bindable(false),
		materials,
		locations,
		onCreated
	}: {
		open: boolean;
		materials: Material[];
		locations: Location[];
		onCreated: (s: Spool) => void;
	} = $props();

	type Row = {
		include: boolean;
		line: string;
		brand_name: string;
		material_code: string;
		color_name: string;
		color_hex: string;
		hexKnown: boolean;
		finish: Finish | null;
		weight_g: number;
		diameter_mm: number;
		quantity: number;
		unit_price: number | null;
		currency: string;
		error: string | null;
		added: boolean;
	};

	let dialog = $state<HTMLDialogElement>();
	let text = $state('');
	let rows = $state<Row[] | null>(null);
	let locationId = $state('');
	let purchaseDate = $state(new Date().toISOString().slice(0, 10));
	let reading = $state(false);
	let saving = $state(false);
	let error = $state<string | null>(null);

	$effect(() => {
		if (!dialog) return;
		if (open && !dialog.open) dialog.showModal();
		if (!open && dialog.open) dialog.close();
	});

	function close() {
		open = false;
		text = '';
		rows = null;
		error = null;
	}

	function toRow(i: OrderItem): Row {
		// A material that isn't in the list yet is added with the spool.
		const code = (i.material_code && materialCode(i.material_code)) || 'PLA';
		return {
			include: true,
			line: i.line,
			brand_name: i.brand_name ?? '',
			material_code: code,
			color_name: i.color_name ?? '',
			color_hex: i.color_hex ?? '#888888',
			hexKnown: i.color_hex != null,
			finish: i.finish,
			weight_g: i.weight_g ?? 1000,
			diameter_mm: i.diameter_mm ?? 1.75,
			quantity: i.quantity,
			unit_price: i.unit_price,
			currency: i.currency ?? '',
			error: null,
			added: false
		};
	}

	async function read(e: SubmitEvent) {
		e.preventDefault();
		if (!text.trim()) return;
		reading = true;
		error = null;
		try {
			const { items } = await api.parseOrder(text);
			if (!items.length) {
				error =
					"No filament found in that text. Paste the part of the email that lists what you bought, with each item's name.";
				return;
			}
			rows = items.map(toRow);
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not read the order.';
		} finally {
			reading = false;
		}
	}

	const chosen = $derived((rows ?? []).filter((r) => r.include && !r.added));
	const spoolCount = $derived(chosen.reduce((n, r) => n + (Number(r.quantity) || 0), 0));

	/** Adds each chosen row as one entry of `quantity` spools. */
	async function add() {
		if (!rows) return;
		saving = true;
		error = null;
		for (const r of rows) {
			if (!r.include || r.added) continue;
			r.error = null;
			if (!r.brand_name.trim() || !r.color_name.trim()) {
				r.error = 'Needs a brand and a color.';
				continue;
			}
			const count = Math.max(1, Math.min(999, Math.floor(Number(r.quantity) || 1)));
			const weight = Number(r.weight_g) || 1000;
			try {
				const spool = await api.createSpool({
					filament: {
						brand_name: r.brand_name.trim(),
						material_code: r.material_code,
						product_name: null,
						color_name: r.color_name.trim(),
						color_hex: r.hexKnown ? r.color_hex : null,
						// Left out, the server goes by the color's name.
						...(r.finish && { finish: r.finish }),
						diameter_mm: Number(r.diameter_mm) || 1.75,
						nominal_weight_g: weight,
						nozzle_temp_min_c: null,
						nozzle_temp_max_c: null,
						bed_temp_min_c: null,
						bed_temp_max_c: null,
						print_speed_min_mm_s: null,
						print_speed_max_mm_s: null,
						drying_temp_c: null,
						drying_time_min: null,
						source_url: null,
						image_url: null,
						spec_source: 'manual'
					},
					initial_weight_g: weight * count,
					spool_count: count,
					status: 'sealed',
					purchase_price:
						r.unit_price != null && String(r.unit_price).trim() !== ''
							? Math.round(Number(r.unit_price) * count * 100) / 100
							: null,
					currency: r.currency.trim().toUpperCase() || null,
					purchase_date: purchaseDate || null,
					location_id: locationId || null,
					notes: `From an order: ${r.line}`.slice(0, 1000)
				});
				r.added = true;
				onCreated(spool);
			} catch (err) {
				r.error = err instanceof ApiError ? err.message : 'Could not add it.';
			}
		}
		saving = false;
		if (rows.every((r) => r.added || !r.include)) close();
	}

	const input =
		'w-full rounded-lg border-0 bg-white px-2 py-1.5 text-sm shadow-sm ring-1 ring-slate-300 focus:ring-2 focus:ring-orange-500 dark:bg-slate-800 dark:ring-slate-700';
	const label = 'block text-xs font-medium text-slate-600 dark:text-slate-300';
</script>

<dialog
	bind:this={dialog}
	onclose={close}
	class="m-0 mt-auto max-h-[92dvh] w-full max-w-none overflow-y-auto rounded-t-2xl bg-slate-50 p-0 text-slate-900 shadow-2xl backdrop:bg-black/50 sm:m-auto sm:max-w-3xl sm:rounded-2xl dark:bg-slate-900 dark:text-slate-100"
	aria-labelledby="order-import-title"
>
	<div
		class="sticky top-0 z-10 flex items-center justify-between border-b border-slate-200 bg-slate-50/95 px-4 py-3 backdrop-blur dark:border-slate-800 dark:bg-slate-900/95"
	>
		<h2 id="order-import-title" class="text-lg font-semibold">
			{rows ? 'Check and add' : 'Add spools from an order'}
		</h2>
		<button
			type="button"
			onclick={close}
			class="-my-1 flex size-11 items-center justify-center rounded-lg text-2xl leading-none text-slate-500 hover:bg-slate-100 dark:text-slate-400 dark:hover:bg-slate-800"
			aria-label="Close"
		>
			×
		</button>
	</div>

	{#if !rows}
		<form class="space-y-3 p-4" onsubmit={read}>
			<label class="block">
				<span class={label}>Order confirmation email or receipt</span>
				<textarea
					bind:value={text}
					rows="10"
					required
					placeholder="Paste the email's text: the items you bought, with their quantities and prices."
					class="{input} mt-1 font-mono text-xs"></textarea>
			</label>
			<p class="text-xs text-slate-500 dark:text-slate-400">
				Rollcall reads each line that names a filament material (PLA, PETG and so on), with the
				brand, color, weight, quantity and price it finds. Nothing is sent anywhere else, and you
				check each one before it's added.
			</p>
			{#if error}<p class="text-sm text-red-600 dark:text-red-400" role="alert">{error}</p>{/if}
			<div class="flex justify-end">
				<button
					type="submit"
					disabled={reading}
					class="rounded-lg bg-orange-700 px-4 py-2.5 font-semibold text-white disabled:opacity-60"
				>
					{reading ? 'Reading…' : 'Read the order'}
				</button>
			</div>
		</form>
	{:else}
		<div class="space-y-3 p-4">
			<ul class="space-y-3">
				{#each rows as r, i (i)}
					<li
						class="rounded-xl bg-white p-3 ring-1 ring-slate-200 dark:bg-slate-800 dark:ring-slate-700 {r.include
							? ''
							: 'opacity-60'}"
					>
						<label class="flex items-start gap-2 text-xs text-slate-500 dark:text-slate-400">
							<input
								type="checkbox"
								bind:checked={r.include}
								disabled={r.added}
								class="mt-0.5 size-4 accent-orange-600"
							/>
							<span class="min-w-0 break-words">{r.line}</span>
						</label>
						<div class="mt-2 grid grid-cols-2 gap-2 sm:grid-cols-6">
							<label class="col-span-2 sm:col-span-2">
								<span class={label}>Brand</span>
								<input bind:value={r.brand_name} class={input} disabled={r.added} />
							</label>
							<label>
								<span class={label}>Material</span>
								<MaterialPicker
									bind:value={r.material_code}
									{materials}
									{input}
									disabled={r.added}
								/>
							</label>
							<label class="col-span-2 sm:col-span-2">
								<span class={label}>Color</span>
								<span class="flex gap-1">
									<input
										type="color"
										bind:value={r.color_hex}
										oninput={() => (r.hexKnown = true)}
										class="h-8 w-9 shrink-0 cursor-pointer rounded border-0 bg-transparent p-0"
										aria-label="Color of {r.color_name || 'this filament'}"
										disabled={r.added}
									/>
									<input bind:value={r.color_name} class={input} disabled={r.added} />
								</span>
							</label>
							<label>
								<span class={label}>Spools</span>
								<input
									type="number"
									min="1"
									max="999"
									step="1"
									bind:value={r.quantity}
									class={input}
									disabled={r.added}
								/>
							</label>
							<label>
								<span class={label}>Each (g)</span>
								<input
									type="number"
									min="1"
									step="any"
									bind:value={r.weight_g}
									class={input}
									disabled={r.added}
								/>
							</label>
							<label>
								<span class={label}>Price each</span>
								<input
									type="number"
									min="0"
									step="0.01"
									bind:value={r.unit_price}
									class={input}
									disabled={r.added}
								/>
							</label>
							<label>
								<span class={label}>Currency</span>
								<input
									bind:value={r.currency}
									maxlength="3"
									placeholder="Default"
									class="{input} uppercase"
									disabled={r.added}
								/>
							</label>
							<label class="sm:col-span-2">
								<span class={label}>Finish</span>
								<select
									class={input}
									value={r.finish ?? ''}
									onchange={(e) => (r.finish = (e.currentTarget.value || null) as Finish | null)}
									disabled={r.added}
								>
									<option value="">From the name</option>
									{#each FINISHES as f (f.value)}<option value={f.value}>{f.label}</option>{/each}
								</select>
							</label>
						</div>
						{#if r.added}
							<p class="mt-2 text-sm text-emerald-700 dark:text-emerald-400">✓ Added</p>
						{:else if r.error}
							<p class="mt-2 text-sm text-red-600 dark:text-red-400" role="alert">{r.error}</p>
						{/if}
					</li>
				{/each}
			</ul>
			<div class="grid grid-cols-2 gap-2">
				<label>
					<span class={label}>Put them in</span>
					<select bind:value={locationId} class={input}>
						<option value="">No location</option>
						{#each inTreeOrder(placeable(locations)) as { location: l } (l.id)}<option value={l.id}>
								{locationLabel(l, locations)}{roomNote(l)}
							</option>{/each}
					</select>
				</label>
				<label>
					<span class={label}>Bought on</span>
					<input type="date" bind:value={purchaseDate} class={input} />
				</label>
			</div>
			{#if error}<p class="text-sm text-red-600 dark:text-red-400" role="alert">{error}</p>{/if}
			<div class="flex flex-col gap-2 sm:flex-row-reverse">
				<button
					type="button"
					disabled={saving || !chosen.length}
					onclick={add}
					class="rounded-lg bg-orange-700 px-4 py-2.5 font-semibold text-white disabled:opacity-60"
				>
					{saving
						? 'Adding…'
						: `Add ${spoolCount} ${spoolCount === 1 ? 'spool' : 'spools'} as sealed`}
				</button>
				<button
					type="button"
					class="rounded-lg px-4 py-2.5 font-medium text-slate-700 ring-1 ring-slate-300 dark:text-slate-200 dark:ring-slate-700"
					onclick={() => (rows = null)}
				>
					Back
				</button>
			</div>
		</div>
	{/if}
</dialog>
