<script lang="ts">
	import { changed, unsaved } from '#lib/state/unsaved.svelte.ts';
	import { autofocus } from '#lib/actions/focus.ts';
	import { inTreeOrder, locationLabel, placeable, roomNote } from '#lib/util/locations.ts';
	import AcquisitionFields from '#lib/components/AcquisitionFields.svelte';
	import SpoolKindField from '#lib/components/SpoolKindField.svelte';
	import ReusableSpoolField from '#lib/components/ReusableSpoolField.svelte';
	import SpoolWeightSuggestions from '#lib/components/SpoolWeightSuggestions.svelte';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { Location, Spool } from '#lib/api/types.ts';
	import { STATUSES } from '#lib/util/spoolList.ts';
	import { fromLocalInput, toLocalInput } from '#lib/util/format.ts';
	import { untrack } from 'svelte';
	import Help from './Help.svelte';
	const uid = $props.id();

	let {
		spool,
		locations,
		onSaved,
		onCancel
	}: {
		spool: Spool;
		locations: Location[];
		onSaved: (s: Spool) => void;
		onCancel: () => void;
	} = $props();

	// A copy of the editable fields; the spool prop only seeds it.
	const start = untrack(() => $state.snapshot(spool) as Spool);
	// Drying starts where it asks how long and in which dryer; here it can only be kept.
	const statuses = STATUSES.filter((s) => s.value !== 'drying' || start.status === 'drying');
	let form = $state({
		label_code: start.label_code ?? '',
		location_id: start.location_id ?? '',
		status: start.status,
		spool_count: start.spool_count as number | null,
		spool_weight_g: start.spool_weight_g as number | null,
		tare_weight_g: start.tare_weight_g,
		is_refill: start.is_refill,
		purchase_price: start.purchase_price,
		currency: start.currency,
		purchase_date: start.purchase_date ?? '',
		vendor: start.vendor ?? '',
		acquisition: start.acquisition,
		discounted: start.discounted,
		discount_note: start.discount_note ?? '',
		lot_number: start.lot_number ?? '',
		last_dried_at: toLocalInput(start.last_dried_at),
		notes: start.notes ?? ''
	});
	// What the form opened with, to tell whether anything's changed.
	const opened = $state.snapshot(form);
	let done = false;
	unsaved(() => !done && changed(form, opened), 'this spool');
	let saving = $state(false);
	let error = $state<string | null>(null);

	const blank = (v: string) => (v.trim() === '' ? null : v.trim());
	const num = (v: number | null | undefined) =>
		v === null || v === undefined || Number.isNaN(v) ? null : v;
	const countNow = $derived(Math.max(1, Math.floor(num(form.spool_count) ?? 1)));
	const countChange = $derived(countNow - start.spool_count);

	async function save(e: SubmitEvent) {
		e.preventDefault();
		const per = num(form.spool_weight_g);
		if (!per || per <= 0) {
			error = 'Net weight must be more than 0 g.';
			return;
		}
		const count = Math.max(1, Math.floor(num(form.spool_count) ?? 1));
		const initial = Math.round(per * count * 10) / 10;
		saving = true;
		error = null;
		try {
			const updated = await api.updateSpool(spool.id, {
				filament_id: spool.filament_id,
				label_code: blank(form.label_code),
				location_id: form.location_id || null,
				status: form.status,
				initial_weight_g: initial,
				spool_count: count,
				tare_weight_g: num(form.tare_weight_g),
				is_refill: form.is_refill,
				purchase_price: num(form.purchase_price),
				currency: form.currency.trim() || 'USD',
				purchase_date: form.purchase_date || null,
				vendor: blank(form.vendor),
				acquisition: form.acquisition,
				discounted: form.discounted,
				discount_note: form.discounted ? blank(form.discount_note) : null,
				lot_number: blank(form.lot_number),
				last_dried_at: fromLocalInput(form.last_dried_at),
				notes: blank(form.notes)
			});
			done = true;
			onSaved(updated);
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not save the spool.';
		} finally {
			saving = false;
		}
	}
</script>

<form onsubmit={save} class="grid grid-cols-2 gap-3">
	<label class="col-span-2 sm:col-span-1">
		<span class="field-label">Status</span>
		<select bind:value={form.status} class="field mt-1 w-full" use:autofocus>
			{#each statuses as s (s.value)}<option value={s.value}>{s.label}</option>{/each}
		</select>
	</label>
	<label class="col-span-2 sm:col-span-1">
		<span class="field-label">Location</span>
		<select bind:value={form.location_id} class="field mt-1 w-full">
			{#if !spool.owner_username}<option value="">None</option>{/if}
			{#each inTreeOrder(placeable(locations, spool)) as { location: l } (l.id)}<option
					value={l.id}
				>
					{locationLabel(l, locations)}{l.id === spool.location_id ? '' : roomNote(l)}
				</option>{/each}
		</select>
	</label>
	<div>
		<span class="flex items-center gap-1">
			<label for="{uid}-spool-count" class="field-label">Spools</label>
			<Help id="spool.count" label="Spools" />
		</span>
		<input
			id="{uid}-spool-count"
			type="number"
			inputmode="numeric"
			min="1"
			max="999"
			step="1"
			bind:value={form.spool_count}
			class="field mt-1 w-full"
		/>
	</div>
	<div>
		<span class="flex items-center gap-1">
			<label for="{uid}-spool-netWeight" class="field-label">
				{countNow > 1 ? 'Net weight per spool (g) *' : 'Net weight (g) *'}
			</label>
			<Help id="spool.netWeight" label="Net weight" />
		</span>
		<input
			id="{uid}-spool-netWeight"
			type="number"
			inputmode="decimal"
			min="1"
			step="0.1"
			bind:value={form.spool_weight_g}
			class="field mt-1 w-full"
		/>
	</div>
	{#if countChange !== 0}
		<p class="col-span-2 text-xs text-slate-500 dark:text-slate-400">
			{countChange > 0 ? 'Adds' : 'Takes off'}
			{Math.abs(countChange)} full spool{Math.abs(countChange) === 1 ? '' : 's'} of filament, logged in
			the history.
		</p>
	{/if}
	<SpoolKindField bind:refill={form.is_refill} />
	{#if form.is_refill}
		<ReusableSpoolField bind:weight={form.tare_weight_g} />
	{/if}
	<div>
		<span class="flex items-center gap-1">
			<label for="{uid}-spool-emptyWeight" class="field-label">
				{form.is_refill ? 'Reusable spool weight (g)' : 'Empty spool weight (g)'}
			</label>
			<Help
				id="spool.emptyWeight"
				label={form.is_refill ? 'Reusable spool weight' : 'Empty spool weight'}
			/>
		</span>
		<input
			id="{uid}-spool-emptyWeight"
			type="number"
			inputmode="decimal"
			min="0"
			step="0.1"
			bind:value={form.tare_weight_g}
			class="field mt-1 w-full"
		/>
	</div>
	{#if !form.is_refill}
		<SpoolWeightSuggestions
			bind:weight={form.tare_weight_g}
			brand={spool.brand_name}
			material={spool.material_code}
		/>
	{/if}
	<AcquisitionFields
		bind:acquisition={form.acquisition}
		bind:date={form.purchase_date}
		bind:from={form.vendor}
		bind:price={form.purchase_price}
		bind:discounted={form.discounted}
		bind:discountNote={form.discount_note}
		count={countNow}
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
	<div>
		<span class="flex items-center gap-1">
			<label for="{uid}-spool-labelCode" class="field-label">Label code</label>
			<Help id="spool.labelCode" label="Label code" />
		</span>
		<input
			id="{uid}-spool-labelCode"
			type="text"
			bind:value={form.label_code}
			class="field mt-1 w-full font-mono"
		/>
	</div>
	<div>
		<span class="flex items-center gap-1">
			<label for="{uid}-spool-lot" class="field-label">Lot number</label>
			<Help id="spool.lot" label="Lot number" />
		</span>
		<input
			id="{uid}-spool-lot"
			type="text"
			bind:value={form.lot_number}
			class="field mt-1 w-full"
		/>
	</div>
	<label class="col-span-2 sm:col-span-1">
		<span class="field-label">Last dried</span>
		<input type="datetime-local" bind:value={form.last_dried_at} class="field mt-1 w-full" />
	</label>
	<label class="col-span-2">
		<span class="field-label">Notes</span>
		<textarea rows="3" bind:value={form.notes} class="field mt-1 w-full"></textarea>
	</label>
	<p class="col-span-2 text-xs text-slate-500 dark:text-slate-400">
		The remaining weight changes only through the weight buttons, so every change is in the history.
	</p>
	{#if error}<p class="col-span-2 text-sm text-red-600 dark:text-red-400" role="alert">
			{error}
		</p>{/if}
	<div class="col-span-2 flex justify-end gap-2">
		<button
			type="button"
			onclick={onCancel}
			class="rounded-lg px-4 py-2 text-sm font-semibold ring-1 ring-slate-300 dark:ring-line-strong"
		>
			Cancel
		</button>
		<button type="submit" disabled={saving} class="btn-primary">
			{saving ? 'Saving…' : 'Save'}
		</button>
	</div>
</form>
