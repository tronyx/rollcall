<script lang="ts">
	// The filament as a slicer profile, ready to import: what you tuned, then
	// the brand's own preset in the slicers, then its own values, then the slicer's generic preset for the rest. Nothing is
	// read until someone asks for a profile.
	import { onMount } from 'svelte';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { Filament, Printer, TunedSettings } from '#lib/api/types.ts';
	import { onLiveChange } from '#lib/state/live.ts';
	import { loadBrands, matchBrand, type BrandData } from '#lib/util/brand-profiles.ts';
	import {
		buildProfile,
		downloadProfile,
		genericName,
		nearestNozzle,
		NOZZLE_SIZES,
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
		machines,
		productProfileName,
		resolveValues,
		standaloneProfile,
		type PresetData
	} from '#lib/util/slicer-presets.ts';
	import { emptyValues, pickTuned } from '#lib/util/tuned.ts';

	let {
		filament,
		card,
		readonly = false
	}: { filament: Filament; card: string; readonly?: boolean } = $props();

	let open = $state(false);
	let slicer = $state<Slicer>(savedSlicer());
	let printers = $state.raw<Printer[]>([]);
	let rows = $state.raw<TunedSettings[]>([]);
	let data = $state.raw<PresetData | null>(null);
	let brands = $state.raw<BrandData | null>(null);
	let loadError = $state<string | null>(null);

	let printerId = $state('');
	let nozzle = $state(0.4);
	/** The model picked for a printer Rollcall can't tell it of. */
	let model = $state('');

	const slicerName = $derived(SLICERS.find((s) => s.id === slicer)?.name);
	const printer = $derived(printers.find((p) => p.id === printerId) ?? null);
	const known = $derived(printer && bambuMachine(`${printer.model ?? ''} ${printer.name}`));
	const machine = $derived(known ?? (model || null));
	const preset = $derived(
		data && machine ? findPreset(data, filament.material_code, machine, nozzle) : null
	);
	// OrcaSlicer's library has presets for any printer. A profile for one that
	// isn't from Bambu Lab, or that it doesn't have yet, builds on those.
	const base = $derived(
		data && slicer === 'orca' && (!machine || !machines(data).includes(machine))
			? suggestBase('orca', filament.material_code, null)
			: ''
	);
	const tuned = $derived(pickTuned(rows, printer?.id ?? null, nozzle));
	const brand = $derived(
		brands &&
			matchBrand(
				brands,
				filament,
				machine,
				nozzle,
				preset?.settings.filament_extruder_variant ?? undefined
			)
	);
	const values = $derived(resolveValues(filament, tuned ?? emptyValues(), preset, brand?.settings));
	const name = $derived(
		productProfileName(filament, machine ?? printer?.name ?? 'Any printer', nozzle)
	);

	const SOURCES = {
		tuned: 'tuned by you',
		brand: 'the brand',
		filament: 'this filament',
		slicer: 'the slicer'
	};

	async function start() {
		open = true;
		loadError = null;
		data = null;
		const wanted = slicer;
		try {
			const [p, t, d, b] = await Promise.all([
				api.printers(),
				api.tuned(filament.id),
				loadPresets(wanted),
				loadBrands()
			]);
			if (wanted !== slicer) return;
			[printers, rows, data, brands] = [p, t, d, b];
			if (!printers.some((x) => x.id === printerId)) {
				pickPrinter((printers.find((x) => x.is_default) ?? printers[0])?.id ?? '');
			}
		} catch (e) {
			if (wanted === slicer)
				loadError = e instanceof ApiError ? e.message : "Could not read the slicer's presets.";
		}
	}

	function pickSlicer(s: Slicer) {
		slicer = s;
		rememberSlicer(s);
		start();
	}

	function pickPrinter(id: string) {
		printerId = id;
		model = '';
		nozzle = nearestNozzle(printers.find((p) => p.id === id)?.nozzle_diameter_mm ?? 0.4);
	}

	// Settings tuned in another tab, or a printer changed there.
	onMount(() =>
		onLiveChange(['filaments', 'tuned', 'printers'], async () => {
			if (!open || !data) return;
			try {
				[printers, rows] = await Promise.all([api.printers(), api.tuned(filament.id)]);
			} catch {
				// What's shown stays.
			}
		})
	);

	async function download() {
		// Read again: they may have been changed in the section below.
		try {
			rows = await api.tuned(filament.id);
		} catch {
			// The ones read before.
		}
		const input = {
			name,
			// The profile is for every color of it.
			filament: { ...filament, color_hex: null },
			tuned: tuned ?? emptyValues(),
			brand: brand?.settings,
			notes: `Made by Rollcall for ${filament.brand_name} ${filament.product_name ?? filament.material_code}.`
		};
		downloadProfile(
			preset ? standaloneProfile({ ...input, preset }) : buildProfile({ ...input, slicer, base }),
			name
		);
		// So prints with this profile are taken from a spool of this filament.
		// Its other colors have the same profile, so this is for its own color.
		if (!readonly)
			api
				.saveSlicerProfile({
					name,
					color_hex: filament.color_hex ?? '',
					filament_id: filament.id
				})
				.catch(() => {});
	}
</script>

<section class={card}>
	<div class="mb-2 flex items-center justify-between gap-2">
		<h2 class="font-semibold">Slicer profile</h2>
		{#if open}
			<button type="button" class="link-action" onclick={() => (open = false)}>Close</button>
		{/if}
	</div>

	{#if !genericName(filament.material_code)}
		<p class="text-sm text-slate-600 dark:text-slate-400">
			The slicers have no generic preset for {filament.material_code}, so Rollcall can't make a
			profile for it.
		</p>
	{:else if !open}
		<p class="text-sm text-slate-600 dark:text-slate-400">
			Get this filament as a profile for Bambu Studio or OrcaSlicer, for one of your printers.
		</p>
		<button type="button" class="mt-3 btn-outline px-4 py-2 font-semibold" onclick={start}>
			Make a profile
		</button>
	{:else}
		<div class="space-y-3">
			<div class="flex gap-1" role="radiogroup" aria-label="Slicer">
				{#each SLICERS as s (s.id)}
					<button
						type="button"
						role="radio"
						aria-checked={slicer === s.id}
						onclick={() => pickSlicer(s.id)}
						class="pill-tab {slicer === s.id ? 'pill-tab-on' : ''}"
					>
						{s.name}
					</button>
				{/each}
			</div>

			{#if loadError}
				<p class="text-sm text-red-600 dark:text-red-400" role="alert">{loadError}</p>
				<button type="button" class="link-action" onclick={start}>Try again</button>
			{:else if !data}
				<p class="text-sm text-slate-500 dark:text-slate-400" role="status">Loading…</p>
			{:else}
				<div class="grid grid-cols-[1fr_auto] gap-3">
					{#if printers.length}
						<label>
							<span class="field-label">Printer</span>
							<select
								value={printerId}
								onchange={(e) => pickPrinter(e.currentTarget.value)}
								class="field mt-1 w-full"
							>
								{#each printers as p (p.id)}
									<option value={p.id}>{p.name}{p.is_default ? ' (default)' : ''}</option>
								{/each}
							</select>
						</label>
					{/if}
					<label class={printers.length ? '' : 'order-last'}>
						<span class="field-label">Nozzle</span>
						<select bind:value={nozzle} class="field mt-1 w-full">
							{#each NOZZLE_SIZES as n (n)}<option value={n}>{n} mm</option>{/each}
						</select>
					</label>
					{#if !known}
						<label class={printers.length ? 'col-span-2' : ''}>
							<span class="field-label">Model</span>
							<select bind:value={model} class="field mt-1 w-full">
								<option value="">
									{slicer === 'orca' ? 'Not a Bambu Lab printer' : 'Pick the model…'}
								</option>
								{#each machines(data) as m (m)}<option value={m}>{m}</option>{/each}
							</select>
						</label>
					{/if}
				</div>

				{#if !known && printer}
					<p class="text-xs text-slate-500 dark:text-slate-400">
						Rollcall can't tell which model {printer.name} is. Set its model on the Equipment page to
						skip this.
					</p>
				{/if}
				{#if preset || base}
					<dl class="grid grid-cols-[auto_1fr] gap-x-4 gap-y-1 text-sm">
						{#each values as v (v.label)}
							<dt class="text-slate-500 dark:text-slate-400">{v.label}</dt>
							<dd>
								<span class="font-medium tabular-nums">{v.value}</span>
								<span class="text-xs text-slate-500 dark:text-slate-400">
									{SOURCES[v.from]}
								</span>
							</dd>
						{/each}
					</dl>
					{#if brand && values.some((v) => v.from === 'brand')}
						<p class="text-xs text-slate-500 dark:text-slate-400">
							The brand's preset is <strong>{brand.preset}</strong>, which comes with
							{SLICERS.find((s) => s.id === brand.slicer)?.name}.
						</p>
					{/if}
					<p class="text-xs text-slate-500 dark:text-slate-400">
						{#if preset}
							Everything else is from {slicerName}'s own <strong>{preset.name}</strong>. The profile
							is complete, so you can also pick it for an AMS slot.
						{:else}
							Everything else is from <strong>{base}</strong>, which comes with {slicerName}.
						{/if}
						It's called <strong>{name}</strong>, and fits every color of this filament.
					</p>
					<p class="text-xs text-slate-500 dark:text-slate-400">
						In {slicerName}, choose <strong>File › Import › Import Configs…</strong> and pick the downloaded
						file.
					</p>
					<div class="text-right">
						<button type="button" onclick={download} class="btn-primary">Download .json</button>
					</div>
				{:else if machine}
					<p class="text-sm text-slate-600 dark:text-slate-400">
						{slicerName} has no preset for {filament.material_code} on the {machine} with a {nozzle} mm
						nozzle, so there's nothing to build a profile on.
					</p>
				{/if}
			{/if}
		</div>
	{/if}
</section>
