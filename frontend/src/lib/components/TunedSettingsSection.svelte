<script lang="ts">
	import { changed, unsaved } from '#lib/state/unsaved.svelte.ts';
	import { onMount } from 'svelte';
	import MenuIcon from '#lib/components/MenuIcon.svelte';
	import { onLiveChange, touches } from '#lib/state/live.ts';
	import ConfirmInline from '#lib/components/ConfirmInline.svelte';
	import { resolve } from '$app/paths';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { Filament, Printer, TunedSettings, TunedValues } from '#lib/api/types.ts';
	import { dayOf } from '#lib/util/format.ts';
	import { loadBrands, matchBrand, type BrandData } from '#lib/util/brand-profiles.ts';
	import { hasTuned, nozzleLabel } from '#lib/util/care.ts';
	import {
		addableTargets,
		emptyValues,
		formatValue,
		setFields,
		TUNED_FIELDS
	} from '#lib/util/tuned.ts';
	import {
		baseOptions,
		buildProfile,
		downloadProfile,
		profileName,
		profileValues,
		rememberSlicer,
		savedSlicer,
		SLICERS,
		suggestBase,
		type Slicer
	} from '#lib/util/slicer.ts';
	import {
		bambuMachine,
		findPreset,
		loadPresets,
		standaloneName,
		standaloneProfile,
		type PresetData
	} from '#lib/util/slicer-presets.ts';

	let {
		filament,
		card,
		readonly = false
	}: { filament: Filament; card: string; readonly?: boolean } = $props();

	let rows = $state<TunedSettings[]>([]);
	let printers = $state<Printer[]>([]);
	let loaded = $state(false);
	let loadError = $state<string | null>(null);

	// The form edits one row at a time: an existing one, or a new one for `target`.
	let editingId = $state<string | 'new' | null>(null);
	let target = $state<string>('');
	// The nozzle size new settings are for: "" for any, "other" to type one.
	const NOZZLES = ['0.2', '0.4', '0.6', '0.8'];
	let nozzle = $state<string>('');
	let nozzleOther = $state<number | null>(null);
	const newNozzle = $derived(
		nozzle === '' ? null : nozzle === 'other' ? Number(nozzleOther) || null : Number(nozzle)
	);
	let form = $state<TunedValues & { notes: string; verified: boolean }>({
		...emptyValues(),
		notes: '',
		verified: false
	});
	let saving = $state(false);
	let formError = $state<string | null>(null);
	let confirmDelete = $state<string | null>(null);

	async function load(filamentId: string) {
		loaded = false;
		loadError = null;
		try {
			[rows, printers] = await Promise.all([api.tuned(filamentId), api.printers()]);
			loaded = true;
		} catch (e) {
			loadError = e instanceof ApiError ? e.message : 'Could not load tuned settings.';
		}
	}

	// The filament's id, not the filament: reading it again after a change
	// somewhere else doesn't read the settings and the printers again.
	const filamentId = $derived(filament.id);
	$effect(() => {
		load(filamentId);
	});

	// Settings saved in another tab, or a printer added or renamed. Not under
	// an open form: it shows again once that closes and something changes.
	onMount(() =>
		onLiveChange(['filaments', 'tuned', 'printers'], async (changed) => {
			if (editingId !== null || exportingId !== null || confirmDelete !== null || !loaded) return;
			const id = filamentId;
			try {
				const [r, p] = await Promise.all([
					touches(changed, 'filaments', 'tuned') ? api.tuned(id) : null,
					touches(changed, 'printers') ? api.printers() : null
				]);
				if (id !== filamentId || editingId !== null) return;
				if (r) rows = r;
				if (p) printers = p;
			} catch {
				// What's shown stays.
			}
		})
	);

	// Every printer can get more settings, for another nozzle size. The form
	// starts on one that has none yet. "" stands for "any printer" in the select.
	const addable = $derived(addableTargets(printers, rows));
	const firstTarget = $derived(
		addable.printers.find((p) => p.is_default)?.id ??
			addable.printers[0]?.id ??
			(addable.anyPrinter ? '' : (printers.find((p) => p.is_default)?.id ?? printers[0]?.id ?? ''))
	);
	const taken = $derived(editingId === 'new' && hasTuned(rows, target || null, newNozzle));

	// The form as it opened, to tell whether anything's changed.
	let opened: unknown = null;
	const current = () => $state.snapshot({ form, target, nozzle, nozzleOther });
	unsaved(() => editingId !== null && changed(current(), opened), 'the tuned settings');

	function startNew() {
		target = firstTarget;
		nozzle = '';
		nozzleOther = null;
		form = { ...emptyValues(), notes: '', verified: false };
		formError = null;
		editingId = 'new';
		opened = current();
	}

	function startEdit(row: TunedSettings) {
		const values = Object.fromEntries(TUNED_FIELDS.map((f) => [f.key, row[f.key]]));
		form = {
			...(values as unknown as TunedValues),
			notes: row.notes ?? '',
			verified: !!row.verified_at
		};
		formError = null;
		editingId = row.id;
		opened = current();
	}

	async function save(e: SubmitEvent) {
		e.preventDefault();
		const row = rows.find((r) => r.id === editingId);
		const printerId = editingId === 'new' ? target || null : (row?.printer_id ?? null);
		if (editingId === 'new' && nozzle === 'other' && newNozzle === null) {
			formError = 'Fill in the nozzle size, or pick one from the list.';
			return;
		}
		if (taken) {
			formError = 'There are already settings for this printer and nozzle size. Edit those.';
			return;
		}
		const values = Object.fromEntries(
			TUNED_FIELDS.map((f) => {
				const v = form[f.key];
				return [f.key, v === null || v === undefined || Number.isNaN(v) ? null : Number(v)];
			})
		) as unknown as TunedValues;
		saving = true;
		formError = null;
		try {
			const saved = await api.saveTuned(filament.id, {
				...values,
				printer_id: printerId,
				nozzle_diameter_mm: editingId === 'new' ? newNozzle : (row?.nozzle_diameter_mm ?? null),
				notes: form.notes.trim() || null,
				verified: form.verified
			});
			rows = [...rows.filter((r) => r.id !== saved.id), saved].sort(order);
			editingId = null;
		} catch (err) {
			formError = err instanceof ApiError ? err.message : 'Could not save these settings.';
		} finally {
			saving = false;
		}
	}

	// The same order as the API: any printer first, then the default, then by
	// name; for one printer, any nozzle first, then by size.
	function order(a: TunedSettings, b: TunedSettings) {
		const rank = (t: TunedSettings) =>
			t.printer_id === null ? 0 : printers.find((p) => p.id === t.printer_id)?.is_default ? 1 : 2;
		return (
			rank(a) - rank(b) ||
			(a.printer_name ?? '').localeCompare(b.printer_name ?? '') ||
			(a.nozzle_diameter_mm ?? 0) - (b.nozzle_diameter_mm ?? 0)
		);
	}

	// Export as a slicer preset: one row at a time.
	let exportingId = $state<string | null>(null);
	let slicer = $state<Slicer>(savedSlicer());
	let base = $state('');
	let presetName = $state('');
	// The slicers' own presets, each slicer's read when it's first needed. Null
	// while it's being read, or when that failed.
	let presetData = $state.raw<Partial<Record<Slicer, PresetData | null>>>({});
	let reading = $state(false);
	/** The brands' own presets. Without them, the export has what you tuned and the filament's values. */
	let brands = $state.raw<BrandData | null>(null);

	const printerOf = (row: TunedSettings) => printers.find((p) => p.id === row.printer_id) ?? null;

	/** The slicer's name for a Bambu Lab printer, whose profile stands alone. */
	function machineOf(row: TunedSettings) {
		const p = printerOf(row);
		return p && bambuMachine(`${p.model ?? ''} ${p.name}`);
	}

	/** The preset a stand-alone profile is filled in from, or null to build on one in the slicer. */
	function standaloneFor(row: TunedSettings) {
		const machine = machineOf(row);
		const data = presetData[slicer];
		if (!machine || !data) return null;
		return findPreset(data, filament.material_code, machine, nozzleOf(row));
	}

	const nozzleOf = (row: TunedSettings) =>
		row.nozzle_diameter_mm ?? printerOf(row)?.nozzle_diameter_mm ?? 0.4;

	/** What the brand's own preset in the slicers has, for the values you didn't tune. */
	function brandFor(row: TunedSettings) {
		const variants = standaloneFor(row)?.settings.filament_extruder_variant;
		return brands
			? matchBrand(brands, filament, machineOf(row), nozzleOf(row), variants)?.settings
			: undefined;
	}

	async function readPresets(s: Slicer) {
		if (presetData[s]) return;
		reading = true;
		let data: PresetData | null = null;
		try {
			data = await loadPresets(s);
		} catch {
			// The export then builds on the slicer's own preset.
		}
		presetData = { ...presetData, [s]: data };
		if (slicer === s) reading = false;
	}

	function startExport(row: TunedSettings) {
		exportingId = row.id;
		confirmDelete = null;
		pickSlicer(slicer, row);
		presetName = profileName(filament, printerOf(row), row.nozzle_diameter_mm);
		readBrands();
	}

	async function readBrands() {
		try {
			brands ??= await loadBrands();
		} catch {
			// The export is made without them.
		}
	}

	function pickSlicer(s: Slicer, row: TunedSettings) {
		slicer = s;
		rememberSlicer(s);
		base = suggestBase(s, filament.material_code, printerOf(row), row.nozzle_diameter_mm);
		reading = false;
		if (machineOf(row)) readPresets(s);
	}

	function exportRow(row: TunedSettings) {
		const preset = standaloneFor(row);
		const brand = brandFor(row);
		const typed =
			presetName.trim() || profileName(filament, printerOf(row), row.nozzle_diameter_mm);
		const name = preset ? standaloneName(typed, preset.printer) : typed;
		const notes = [
			`Exported from Rollcall: ${filament.brand_name} ${filament.product_name ?? filament.material_code} ${filament.color_name}.`,
			row.nozzle_diameter_mm != null ? `Dialed in with a ${row.nozzle_diameter_mm} mm nozzle.` : '',
			row.notes ?? ''
		]
			.filter(Boolean)
			.join('\n')
			.trim();
		downloadProfile(
			preset
				? standaloneProfile({ preset, name, filament, tuned: row, brand, notes })
				: buildProfile({ slicer, name, base: base.trim(), filament, tuned: row, brand, notes }),
			name
		);
		// So prints with this preset are taken from this filament's spool.
		api.saveSlicerProfile({ name, filament_id: filament.id }).catch(() => {});
	}

	async function remove(row: TunedSettings) {
		try {
			await api.deleteTuned(row.id);
			rows = rows.filter((r) => r.id !== row.id);
			confirmDelete = null;
		} catch (err) {
			loadError = err instanceof ApiError ? err.message : 'Could not delete these settings.';
		}
	}
</script>

{#snippet printerName(name: string | null, nozzleMm: number | null = null)}
	{#if name}<MenuIcon name="printer" class="mr-1 inline size-4 align-[-3px]" />{name}{:else}Any
		printer{/if}{#if nozzleMm != null}<span
			class="ml-1 font-normal text-slate-600 dark:text-slate-300"
		>
			· {nozzleLabel(nozzleMm)}
		</span>{/if}
{/snippet}

{#snippet editor(title: string | null, printer = false, nozzleMm: number | null = null)}
	<form
		onsubmit={save}
		class="mt-2 grid grid-cols-2 gap-3 rounded-xl bg-slate-50 p-3 dark:bg-slate-800/50"
	>
		<p class="col-span-2 text-sm font-semibold">
			{#if printer}{@render printerName(title, nozzleMm)}{:else}{title}{/if}
		</p>
		{#if editingId === 'new'}
			<label class="col-span-2">
				<span class="field-label">Printer</span>
				<select bind:value={target} class="field mt-1 w-full">
					{#each printers as p (p.id)}
						<option value={p.id}>{p.name}{p.is_default ? ' (default)' : ''}</option>
					{/each}
					<option value="">Any printer</option>
				</select>
			</label>
			<label class={nozzle === 'other' ? '' : 'col-span-2'}>
				<span class="field-label">Nozzle size</span>
				<select bind:value={nozzle} class="field mt-1 w-full">
					<option value="">Any nozzle</option>
					{#each NOZZLES as n (n)}<option value={n}>{n} mm</option>{/each}
					<option value="other">Another size…</option>
				</select>
			</label>
			{#if nozzle === 'other'}
				<label>
					<span class="field-label">Size (mm)</span>
					<input
						type="number"
						inputmode="decimal"
						min="0.05"
						max="10"
						step="0.05"
						required
						bind:value={nozzleOther}
						class="field mt-1 w-full"
					/>
				</label>
			{/if}
			{#if taken}
				<p class="col-span-2 text-xs font-medium text-amber-800 dark:text-amber-300">
					There are already settings for this printer and nozzle size. Edit those, or pick another
					size.
				</p>
			{/if}
		{/if}
		<p class="col-span-2 text-xs text-slate-500 dark:text-slate-400">
			Fill in only what you changed. Empty fields use the filament's values, shown in grey.
		</p>
		{#each TUNED_FIELDS as f (f.key)}
			<label>
				<span class="field-label">{f.label}{f.unit ? ` (${f.unit})` : ''}</span>
				<input
					type="number"
					inputmode="decimal"
					step={f.step}
					min={f.min}
					max={f.max}
					bind:value={form[f.key]}
					placeholder={f.fallback?.(filament) ?? ''}
					class="field mt-1 w-full"
				/>
			</label>
		{/each}
		<label class="col-span-2">
			<span class="field-label">Notes</span>
			<textarea
				bind:value={form.notes}
				rows="2"
				class="field mt-1 w-full"
				placeholder="Plate, slicer profile, what you changed and why"></textarea>
		</label>
		<label class="col-span-2 flex items-center gap-2 text-sm">
			<input type="checkbox" bind:checked={form.verified} class="size-4 accent-accent-600" />
			I've printed with these settings and they work
		</label>
		{#if formError}<p class="col-span-2 text-sm text-red-600 dark:text-red-400" role="alert">
				{formError}
			</p>{/if}
		<div class="col-span-2 flex justify-end gap-2">
			<button
				type="button"
				onclick={() => (editingId = null)}
				class="btn-outline px-4 py-2 font-semibold"
			>
				Cancel
			</button>
			<button type="submit" disabled={saving} class="btn-primary">
				{saving ? 'Saving…' : 'Save'}
			</button>
		</div>
	</form>
{/snippet}

{#snippet exporter(row: TunedSettings)}
	{@const values = Object.values(profileValues(filament, row, brandFor(row)))}
	{@const standalone = standaloneFor(row)}
	<div class="mt-3 space-y-3 rounded-xl bg-slate-50 p-3 dark:bg-slate-800/50">
		<p class="text-sm font-semibold">Export as a slicer filament preset</p>
		<div class="flex gap-1" role="radiogroup" aria-label="Slicer">
			{#each SLICERS as s (s.id)}
				<button
					type="button"
					role="radio"
					aria-checked={slicer === s.id}
					onclick={() => pickSlicer(s.id, row)}
					class="pill-tab {slicer === s.id ? 'pill-tab-on' : ''}"
				>
					{s.name}
				</button>
			{/each}
		</div>
		<label class="block">
			<span class="field-label">Preset name</span>
			<input type="text" bind:value={presetName} class="field mt-1 w-full" />
		</label>
		{#if reading}
			<p class="text-xs text-slate-500 dark:text-slate-400" role="status">
				Reading the slicer's presets…
			</p>
		{:else if standalone}
			<p class="text-xs text-slate-500 dark:text-slate-400">
				A complete profile for the <strong>{standalone.printer}</strong>, which you can also pick
				for an AMS slot. Anything not listed here is from the slicer's own
				<strong>{standalone.name}</strong>.
			</p>
		{:else}
			<label class="block">
				<span class="field-label">Based on</span>
				<input
					type="text"
					list="base-presets-{row.id}"
					bind:value={base}
					placeholder="None: a standalone preset"
					class="field mt-1 w-full"
				/>
				<datalist id="base-presets-{row.id}">
					{#each baseOptions(slicer, filament.material_code) as b (b)}<option value={b}
						></option>{/each}
				</datalist>
				<span class="mt-1 block text-xs text-slate-500 dark:text-slate-400">
					The slicer's own preset to start from. It must exist in your slicer, or the slicer skips
					the import. Leave it empty for a standalone preset.
				</span>
			</label>
		{/if}
		{#if values.length}
			<dl class="grid grid-cols-[auto_1fr] gap-x-4 gap-y-0.5 text-xs">
				{#each values as v (v.label)}
					<dt class="text-slate-500 dark:text-slate-400">{v.label}</dt>
					<dd>
						<span class="tabular-nums">{v.value}</span>
						{#if v.from === 'maker'}<span class="text-slate-500 dark:text-slate-400">
								(maker)
							</span>{:else if v.from === 'brand'}<span class="text-slate-500 dark:text-slate-400">
								(the brand's preset)
							</span>{/if}
					</dd>
				{/each}
			</dl>
		{/if}
		<p class="text-xs text-slate-500 dark:text-slate-400">
			In {slicer === 'orca' ? 'OrcaSlicer' : 'Bambu Studio'}, choose
			<strong>File › Import › Import Configs…</strong> and pick the downloaded file. Print speed and drying
			have no filament setting in the slicer, so they aren't included.
		</p>
		<div class="flex justify-end gap-2">
			<button
				type="button"
				onclick={() => (exportingId = null)}
				class="btn-outline px-4 py-2 font-semibold"
			>
				Close
			</button>
			<button type="button" onclick={() => exportRow(row)} disabled={reading} class="btn-primary">
				Download .json
			</button>
		</div>
	</div>
{/snippet}

<section class={card}>
	<div class="mb-2 flex items-center justify-between gap-2">
		<h2 class="font-semibold">Tuned settings</h2>
		{#if loaded && editingId === null && !readonly}
			<button type="button" class="link-action" onclick={startNew}>+ Add</button>
		{/if}
	</div>

	{#if loadError}
		<p class="text-sm text-red-600 dark:text-red-400" role="alert">{loadError}</p>
	{:else if !loaded}
		<p class="text-sm text-slate-500 dark:text-slate-400">Loading…</p>
	{:else}
		{#if rows.length === 0 && editingId === null}
			<p class="text-sm text-slate-600 dark:text-slate-400">
				{#if readonly}
					No tuned settings saved for this filament.
				{:else}
					Save the settings you've dialed in for this filament, for each printer or for any printer,
					and for one nozzle size if they differ. They're shared by every spool of it.
				{/if}
			</p>
		{/if}
		{#if printers.length === 0 && !readonly}
			<p class="mt-2 text-xs text-slate-500 dark:text-slate-400">
				To save settings for a specific printer, add it on the <a
					href={resolve('/equipment')}
					class="font-medium text-accent-700 hover:underline dark:text-accent-400"
				>
					Equipment
				</a> page.
			</p>
		{/if}

		<ul class="space-y-3">
			{#each rows as row (row.id)}
				<li class="rounded-xl ring-1 ring-slate-200 dark:ring-line">
					{#if editingId === row.id}
						{@render editor(row.printer_name, true, row.nozzle_diameter_mm)}
					{:else}
						<div class="p-3">
							<div class="flex flex-wrap items-center justify-between gap-2">
								<p class="font-medium">
									{@render printerName(row.printer_name, row.nozzle_diameter_mm)}
								</p>
								<div class="flex items-center gap-3">
									{#if row.verified_at}
										<span
											class="rounded-full bg-emerald-100 px-2 py-0.5 text-xs font-medium text-emerald-800 dark:bg-emerald-950 dark:text-emerald-200"
											title="Marked as tested"
										>
											✓ Tested {dayOf(row.verified_at)}
										</span>
									{/if}
									<button type="button" class="link-action" onclick={() => startExport(row)}>
										Export
									</button>
									{#if !readonly}<button
											type="button"
											class="link-action"
											onclick={() => startEdit(row)}
										>
											Edit
										</button>{/if}
								</div>
							</div>
							{#if setFields(row).length}
								<dl class="mt-2 grid grid-cols-[auto_1fr] gap-x-4 gap-y-1 text-sm">
									{#each setFields(row) as f (f.key)}
										<dt class="text-slate-500 dark:text-slate-400">{f.label}</dt>
										<dd>
											<span class="font-medium tabular-nums">{formatValue(f, row[f.key]!)}</span>
											{#if f.fallback?.(filament)}
												<span class="text-xs text-slate-500 dark:text-slate-400">
													(maker: {f.fallback(filament)})
												</span>
											{/if}
										</dd>
									{/each}
								</dl>
							{:else}
								<p class="mt-1 text-sm text-slate-500 dark:text-slate-400">No values yet.</p>
							{/if}
							{#if row.notes}
								<p class="mt-2 text-sm whitespace-pre-line text-slate-700 dark:text-slate-300">
									{row.notes}
								</p>
							{/if}
							{#if exportingId === row.id}
								{@render exporter(row)}
							{/if}
							<div class="mt-2 text-right" class:hidden={readonly}>
								{#if confirmDelete === row.id}
									<ConfirmInline
										message="Delete these settings?"
										onconfirm={() => remove(row)}
										oncancel={() => (confirmDelete = null)}
									/>
								{:else}
									<button
										type="button"
										class="text-xs font-medium text-slate-500 dark:text-slate-400 hover:text-red-600"
										onclick={() => (confirmDelete = row.id)}
									>
										Delete…
									</button>
								{/if}
							</div>
						</div>
					{/if}
				</li>
			{/each}
		</ul>

		{#if editingId === 'new'}
			{@render editor('New tuned settings')}
		{/if}
	{/if}
</section>
