<script lang="ts">
	import MenuIcon from '#lib/components/MenuIcon.svelte';
	import Notice from '#lib/components/Notice.svelte';
	import ConfirmInline from '#lib/components/ConfirmInline.svelte';
	import { resolve } from '$app/paths';
	import { page } from '$app/state';
	import { api, ApiError } from '#lib/api/client.ts';
	import type { CustomField, Filament, LabelTemplate, Spool } from '#lib/api/types.ts';
	import ColorSwatch from '#lib/components/ColorSwatch.svelte';
	import LabelDesigner from '#lib/components/LabelDesigner.svelte';
	import SpoolLabel from '#lib/components/SpoolLabel.svelte';
	import {
		LABEL_SIZES,
		labelable,
		labelSize,
		spoolLink,
		validBase,
		type LabelLayout
	} from '#lib/util/label.ts';
	import { normalizeDesign, STANDARD_DESIGN, type LabelDesign } from '#lib/util/labelDesign.ts';
	import { onLiveChange } from '#lib/state/live.ts';
	import { onMount } from 'svelte';

	// The print settings are remembered in this browser only.
	const STORE_KEY = 'rollcall.labels';

	let spools = $state<Spool[]>([]);
	let filaments = $state<Record<string, Filament>>({});
	let selected = $state<string[]>([]);
	let loading = $state(true);
	let error = $state<string | null>(null);
	let pickerOpen = $state(true);
	let q = $state('');

	let sizeId = $state(LABEL_SIZES[0].id);
	let layout = $state<LabelLayout>('printer');
	let base = $state('');

	// Saved designs; 'standard' is the built-in one, at the size chosen above.
	let templates = $state<LabelTemplate[]>([]);
	let customFields = $state<CustomField[]>([]);
	let templateId = $state('standard');
	let designing = $state(false);
	let draft = $state<LabelDesign>(STANDARD_DESIGN);
	let draftName = $state('');
	let designBusy = $state(false);
	let designError = $state<string | null>(null);
	let confirmDeleteTemplate = $state(false);

	onMount(() => {
		base = window.location.origin;
		try {
			const saved = JSON.parse(localStorage.getItem(STORE_KEY) ?? '{}');
			if (typeof saved.sizeId === 'string') sizeId = labelSize(saved.sizeId).id;
			if (saved.layout === 'printer' || saved.layout === 'sheet') layout = saved.layout;
			if (typeof saved.base === 'string' && validBase(saved.base)) base = saved.base;
			if (typeof saved.templateId === 'string') templateId = saved.templateId;
		} catch {
			// Private windows and blocked storage just use the defaults.
		}
		load();
		loadTemplates();
		api
			.customFields()
			.then((f) => (customFields = f))
			.catch(() => {});
		return onLiveChange(['label-templates'], loadTemplates);
	});

	async function loadTemplates() {
		try {
			templates = await api.labelTemplates();
		} catch {
			// The standard design still works.
		}
	}

	$effect(() => {
		const settings = JSON.stringify({ sizeId, layout, base, templateId });
		try {
			localStorage.setItem(STORE_KEY, settings);
		} catch {
			// Not saved; the labels still print.
		}
	});

	async function load() {
		try {
			const all = await api.spools({ include_empty: true });
			spools = all;
			const wanted = (page.url.searchParams.get('ids') ?? '').split(',').filter(Boolean);
			// From a spool or a selection, those are chosen. From the menu nothing is:
			// most visits are for the few new spools, not a label for every one.
			if (wanted.length) {
				selected = all.filter((s) => wanted.includes(s.id)).map((s) => s.id);
				pickerOpen = selected.length === 0;
			}
			error = null;
		} catch (e) {
			error = e instanceof ApiError ? e.message : 'Could not load spools.';
		} finally {
			loading = false;
		}
	}

	const chosen = $derived(spools.filter((s) => selected.includes(s.id)));

	// Fetches each chosen filament once, for the print temperatures.
	$effect(() => {
		const missing = [...new Set(previewed.map((s) => s.filament_id))].filter(
			(id) => !filaments[id]
		);
		if (!missing.length) return;
		Promise.all(missing.map((id) => api.filament(id).catch(() => null))).then((found) => {
			const next = { ...filaments };
			for (const f of found) if (f) next[f.id] = f;
			filaments = next;
		});
	});

	const size = $derived(labelSize(sizeId));
	const template = $derived(templates.find((t) => t.id === templateId) ?? null);
	// What the labels look like: the design being edited, a saved one, or the standard one.
	const design = $derived.by<LabelDesign>(() => {
		if (designing) return normalizeDesign($state.snapshot(draft));
		if (template) return normalizeDesign(template.design);
		return { ...STANDARD_DESIGN, width_mm: size.width_mm, height_mm: size.height_mm };
	});
	// While designing with nothing chosen, preview the first spool.
	const previewed = $derived(designing && !chosen.length ? spools.slice(0, 1) : chosen);

	function startDesign() {
		draft = structuredClone($state.snapshot(design));
		draftName = template?.name ?? '';
		designError = null;
		confirmDeleteTemplate = false;
		designing = true;
	}

	async function saveDesign(asNew: boolean) {
		designBusy = true;
		designError = null;
		try {
			const body = { name: draftName.trim(), design: normalizeDesign($state.snapshot(draft)) };
			const saved =
				template && !asNew
					? await api.updateLabelTemplate(template.id, body)
					: await api.createLabelTemplate(body);
			await loadTemplates();
			templateId = saved.id;
			designing = false;
		} catch (e) {
			designError = e instanceof ApiError ? e.message : 'Could not save the template.';
		} finally {
			designBusy = false;
		}
	}

	async function deleteTemplate() {
		if (!template) return;
		designBusy = true;
		designError = null;
		try {
			await api.deleteLabelTemplate(template.id);
			templates = templates.filter((t) => t.id !== template.id);
			templateId = 'standard';
			designing = false;
		} catch (e) {
			designError = e instanceof ApiError ? e.message : 'Could not delete the template.';
		} finally {
			designBusy = false;
			confirmDeleteTemplate = false;
		}
	}
	const baseOk = $derived(validBase(base));
	const isLocal = $derived(/^https?:\/\/(localhost|127\.|\[::1\])/i.test(base.trim()));

	const shown = $derived.by(() => {
		const needle = q.trim().toLowerCase();
		if (!needle) return spools;
		return spools.filter((s) =>
			[s.color_name, s.brand_name, s.material_code, s.product_name, s.label_code, s.location_name]
				.filter(Boolean)
				.some((v) => v!.toLowerCase().includes(needle))
		);
	});

	function toggle(id: string) {
		selected = selected.includes(id) ? selected.filter((x) => x !== id) : [...selected, id];
	}

	const inStock = $derived(labelable(spools));
	const filtering = $derived(q.trim() !== '');

	/** Every spool in stock; used-up and archived ones are ticked by hand. */
	function selectAll() {
		selected = inStock.map((s) => s.id);
	}

	/** Adds the spools the filter shows to what is chosen. */
	function selectShown() {
		selected = [...new Set([...selected, ...shown.map((s) => s.id)])];
	}

	// One label per page at the label's size for label printers; a grid with
	// cut lines on ordinary paper.
	const pageStyle = $derived(
		layout === 'printer'
			? `<style>@page { size: ${design.width_mm}mm ${design.height_mm}mm; margin: 0; }
				@media print { .label-sheet { display: block; } .label-sheet > :not(:last-child) { break-after: page; } }</style>`
			: `<style>@page { margin: 10mm; }
				@media print { .label-sheet .spool-label { outline: 0.2mm dashed #94a3b8; } }</style>`
	);

	const card =
		'rounded-2xl bg-white p-4 shadow-sm ring-1 ring-slate-200 dark:bg-slate-900 dark:ring-slate-800';
	const pick =
		'rounded-lg px-3 py-2 text-sm font-medium ring-1 ring-slate-300 hover:bg-slate-50 disabled:opacity-50 dark:ring-slate-700 dark:hover:bg-slate-800';
	const input =
		'w-full rounded-lg border-0 bg-white px-3 py-2 text-sm shadow-sm ring-1 ring-slate-300 focus:ring-2 focus:ring-orange-500 dark:bg-slate-800 dark:ring-slate-700';
	const label = 'mb-1 block text-xs font-medium text-slate-600 dark:text-slate-400';
</script>

<svelte:head>
	<title>Labels · Rollcall</title>
	<!-- The @page rules change with the chosen size and layout. -->
	{@html pageStyle}
</svelte:head>

<div class="space-y-4 print:hidden">
	<header class="flex flex-wrap items-center justify-between gap-3">
		<h1 class="text-xl font-bold tracking-tight">Labels</h1>
		<button
			type="button"
			onclick={() => window.print()}
			disabled={!chosen.length || !baseOk}
			class="inline-flex items-center gap-1.5 rounded-lg bg-orange-700 px-4 py-2 text-sm font-semibold text-white shadow-sm hover:bg-orange-800 disabled:opacity-50"
		>
			<MenuIcon name="printer" class="size-4" />Print {chosen.length}
			{chosen.length === 1 ? 'label' : 'labels'}
		</button>
	</header>

	<section class="{card} grid gap-3 sm:grid-cols-3">
		<div>
			<label class={label} for="label-template">Design</label>
			<div class="flex gap-2">
				<select
					id="label-template"
					bind:value={templateId}
					class={input}
					disabled={designing}
					onchange={() => (designing = false)}
				>
					<option value="standard">Standard</option>
					{#each templates as t (t.id)}
						<option value={t.id}>{t.name}</option>
					{/each}
				</select>
				{#if !designing}
					<button
						type="button"
						onclick={startDesign}
						class="inline-flex shrink-0 items-center gap-1.5 rounded-lg px-3 py-2 text-sm font-medium ring-1 ring-slate-300 hover:bg-slate-50 dark:ring-slate-700 dark:hover:bg-slate-800"
					>
						<MenuIcon name="pencil" class="size-4" />{template ? 'Edit' : 'Design your own'}
					</button>
				{/if}
			</div>
		</div>
		{#if !template && !designing}
			<div>
				<label class={label} for="label-size">Label size</label>
				<select id="label-size" bind:value={sizeId} class={input}>
					{#each LABEL_SIZES as s (s.id)}
						<option value={s.id}>{s.name}</option>
					{/each}
				</select>
			</div>
		{/if}
		<div>
			<label class={label} for="label-layout">Print on</label>
			<select id="label-layout" bind:value={layout} class={input}>
				<option value="printer">A label printer, one label per page</option>
				<option value="sheet">Paper, as a sheet to cut out</option>
			</select>
		</div>
		<div>
			<label class={label} for="label-base">QR codes open</label>
			<input
				id="label-base"
				type="url"
				bind:value={base}
				class="{input} font-mono"
				placeholder="http://rollcall.local:8080"
			/>
		</div>
		{#if !baseOk}
			<p class="text-sm text-red-700 sm:col-span-3 dark:text-red-400" role="alert">
				Enter the address you open Rollcall at, starting with http:// or https://.
			</p>
		{:else if isLocal}
			<p class="text-sm text-amber-700 sm:col-span-3 dark:text-amber-400">
				This address only works on this computer. Use the one your phone opens Rollcall at, such as
				its IP address on your network, so the labels scan from your phone.
			</p>
		{/if}
	</section>

	{#if designing}
		<section class="{card} space-y-4">
			<div class="flex flex-wrap items-end gap-3">
				<div class="min-w-48 flex-1">
					<label class={label} for="design-name">Template name</label>
					<input
						id="design-name"
						bind:value={draftName}
						maxlength="60"
						placeholder="Like “Small shelf labels”"
						class={input}
					/>
				</div>
				<div class="flex flex-wrap gap-2">
					<button
						type="button"
						disabled={designBusy || !draftName.trim()}
						onclick={() => saveDesign(false)}
						class="rounded-lg bg-orange-700 px-3 py-2 text-sm font-semibold text-white disabled:opacity-50"
					>
						{template ? 'Save' : 'Save template'}
					</button>
					{#if template}
						<button
							type="button"
							disabled={designBusy || !draftName.trim()}
							onclick={() => saveDesign(true)}
							class="rounded-lg px-3 py-2 text-sm font-medium ring-1 ring-slate-300 hover:bg-slate-50 disabled:opacity-50 dark:ring-slate-700 dark:hover:bg-slate-800"
						>
							Save as new
						</button>
						{#if confirmDeleteTemplate}
							<ConfirmInline
								message="Delete “{template.name}”?"
								busy={designBusy}
								onconfirm={deleteTemplate}
								oncancel={() => (confirmDeleteTemplate = false)}
							/>
						{:else}
							<button
								type="button"
								onclick={() => (confirmDeleteTemplate = true)}
								class="rounded-lg px-3 py-2 text-sm font-medium text-red-700 ring-1 ring-slate-300 hover:bg-red-50 dark:text-red-400 dark:ring-slate-700 dark:hover:bg-red-950"
							>
								Delete
							</button>
						{/if}
					{/if}
					<button
						type="button"
						onclick={() => (designing = false)}
						class="rounded-lg px-3 py-2 text-sm font-medium ring-1 ring-slate-300 hover:bg-slate-50 dark:ring-slate-700 dark:hover:bg-slate-800"
					>
						Cancel
					</button>
				</div>
			</div>
			{#if designError}<p class="text-sm text-red-600 dark:text-red-400" role="alert">
					{designError}
				</p>{/if}
			<div class="grid gap-4 lg:grid-cols-[1fr_auto]">
				<LabelDesigner bind:design={draft} {customFields} />
				{#if previewed[0] && baseOk}
					<div class="lg:sticky lg:top-4 lg:self-start">
						<span class={label}>Preview</span>
						<div class="inline-block shadow-sm ring-1 ring-slate-300">
							<SpoolLabel
								spool={previewed[0]}
								filament={filaments[previewed[0].filament_id] ?? null}
								link={spoolLink(base, resolve('/spools/[id]', { id: previewed[0].id }))}
								{design}
							/>
						</div>
					</div>
				{/if}
			</div>
		</section>
	{/if}

	{#if error}
		<Notice kind="error">
			{error}
		</Notice>
	{/if}

	<section class={card}>
		<div class="flex flex-wrap items-center justify-between gap-2">
			<h2 class="font-semibold">
				{chosen.length} of {spools.length}
				{spools.length === 1 ? 'spool' : 'spools'} chosen
			</h2>
			<button
				type="button"
				onclick={() => (pickerOpen = !pickerOpen)}
				aria-expanded={pickerOpen}
				class="text-sm font-medium text-orange-700 hover:underline dark:text-orange-400"
			>
				{pickerOpen ? 'Hide the list' : 'Choose spools'}
			</button>
		</div>
		{#if pickerOpen}
			<div class="mt-3 flex flex-wrap items-center gap-2">
				<input
					type="search"
					data-shortcut="search"
					bind:value={q}
					placeholder="Filter by color, brand, material…"
					class="{input} max-w-xs"
					aria-label="Filter spools"
				/>
				<button type="button" onclick={selectAll} disabled={!inStock.length} class={pick}>
					Select all in stock
				</button>
				{#if filtering}
					<button type="button" onclick={selectShown} disabled={!shown.length} class={pick}>
						Select shown ({shown.length})
					</button>
				{/if}
				<button
					type="button"
					onclick={() => (selected = [])}
					disabled={!selected.length}
					class={pick}
				>
					Select none
				</button>
			</div>
			{#if !loading && !selected.length && spools.length}
				<p class="mt-2 text-sm text-slate-600 dark:text-slate-300" role="status">
					Nothing is chosen yet. Tick the spools that need a label, or use the buttons above.
				</p>
			{/if}
			{#if loading}
				<p class="py-6 text-center text-sm text-slate-500 dark:text-slate-400">Loading spools…</p>
			{:else if !shown.length}
				<p class="py-6 text-center text-sm text-slate-500 dark:text-slate-400">No spools match.</p>
			{:else}
				<ul class="mt-3 grid max-h-96 gap-1 overflow-y-auto sm:grid-cols-2 lg:grid-cols-3">
					{#each shown as s (s.id)}
						<li>
							<label
								class="flex cursor-pointer items-center gap-2 rounded-lg px-2 py-1.5 hover:bg-slate-50 pointer-coarse:py-3 dark:hover:bg-slate-800"
							>
								<input
									type="checkbox"
									checked={selected.includes(s.id)}
									onchange={() => toggle(s.id)}
									class="size-4 accent-orange-600"
								/>
								<ColorSwatch
									hex={s.color_hex}
									secondary={s.color_hex_secondary}
									size="sm"
									label="{s.color_name} swatch"
								/>
								<span class="min-w-0 truncate text-sm">
									<span class="font-medium">{s.color_name}</span>
									<span class="text-slate-500 dark:text-slate-400">
										· {s.brand_name}
										{s.material_code}{s.label_code ? ` · #${s.label_code}` : ''}
										{s.status === 'empty' || s.status === 'archived' ? ` · ${s.status}` : ''}
									</span>
								</span>
							</label>
						</li>
					{/each}
				</ul>
			{/if}
		{/if}
	</section>

	{#if previewed.length}
		<h2 class="font-semibold">Preview, at the printed size</h2>
	{/if}
</div>

{#if baseOk}
	<div class="label-sheet flex flex-wrap gap-3 print:gap-0">
		{#each previewed as s (s.id)}
			<div class="shadow-sm ring-1 ring-slate-300 print:shadow-none print:ring-0">
				<SpoolLabel
					spool={s}
					filament={filaments[s.filament_id] ?? null}
					link={spoolLink(base, resolve('/spools/[id]', { id: s.id }))}
					{design}
				/>
			</div>
		{/each}
	</div>
{/if}
