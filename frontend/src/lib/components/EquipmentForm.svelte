<script lang="ts">
	import { changed, unsaved } from '#lib/state/unsaved.svelte.ts';
	import ConfirmInline from '#lib/components/ConfirmInline.svelte';
	import { api, ApiError } from '#lib/api/client.ts';
	import type {
		AcquisitionKind,
		Brand,
		Equipment,
		EquipmentCategory,
		Printer
	} from '#lib/api/types.ts';
	import AcquisitionFields from '#lib/components/AcquisitionFields.svelte';
	import { KIND_SUGGESTIONS, partKind } from '#lib/util/equipment.ts';
	import { isDryer } from '#lib/util/care.ts';
	import { untrack } from 'svelte';
	import Help from './Help.svelte';
	const uid = $props.id();

	let {
		item = null,
		category = 'equipment',
		printerId = '',
		brands,
		printers,
		defaultCurrency,
		onSaved,
		onDeleted,
		onCancel
	}: {
		/** The item to edit, or null to add one. */
		item?: Equipment | null;
		/** For a new item: the starting category and printer. */
		category?: EquipmentCategory;
		printerId?: string;
		brands: Brand[];
		printers: Printer[];
		defaultCurrency: string;
		onSaved: (e: Equipment) => void;
		onDeleted: (id: string) => void;
		onCancel: () => void;
	} = $props();

	const start = untrack(() => (item ? ($state.snapshot(item) as Equipment) : null));
	let form = $state({
		category: start?.category ?? untrack(() => category),
		kind: start?.kind ?? '',
		name: start?.name ?? '',
		brand_name: start?.brand_name ?? '',
		model: start?.model ?? '',
		printer_id: start?.printer_id ?? untrack(() => printerId),
		installed: start?.installed ?? false,
		nozzle_diameter_mm: (start?.nozzle_diameter_mm ?? null) as number | null,
		plate_surface: start?.plate_surface ?? '',
		/** '' not said, 'yes' hardened, 'no' brass or other soft metal. */
		nozzle_hardened: (start?.nozzle_hardened == null
			? ''
			: start.nozzle_hardened
				? 'yes'
				: 'no') as '' | 'yes' | 'no',
		quantity: (start?.quantity ?? 1) as number | null,
		keep_at_least: (start?.keep_at_least ?? null) as number | null,
		retired: start?.retired ?? false,
		acquisition: (start?.acquisition ?? 'bought') as AcquisitionKind,
		acquired_on: start?.acquired_on ?? '',
		acquired_from: start?.acquired_from ?? '',
		price: start?.price ?? null,
		currency: start?.currency ?? untrack(() => defaultCurrency),
		discounted: start?.discounted ?? false,
		discount_note: start?.discount_note ?? '',
		notes: start?.notes ?? ''
	});
	// What the form opened with, to tell whether anything's changed.
	const opened = $state.snapshot(form);
	let done = false;
	unsaved(() => !done && changed(form, opened), start ? 'this item' : 'the new item');
	let saving = $state(false);
	let error = $state<string | null>(null);
	let confirmDelete = $state(false);

	// A nozzle has a size and a plate has a surface; other things have neither.
	const part = $derived(partKind(form));
	const onPrinter = $derived(printers.find((p) => p.id === form.printer_id) ?? null);

	const blank = (v: string) => (v.trim() === '' ? null : v.trim());
	const num = (v: number | null | undefined) =>
		v === null || v === undefined || Number.isNaN(v) ? null : v;

	async function save(e: SubmitEvent) {
		e.preventDefault();
		if (!form.name.trim()) {
			error = 'Give it a name.';
			return;
		}
		saving = true;
		error = null;
		const body = {
			category: form.category,
			kind: blank(form.kind),
			name: form.name.trim(),
			brand_name: blank(form.brand_name),
			printer_id: form.printer_id || null,
			installed: !!form.printer_id && form.installed,
			// A field that isn't showing keeps what was saved, so a typo in the kind loses nothing.
			nozzle_diameter_mm:
				part === 'nozzle' ? num(form.nozzle_diameter_mm) : (item?.nozzle_diameter_mm ?? null),
			plate_surface: part === 'plate' ? blank(form.plate_surface) : (item?.plate_surface ?? null),
			nozzle_hardened:
				part === 'nozzle'
					? form.nozzle_hardened === ''
						? null
						: form.nozzle_hardened === 'yes'
					: (item?.nozzle_hardened ?? null),
			model: blank(form.model),
			quantity: num(form.quantity) ?? 1,
			keep_at_least: num(form.keep_at_least),
			retired: form.retired,
			acquisition: form.acquisition,
			acquired_on: form.acquired_on || null,
			acquired_from: blank(form.acquired_from),
			price: num(form.price),
			currency: blank(form.currency),
			discounted: form.discounted,
			discount_note: form.discounted ? blank(form.discount_note) : null,
			notes: blank(form.notes)
		};
		try {
			const saved = item
				? await api.updateEquipment(item.id, body)
				: await api.createEquipment(body);
			done = true;
			onSaved(saved);
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not save.';
		} finally {
			saving = false;
		}
	}

	async function remove() {
		if (!item) return;
		try {
			await api.deleteEquipment(item.id);
			done = true;
			onDeleted(item.id);
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not delete.';
		}
	}
</script>

<form onsubmit={save} class="grid grid-cols-2 gap-3">
	<label>
		<span class="field-label">Type</span>
		<select bind:value={form.category} class="field mt-1 w-full">
			<option value="equipment">Equipment</option>
			<option value="accessory">Accessory</option>
		</select>
	</label>
	<label>
		<span class="field-label">Kind</span>
		<input
			type="text"
			list="kind-suggestions"
			bind:value={form.kind}
			placeholder={KIND_SUGGESTIONS[form.category][0]}
			class="field mt-1 w-full"
		/>
		<datalist id="kind-suggestions">
			{#each KIND_SUGGESTIONS[form.category] as k (k)}<option value={k}></option>{/each}
		</datalist>
	</label>
	<label class="col-span-2">
		<span class="field-label">Name *</span>
		<input
			type="text"
			bind:value={form.name}
			placeholder="Hardened steel nozzle 0.4 mm"
			class="field mt-1 w-full"
			required
		/>
	</label>
	{#if isDryer({ kind: form.kind, name: form.name })}
		<p class="col-span-2 -mt-1 text-xs text-slate-600 dark:text-slate-400">
			Dryers have their own list: use + Add dryer above, to give it slots.
		</p>
	{/if}
	<label>
		<span class="field-label">Brand</span>
		<input
			type="text"
			list="brand-suggestions"
			bind:value={form.brand_name}
			class="field mt-1 w-full"
		/>
		<datalist id="brand-suggestions">
			{#each brands as b (b.id)}<option value={b.name}></option>{/each}
		</datalist>
	</label>
	<label>
		<span class="field-label">Model or part number</span>
		<input type="text" bind:value={form.model} class="field mt-1 w-full" />
	</label>
	<label class="col-span-2">
		<span class="field-label">Printer</span>
		<select bind:value={form.printer_id} class="field mt-1 w-full">
			<option value="">Any printer, or none</option>
			{#each printers as p (p.id)}<option value={p.id}>{p.name}</option>{/each}
		</select>
	</label>
	{#if onPrinter}
		<fieldset aria-labelledby="{uid}-equipment-where" class="col-span-2">
			<legend class="field-label">
				<span class="inline-flex items-center gap-1">
					<span id="{uid}-equipment-where">Where is it?</span>
					<Help id="equipment.where" label="Where is it" />
				</span>
			</legend>
			<div class="mt-1 flex flex-wrap gap-x-5 gap-y-1 text-sm">
				<label class="tap-pad flex items-center gap-2">
					<input
						type="radio"
						name="installed"
						class="size-4 accent-accent-600"
						checked={form.installed}
						onchange={() => (form.installed = true)}
					/>
					On {onPrinter.name} now
				</label>
				<label class="tap-pad flex items-center gap-2">
					<input
						type="radio"
						name="installed"
						class="size-4 accent-accent-600"
						checked={!form.installed}
						onchange={() => (form.installed = false)}
					/>
					A spare, or just fits it
				</label>
			</div>
		</fieldset>
	{/if}
	<label>
		<span class="field-label">Quantity</span>
		<input
			type="number"
			inputmode="numeric"
			min="0"
			step="1"
			bind:value={form.quantity}
			class="field mt-1 w-full"
		/>
	</label>
	<div>
		<span class="flex items-center gap-1">
			<label for="{uid}-equipment-keep" class="field-label">Keep at least</label>
			<Help id="equipment.keep" label="Keep at least" />
		</span>
		<input
			id="{uid}-equipment-keep"
			type="number"
			inputmode="numeric"
			min="1"
			step="1"
			placeholder="No minimum"
			bind:value={form.keep_at_least}
			class="field mt-1 w-full"
		/>
	</div>
	{#if part === 'nozzle'}
		<label class="col-span-2 sm:col-span-1">
			<span class="field-label">Nozzle size (mm)</span>
			<input
				type="number"
				inputmode="decimal"
				min="0.05"
				max="10"
				step="0.05"
				list="nozzle-sizes"
				placeholder="0.4"
				bind:value={form.nozzle_diameter_mm}
				class="field mt-1 w-full"
			/>
			<datalist id="nozzle-sizes">
				{#each [0.2, 0.4, 0.6, 0.8] as d (d)}<option value={d}></option>{/each}
			</datalist>
		</label>
		<div class="col-span-2 sm:col-span-1">
			<span class="flex items-center gap-1">
				<label for="{uid}-equipment-hardened" class="field-label">Hardened?</label>
				<Help id="equipment.hardened" label="Hardened" />
			</span>
			<select
				id="{uid}-equipment-hardened"
				bind:value={form.nozzle_hardened}
				class="field mt-1 w-full"
			>
				<option value="">Not set</option>
				<option value="yes">Hardened (fit for CF and GF)</option>
				<option value="no">Brass or other soft metal</option>
			</select>
		</div>
		{#if form.nozzle_hardened && form.printer_id && form.installed}
			<p class="col-span-2 text-xs text-slate-600 dark:text-slate-400">
				On the printer, it sets the printer's nozzle size and <b>Hardened nozzle</b>, so the
				abrasive warning goes by what's fitted.
			</p>
		{/if}
	{:else if part === 'plate'}
		<label class="col-span-2 sm:col-span-1">
			<span class="field-label">Plate surface</span>
			<input
				type="text"
				maxlength="80"
				list="plate-surfaces"
				placeholder="Textured PEI"
				bind:value={form.plate_surface}
				class="field mt-1 w-full"
			/>
			<datalist id="plate-surfaces">
				{#each ['Textured PEI', 'Smooth PEI', 'Cool plate', 'Engineering plate', 'High temp plate', 'Glass', 'Garolite (G10)'] as v (v)}
					<option value={v}></option>
				{/each}
			</datalist>
		</label>
	{/if}
	<AcquisitionFields
		bind:acquisition={form.acquisition}
		bind:date={form.acquired_on}
		bind:from={form.acquired_from}
		bind:price={form.price}
		bind:discounted={form.discounted}
		bind:discountNote={form.discount_note}
	/>
	<label>
		<span class="field-label">Currency</span>
		<input
			type="text"
			maxlength="3"
			bind:value={form.currency}
			class="field mt-1 w-full uppercase"
		/>
	</label>
	<label class="col-span-2">
		<span class="field-label">Notes</span>
		<textarea rows="2" bind:value={form.notes} class="field mt-1 w-full"></textarea>
	</label>
	{#if item}
		<label class="col-span-2 flex items-center gap-2 text-sm">
			<input type="checkbox" bind:checked={form.retired} class="size-4 accent-accent-600" />
			Retired (worn out, sold or given away). Hidden unless you show retired items.
		</label>
	{/if}
	{#if error}<p class="col-span-2 text-sm text-red-600 dark:text-red-400" role="alert">
			{error}
		</p>{/if}
	<div class="col-span-2 flex flex-wrap items-center justify-between gap-2">
		<div>
			{#if item}
				{#if confirmDelete}
					<ConfirmInline
						message="Delete for good?"
						onconfirm={remove}
						oncancel={() => (confirmDelete = false)}
					/>
				{:else}
					<button
						type="button"
						class="text-sm font-medium text-slate-500 dark:text-slate-400 hover:text-red-600"
						onclick={() => (confirmDelete = true)}
					>
						Delete…
					</button>
				{/if}
			{/if}
		</div>
		<div class="flex gap-2">
			<button
				type="button"
				onclick={onCancel}
				class="rounded-lg px-4 py-2 text-sm font-semibold ring-1 ring-line-strong"
			>
				Cancel
			</button>
			<button type="submit" disabled={saving} class="btn-primary">
				{saving ? 'Saving…' : 'Save'}
			</button>
		</div>
	</div>
</form>
