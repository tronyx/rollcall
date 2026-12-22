<script lang="ts">
	import { changed, unsaved } from '#lib/state/unsaved.svelte.ts';
	import Notice from '#lib/components/Notice.svelte';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { Filament, Material } from '#lib/api/types.ts';
	import { untrack } from 'svelte';
	import FilamentLookFields from './FilamentLookFields.svelte';
	import MaterialPicker from './MaterialPicker.svelte';
	import Help from './Help.svelte';
	const uid = $props.id();

	let {
		filament,
		materials,
		spoolCount,
		spoolId = null,
		othersShare = false,
		onSaved,
		onCancel
	}: {
		filament: Filament;
		materials: Material[];
		/** How many spools share this filament, for the warning. */
		spoolCount: number | null;
		/** The spool the form was opened from, which can get a filament of its own. */
		spoolId?: string | null;
		/** Other entries use this filament too, so the change can be for this spool only. */
		othersShare?: boolean;
		onSaved: (f: Filament) => void;
		onCancel: () => void;
	} = $props();

	// The PUT replaces every field, so start from the whole filament.
	let form = $state(untrack(() => $state.snapshot(filament) as Filament));
	// What the form opened with, to tell whether anything's changed.
	const opened = $state.snapshot(form);
	let done = false;
	unsaved(() => !done && changed(form, opened), 'this filament');
	let saving = $state(false);
	let error = $state<string | null>(null);
	// Every spool of the filament, or only the one the form was opened from.
	let scope = $state<'all' | 'this'>('all');
	const same = (a: string | null | undefined, b: string | null | undefined) =>
		(a ?? '').trim().toLowerCase() === (b ?? '').trim().toLowerCase();
	// A spool can have a filament of its own only when it's another filament.
	const otherFilament = $derived(
		!same(form.brand_name, opened.brand_name) ||
			!same(form.material_code, opened.material_code) ||
			!same(form.product_name, opened.product_name) ||
			!same(form.color_name, opened.color_name) ||
			Number(form.diameter_mm) !== Number(opened.diameter_mm) ||
			(form.finish ?? null) !== (opened.finish ?? null)
	);
	const thisOnly = $derived(othersShare && !!spoolId && scope === 'this');

	const blank = (v: string | null) => (v == null || v.trim() === '' ? null : v.trim());
	const num = (v: number | null | undefined) =>
		v === null || v === undefined || Number.isNaN(v) ? null : v;

	async function save(e: SubmitEvent) {
		e.preventDefault();
		if (!form.brand_name.trim() || !form.color_name.trim()) {
			error = 'Brand and color are required.';
			return;
		}
		saving = true;
		error = null;
		try {
			const body = {
				brand_name: form.brand_name,
				material_code: form.material_code,
				product_name: blank(form.product_name),
				color_name: form.color_name,
				color_hexes: form.color_hexes,
				multi_color: form.color_hexes.length > 1 ? form.multi_color : null,
				finish: form.finish,
				diameter_mm: Number(form.diameter_mm),
				nominal_weight_g: num(form.nominal_weight_g),
				typical_tare_g: num(form.typical_tare_g),
				nozzle_temp_min_c: num(form.nozzle_temp_min_c),
				nozzle_temp_max_c: num(form.nozzle_temp_max_c),
				bed_temp_min_c: num(form.bed_temp_min_c),
				bed_temp_max_c: num(form.bed_temp_max_c),
				print_speed_min_mm_s: num(form.print_speed_min_mm_s),
				print_speed_max_mm_s: num(form.print_speed_max_mm_s),
				drying_temp_c: num(form.drying_temp_c),
				drying_time_min: num(form.drying_time_min),
				density_g_cm3: num(form.density_g_cm3),
				td_value: num(form.td_value),
				source_url: blank(form.source_url),
				image_url: blank(form.image_url),
				is_abrasive: form.is_abrasive
			};
			let updated: Filament;
			if (thisOnly) {
				const id = (await api.changeSpoolFilament(spoolId!, body)).filament_id;
				// The spool has moved by now: should reading its new filament
				// back fail, the form closes on what it holds, and the page
				// reads the spool and its filament again.
				updated = await api
					.filament(id)
					.catch(() => ({ ...($state.snapshot(form) as Filament), id }));
			} else {
				updated = await api.updateFilament(filament.id, body);
			}
			done = true;
			onSaved(updated);
		} catch (err) {
			error = err instanceof ApiError ? err.message : 'Could not save the filament.';
		} finally {
			saving = false;
		}
	}
</script>

{#snippet pair(
	title: string,
	unit: string,
	minKey: 'nozzle_temp_min_c' | 'bed_temp_min_c' | 'print_speed_min_mm_s',
	maxKey: 'nozzle_temp_max_c' | 'bed_temp_max_c' | 'print_speed_max_mm_s'
)}
	<fieldset class="col-span-2 sm:col-span-1">
		<legend class="field-label">{title} ({unit})</legend>
		<div class="flex items-center gap-2">
			<input
				type="number"
				inputmode="decimal"
				placeholder="min"
				aria-label="{title} minimum ({unit})"
				bind:value={form[minKey]}
				class="field mt-1 w-full"
			/>
			<span class="mt-1 text-slate-500 dark:text-slate-400" aria-hidden="true">–</span>
			<input
				type="number"
				inputmode="decimal"
				placeholder="max"
				aria-label="{title} maximum ({unit})"
				bind:value={form[maxKey]}
				class="field mt-1 w-full"
			/>
		</div>
	</fieldset>
{/snippet}

<form onsubmit={save} class="grid grid-cols-2 gap-3">
	{#if othersShare && spoolId}
		<fieldset class="col-span-2">
			<legend class="field-label">
				{spoolCount} spools use this filament. Change it for
			</legend>
			<div class="mt-1 flex flex-wrap gap-x-5 gap-y-1 text-sm">
				<label class="flex items-center gap-2">
					<input type="radio" bind:group={scope} value="all" />
					All {spoolCount} spools
				</label>
				<label class="flex items-center gap-2">
					<input type="radio" bind:group={scope} value="this" />
					Only this spool
				</label>
			</div>
			{#if scope === 'this'}
				<p class="mt-1 text-xs text-slate-600 dark:text-slate-400">
					{otherFilament
						? 'This spool gets a filament of its own with these details, or joins one of yours that already has them. A new one keeps the reorder level and tuned settings; photos, barcodes, the product page and remembered slicer presets stay with the other spools, which keep the filament as it is.'
						: 'Change the brand, material, product, color, diameter or finish to give this spool a filament of its own. Other details, such as temperatures, are the same for every spool of a filament.'}
				</p>
			{/if}
		</fieldset>
	{:else if spoolCount !== null && spoolCount > 1}
		<Notice kind="warning" class="col-span-2">
			{spoolCount} spools use this filament. Your changes apply to all of them.
		</Notice>
	{/if}
	<label>
		<span class="field-label">Brand *</span>
		<input type="text" bind:value={form.brand_name} class="field mt-1 w-full" required />
	</label>
	<label>
		<span class="field-label">Material *</span>
		<MaterialPicker bind:value={form.material_code} {materials} />
	</label>
	<label class="col-span-2 sm:col-span-1">
		<span class="field-label">Product line</span>
		<input type="text" bind:value={form.product_name} class="field mt-1 w-full" />
	</label>
	<label class="col-span-2 sm:col-span-1">
		<span class="field-label">Color *</span>
		<input type="text" bind:value={form.color_name} class="field mt-1 w-full" required />
	</label>
	<FilamentLookFields
		bind:colors={form.color_hexes}
		bind:multi={form.multi_color}
		bind:finish={form.finish}
		name={form.color_name}
		td={form.td_value}
	/>
	<label>
		<span class="field-label">Diameter</span>
		<select bind:value={form.diameter_mm} class="field mt-1 w-full">
			<option value={1.75}>1.75 mm</option>
			<option value={2.85}>2.85 mm</option>
			<option value={3}>3.00 mm</option>
		</select>
	</label>
	{@render pair('Nozzle', '°C', 'nozzle_temp_min_c', 'nozzle_temp_max_c')}
	{@render pair('Bed', '°C', 'bed_temp_min_c', 'bed_temp_max_c')}
	{@render pair('Speed', 'mm/s', 'print_speed_min_mm_s', 'print_speed_max_mm_s')}
	<fieldset aria-labelledby="{uid}-filament-drying" class="col-span-2 sm:col-span-1">
		<legend class="field-label">
			<span class="inline-flex items-center gap-1">
				<span id="{uid}-filament-drying">Drying (°C, minutes)</span>
				<Help id="filament.drying" label="Drying" />
			</span>
		</legend>
		<div class="flex items-center gap-2">
			<input
				type="number"
				inputmode="decimal"
				placeholder="°C"
				aria-label="Drying temperature (°C)"
				bind:value={form.drying_temp_c}
				class="field mt-1 w-full"
			/>
			<input
				type="number"
				inputmode="decimal"
				placeholder="min"
				aria-label="Drying time (minutes)"
				bind:value={form.drying_time_min}
				class="field mt-1 w-full"
			/>
		</div>
	</fieldset>
	<div>
		<span class="flex items-center gap-1">
			<label for="{uid}-filament-td" class="field-label">TD value (HueForge)</label>
			<Help id="filament.td" label="TD value" />
		</span>
		<input
			id="{uid}-filament-td"
			type="number"
			inputmode="decimal"
			step="0.1"
			min="0.1"
			max="100"
			bind:value={form.td_value}
			class="field mt-1 w-full"
		/>
	</div>
	<div>
		<span class="flex items-center gap-1">
			<label for="{uid}-filament-abrasive" class="field-label">Abrasive</label>
			<Help id="filament.abrasive" label="Abrasive" />
		</span>
		<select
			id="{uid}-filament-abrasive"
			class="field mt-1 w-full"
			value={form.is_abrasive == null ? '' : String(form.is_abrasive)}
			onchange={(e) => {
				const v = e.currentTarget.value;
				form.is_abrasive = v === '' ? null : v === 'true';
			}}
		>
			<option value="">As its material is</option>
			<option value="true">Yes, needs a hardened nozzle</option>
			<option value="false">No</option>
		</select>
	</div>
	<div>
		<span class="flex items-center gap-1">
			<label for="{uid}-filament-density" class="field-label">Density (g/cm³)</label>
			<Help id="filament.density" label="Density" />
		</span>
		<input
			id="{uid}-filament-density"
			type="number"
			inputmode="decimal"
			step="0.01"
			min="0.01"
			bind:value={form.density_g_cm3}
			class="field mt-1 w-full"
		/>
	</div>
	<label class="col-span-2">
		<span class="field-label">Product page</span>
		<input type="url" bind:value={form.source_url} class="field mt-1 w-full" />
	</label>
	{#if error}<p class="col-span-2 text-sm text-red-600 dark:text-red-400" role="alert">
			{error}
		</p>{/if}
	<div class="col-span-2 flex justify-end gap-2">
		<button
			type="button"
			onclick={onCancel}
			class="rounded-lg px-4 py-2 text-sm font-semibold ring-1 ring-line-strong"
		>
			Cancel
		</button>
		<button type="submit" disabled={saving || (thisOnly && !otherFilament)} class="btn-primary">
			{saving ? 'Saving…' : 'Save'}
		</button>
	</div>
</form>
