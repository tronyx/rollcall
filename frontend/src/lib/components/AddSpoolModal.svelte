<script lang="ts">
	import { unsaved } from '#lib/state/unsaved.svelte.ts';
	import Modal from '#lib/components/Modal.svelte';
	import Notice from '#lib/components/Notice.svelte';
	import { api, isAborted } from '#lib/api/client.ts';
	import { readProblem, saveProblem, type Problem } from '#lib/util/addSpoolErrors.ts';
	import {
		catalogDraft,
		dryingValues,
		emptyForm,
		fillFromLabel,
		formFromDraft,
		num,
		stillPicked,
		text,
		type Form
	} from '#lib/util/addSpoolForm.ts';
	import type {
		FieldSource,
		Location,
		Material,
		ParseDraft,
		ParseResult,
		CatalogEntry,
		CatalogMatch,
		CatalogSize,
		Spool,
		FilamentLook
	} from '#lib/api/types.ts';
	import AcquisitionFields from './AcquisitionFields.svelte';
	import AddSpoolPlacement, { place, type Placement } from './AddSpoolPlacement.svelte';
	import SpoolKindField from './SpoolKindField.svelte';
	import ReusableSpoolField from './ReusableSpoolField.svelte';
	import SpoolWeightSuggestions from './SpoolWeightSuggestions.svelte';
	import DuplicateMerge from './DuplicateMerge.svelte';
	import ExistingFilament from './ExistingFilament.svelte';
	import CatalogSearch from './CatalogSearch.svelte';
	import LabelMatches from './LabelMatches.svelte';
	import LabelPhotoParse from './LabelPhotoParse.svelte';
	import { storeName } from '#lib/util/format.ts';
	import { catalogName } from '#lib/util/catalog.ts';
	import FilamentLookFields from './FilamentLookFields.svelte';
	import MaterialPicker from './MaterialPicker.svelte';
	import { finishLabel, guessFinish, guessMultiColor } from '#lib/util/finish.ts';
	import Help from './Help.svelte';
	const uid = $props.id();

	let {
		open = $bindable(false),
		materials,
		locations,
		onCreated,
		onMerged,
		onImportOrder,
		onImportFile,
		onBuyAgain,
		barcode = null,
		prefill = null,
		draft = null
	}: {
		open: boolean;
		materials: Material[];
		locations: Location[];
		onCreated: (s: Spool) => void;
		/** The new spool went into an existing entry, which is `s` now. */
		onMerged: (s: Spool) => void;
		/** Opens the order import instead. */
		onImportOrder?: () => void;
		/** Opens the import of a file, such as an export from Spoolman. */
		onImportFile?: () => void;
		/** Opens "Add spool(s)" for a filament that's already here, instead of this form. */
		onBuyAgain?: (s: Spool) => void;
		/** A scanned box barcode, linked to the new spool's filament on save. */
		barcode?: string | null;
		/** The catalog filament and size a scanned box is: the form opens filled in from it. */
		prefill?: CatalogMatch | null;
		/** A filament read from a tag Rollcall didn't write: the form opens filled in from it. */
		draft?: (ParseDraft & FilamentLook) | null;
	} = $props();

	let step = $state<'url' | 'match' | 'review' | 'duplicate' | 'saved'>('url');
	// Where a new spool goes besides its location: a dryer, to dry now, or a
	// printer slot ("printerId:slot"). One spool only: each takes a slot.
	let dryerId = $state('');
	let dryerSlot = $state<number | null>(null);
	// The dryer picked has no free slot.
	let dryerFull = $state(false);
	let printerSlot = $state('');
	// What went wrong putting a saved spool in its dryer or printer.
	let placeProblem = $state<string | null>(null);
	// A saved spool that matches others, while we ask whether to merge.
	let created = $state<Spool | null>(null);
	let catalogOff = $state(false);
	let duplicates = $state<Spool[]>([]);
	let url = $state('');
	let parsing = $state(false);
	// Read a label: offered when the server says it reads labels, with or without an AI step.
	let readsLabels = $state(false);
	let labelError = $state<Problem | null>(null);
	// What the label said, and the catalog entries that may be it.
	let labelRead = $state<ParseResult | null>(null);
	let labelFound = $state<CatalogEntry[]>([]);
	// Nothing in the catalog was this label's filament.
	let labelNew = $state(false);
	// New spools go on the shelf unless another location is picked. It's made
	// the first time it's needed.
	let shelf = $state<Location | null>(null);
	// Each time it opens: the shelf, and whether labels can be read. Closing
	// it (or opening it again) cancels what hasn't answered yet, so a late
	// answer from an earlier opening is never used.
	$effect(() => {
		if (!open) return;
		const stop = new AbortController();
		const { signal } = stop;
		api
			.shelf({ signal })
			.then((l) => {
				if (signal.aborted) return;
				shelf = l;
				if (!form.location_id) form.location_id = l.id;
			})
			.catch((e) => {
				if (!signal.aborted && !isAborted(e)) shelf = null;
			});
		api
			.aiStatus({ signal })
			.then((r) => {
				if (!signal.aborted) readsLabels = r.reads_labels;
			})
			.catch((e) => {
				if (!signal.aborted && !isAborted(e)) readsLabels = false;
			});
		return () => stop.abort();
	});
	// What a product page or label is read for: aborted when the dialog is
	// closed or starts again, so a read that answers late changes nothing.
	let lookup = $state.raw(new AbortController());
	let saving = $state(false);
	let error = $state<Problem | null>(null);
	let parsed = $state<ParseResult | null>(null);
	const blankForm = () => emptyForm(shelf?.id ?? '');
	let form = $state<Form>(blankForm());
	// Until someone picks a finish (or the catalog gives one), it follows the
	// names: "Silk Gold" is silk. The same for how several colors sit together.
	let finishSet = $state(false);
	let multiSet = $state(false);
	const names = $derived([form.product_name, form.color_name]);
	const finish = $derived(finishSet ? form.finish : guessFinish(form.material_code, names));
	const multi = $derived(multiSet ? form.multi_color : guessMultiColor(names));
	// The catalog color the form was filled from, if any.
	let fromCatalog = $state<CatalogEntry | null>(null);
	// The empty spool weight the catalog gave, if any.
	let catalogTare: number | null = null;
	// The box barcodes of the catalog size picked, linked on save.
	let catalogCodes: string[] = [];

	// Opened for a scanned box the catalog knows: start from that, once,
	// so "Back" still leads to the other ways to add one.
	let prefilled = false;
	$effect(() => {
		if (!open) {
			prefilled = false;
			return;
		}
		if (prefill && !prefilled) {
			prefilled = true;
			applyCatalog(prefill.entry, prefill.size);
		} else if (draft && !prefilled) {
			prefilled = true;
			parsed = null;
			fromCatalog = null;
			applyDraft(draft, null);
			step = 'review';
		}
	});

	/** A refill has no spool of its own, so the maker's spool weight doesn't apply. */
	function kindChanged(refill: boolean) {
		if (catalogTare == null) return;
		if (refill && form.tare_weight_g === catalogTare) form.tare_weight_g = null;
		if (!refill && form.tare_weight_g == null) form.tare_weight_g = catalogTare;
	}

	// Something typed, read or picked that isn't a spool yet.
	unsaved(() => open && !created && (step !== 'url' || !!url.trim()), 'the new spool');

	function reset() {
		lookup.abort();
		lookup = new AbortController();
		parsing = false;
		step = 'url';
		created = null;
		duplicates = [];
		url = '';
		parsed = null;
		error = null;
		labelError = null;
		labelRead = null;
		labelFound = [];
		labelNew = false;
		finishSet = false;
		multiSet = false;
		fromCatalog = null;
		catalogCodes = [];
		form = blankForm();
		dryerId = '';
		dryerSlot = null;
		printerSlot = '';
		placeProblem = null;
	}

	function close() {
		// Closed without choosing: the new spool stays its own entry.
		if ((step === 'duplicate' || step === 'saved') && created) onCreated(created);
		open = false;
		reset();
	}

	/**
	 * Guessed fields get an amber "check this" hint; values from structured data
	 * don't. A field the page didn't have is only marked as a problem (red) when
	 * the spool can't be saved without it; the rest get a quiet "not found".
	 */
	type Hint = 'missing' | 'optional' | 'check' | null;
	const GUESSY: FieldSource[] = ['url', 'derived', 'page_text', 'ocr', 'llm', 'title'];
	const REQUIRED: (keyof ParseDraft)[] = ['brand_name', 'material_code', 'color_name'];
	function hint(field: keyof ParseDraft): Hint {
		if (!parsed) return null;
		const src = parsed.sources[field];
		if (!src) {
			if (!parsed.missing.includes(field)) return null;
			return REQUIRED.includes(field) ? 'missing' : 'optional';
		}
		return GUESSY.includes(src) ? 'check' : null;
	}

	async function parse(e: SubmitEvent) {
		e.preventDefault();
		const { signal } = lookup;
		parsing = true;
		error = null;
		try {
			const res = await api.parseUrl(url.trim(), { signal });
			if (signal.aborted) return;
			parsed = res;
			applyDraft(res.draft, res.final_url);
			step = 'review';
		} catch (err) {
			if (!signal.aborted) error = readProblem(err);
		} finally {
			if (!signal.aborted) parsing = false;
		}
	}

	// What a label said: one of the catalog entries found, if any, or a new filament.
	function labelFoundIn(found: CatalogEntry[]) {
		labelFound = found;
		if (labelFound.length) step = 'match';
		else useLabel(true);
	}

	// A new filament, filled in from what the label said.
	function useLabel(nothingFound: boolean) {
		if (!labelRead) return;
		parsed = labelRead;
		fromCatalog = null;
		applyDraft(labelRead.draft, null);
		form.lot_number = labelRead.draft.lot_number ?? '';
		labelNew = nothingFound;
		step = 'review';
	}

	// The catalog's record, with what only the label knows: the lot number,
	// and any setting the catalog leaves out.
	function useMatch(e: CatalogEntry, size: CatalogSize | null) {
		const d = labelRead?.draft;
		applyCatalog(e, size);
		if (d) fillFromLabel(form, d, size);
	}

	function applyDraft(d: ParseDraft & FilamentLook, finalUrl: string | null) {
		form = formFromDraft(d, finalUrl, shelf?.id ?? '');
		finishSet = !!d.finish;
		multiSet = !!d.multi_color;
	}

	function applyCatalog(e: CatalogEntry, size: CatalogSize | null) {
		parsed = null;
		applyDraft(catalogDraft(e, size), null);
		// The maker's empty spool; a refill doesn't come with one.
		catalogTare = size?.tare_g ?? null;
		form.tare_weight_g = form.is_refill ? null : catalogTare;
		catalogCodes = size?.barcodes ?? [];
		fromCatalog = e;
		step = 'review';
	}

	const ESSENTIALS: (keyof ParseDraft)[] = [
		'brand_name',
		'material_code',
		'color_name',
		'nozzle_temp_min_c',
		'bed_temp_min_c'
	];
	const essentialsMissing = $derived(
		parsed ? ESSENTIALS.filter((f) => parsed!.missing.includes(f)).length : 0
	);

	const isSeveral = (count: number | null) => (num(count) ?? 1) > 1;
	const several = $derived(isSeveral(form.spool_count));
	// Several spools can't share one dryer or printer slot: they go on the shelf.
	function setSpoolCount(v: number | null) {
		form.spool_count = v;
		if (!isSeveral(v)) return;
		if (form.status === 'drying') form.status = 'sealed';
		printerSlot = '';
	}

	async function save(e: SubmitEvent) {
		e.preventDefault();
		if (!form.initial_weight_g) return;
		const count = Math.max(1, Math.floor(num(form.spool_count) ?? 1));
		error = null;
		// Taken now: the dialog may be closed and reset while it saves.
		const drying = form.status === 'drying';
		const values = drying ? dryingValues(form) : { temperature: null, minutes: null };
		if (typeof values === 'string') {
			error = {
				message: values,
				next: 'Change it under Drying, or clear it to use the filament’s.'
			};
			return;
		}
		if (drying && dryerId && dryerFull) {
			error = {
				message: 'Every slot of that dryer is in use.',
				next: 'Pick another dryer, or Not said, or end a run first.'
			};
			return;
		}
		const to: Placement = {
			drying,
			dryerId,
			dryerSlot,
			...values,
			printerSlot: drying ? '' : printerSlot
		};
		saving = true;
		// The scanned code, then the catalog size's: each linked to the new
		// spool's filament unless you've linked it to another already.
		// The catalog's codes only while it's still the filament picked: one
		// renamed after the pick is another filament, not that box.
		const codes = [
			...new Set([
				...(barcode ? [barcode] : []),
				...(stillPicked(form, fromCatalog) ? catalogCodes : [])
			])
		];
		try {
			const usedLlm = parsed && Object.values(parsed.sources).includes('llm');
			const spool = await api.createSpool({
				filament: {
					brand_name: form.brand_name.trim(),
					material_code: form.material_code,
					product_name: text(form.product_name),
					color_name: form.color_name.trim(),
					color_hexes: form.colors,
					multi_color: form.colors.length > 1 ? multi : null,
					finish,
					diameter_mm: form.diameter_mm,
					nominal_weight_g: num(form.initial_weight_g),
					nozzle_temp_min_c: num(form.nozzle_temp_min_c),
					nozzle_temp_max_c: num(form.nozzle_temp_max_c),
					bed_temp_min_c: num(form.bed_temp_min_c),
					bed_temp_max_c: num(form.bed_temp_max_c),
					print_speed_min_mm_s: num(form.print_speed_min_mm_s),
					print_speed_max_mm_s: num(form.print_speed_max_mm_s),
					drying_temp_c: num(form.drying_temp_c),
					drying_time_min: form.drying_time_h ? Math.round(form.drying_time_h * 60) : null,
					source_url: text(form.source_url) ?? parsed?.final_url ?? (text(url) || null),
					image_url: text(form.image_url),
					density_g_cm3: fromCatalog?.density_g_cm3 ?? null,
					td_value: fromCatalog?.td_value ?? null,
					typical_tare_g: fromCatalog ? catalogTare : null,
					spec_source: parsed ? (usedLlm ? 'llm' : 'scraped') : fromCatalog ? 'scraped' : 'manual',
					scrape_raw: parsed ?? undefined
				},
				initial_weight_g: Math.round(form.initial_weight_g * count * 10) / 10,
				remaining_weight_g: num(form.remaining_weight_g),
				spool_count: count,
				tare_weight_g: num(form.tare_weight_g),
				is_refill: form.is_refill,
				purchase_price: num(form.purchase_price),
				currency: parsed?.draft.currency ?? null,
				purchase_date: form.purchase_date || null,
				vendor: text(form.vendor),
				acquisition: form.acquisition,
				discounted: form.discounted,
				discount_note: form.discounted ? text(form.discount_note) : null,
				location_id: form.location_id || null,
				// Drying starts once it's saved, so it's saved open.
				status: drying || to.printerSlot ? 'active' : form.status,
				label_code: text(form.label_code),
				lot_number: text(form.lot_number),
				notes: text(form.notes),
				...(codes.length ? { barcodes: codes } : {})
			});
			if (to.drying || to.printerSlot) {
				const problem = await place(spool, to);
				// A spool in a dryer or printer is one on its own: no merging it into another entry.
				const now = await api.spool(spool.id).catch(() => spool);
				// Closed while it saved: the list still hears of it.
				if (!open) {
					onCreated(now);
					return;
				}
				if (problem) {
					created = now;
					placeProblem = problem;
					step = 'saved';
					return;
				}
				onCreated(now);
				close();
				return;
			}
			const dups = await api.spoolDuplicates(spool.id).catch(() => []);
			if (dups.length > 0) {
				created = spool;
				duplicates = dups;
				step = 'duplicate';
				return;
			}
			onCreated(spool);
			close();
		} catch (err) {
			error = saveProblem(err);
		} finally {
			saving = false;
		}
	}

	const ringFor = (h: Hint) =>
		h === 'missing' ? '!ring-red-500' : h === 'check' ? '!ring-amber-500' : '';
</script>

{#snippet problem(p: Problem)}
	<Notice kind="error">
		<p class="font-medium">{p.message}</p>
		<p class="mt-0.5">{p.next}</p>
	</Notice>
{/snippet}

{#snippet hintBadge(h: Hint)}
	{#if h === 'missing'}<span class="ml-1 text-red-700 dark:text-red-400">not found</span>{/if}
	{#if h === 'optional'}<span class="ml-1 font-normal text-slate-500 dark:text-slate-400">
			not found, optional
		</span>{/if}
	{#if h === 'check'}<span class="ml-1 text-amber-700 dark:text-amber-400">check</span>{/if}
{/snippet}

{#snippet rangeField(
	title: string,
	unit: string,
	minKey: keyof Form & keyof ParseDraft,
	maxKey: keyof Form & keyof ParseDraft
)}
	<fieldset>
		<legend class="field-label">{title} ({unit}) {@render hintBadge(hint(minKey))}</legend>
		<div class="flex items-center gap-1">
			<input
				type="number"
				inputmode="numeric"
				class="field mt-1 w-full {ringFor(hint(minKey))}"
				placeholder="min"
				aria-label="{title} minimum"
				bind:value={form[minKey] as number | null}
			/>
			<span class="mt-1 text-slate-500 dark:text-slate-400" aria-hidden="true">–</span>
			<input
				type="number"
				inputmode="numeric"
				class="field mt-1 w-full {ringFor(hint(maxKey))}"
				placeholder="max"
				aria-label="{title} maximum"
				bind:value={form[maxKey] as number | null}
			/>
		</div>
	</fieldset>
{/snippet}

<Modal
	bind:open
	title={step === 'url'
		? 'Add spool'
		: step === 'match'
			? 'Is it one of these?'
			: step === 'duplicate' || step === 'saved'
				? 'Spool saved'
				: 'Review and save'}
	width="2xl"
	padded={false}
	onclose={close}
>
	{#if step === 'url'}
		<div class="space-y-4 p-4">
			<CatalogSearch onpick={applyCatalog} bind:off={catalogOff} />
			{#if !catalogOff}
				<div class="flex items-center gap-3 text-xs text-slate-500 dark:text-slate-400 uppercase">
					<span class="h-px flex-1 bg-slate-200 dark:bg-slate-700"></span>or
					<span class="h-px flex-1 bg-slate-200 dark:bg-slate-700"></span>
				</div>
			{/if}
		</div>
		{#if readsLabels}
			<LabelPhotoParse
				bind:error={labelError}
				disabled={parsing}
				signal={lookup.signal}
				onstart={() => (error = null)}
				onread={(r) => (labelRead = r)}
				onfound={labelFoundIn}
			/>
			<div
				class="flex items-center gap-3 px-4 pb-4 text-xs text-slate-500 uppercase dark:text-slate-400"
			>
				<span class="h-px flex-1 bg-slate-200 dark:bg-slate-700"></span>or
				<span class="h-px flex-1 bg-slate-200 dark:bg-slate-700"></span>
			</div>
		{/if}
		<form onsubmit={parse} class="space-y-4 px-4 pb-4">
			<label class="block">
				<span class="field-label">Product link (Amazon or manufacturer page)</span>
				<input
					type="url"
					required
					inputmode="url"
					placeholder="https://us.polymaker.com/products/…"
					bind:value={url}
					class="field mt-1 w-full"
				/>
			</label>
			<p class="text-xs text-slate-500 dark:text-slate-400">
				Rollcall reads the page and fills in what it can. You review everything before saving.
			</p>
			{#if error}{@render problem(error)}{/if}
			<div class="flex flex-col gap-2 sm:flex-row-reverse">
				<button
					type="submit"
					disabled={parsing}
					class="btn-primary py-2.5 text-base disabled:opacity-60"
				>
					{parsing ? 'Reading page…' : 'Fetch details'}
				</button>
				<button
					type="button"
					class="rounded-lg px-4 py-2.5 font-medium text-slate-700 ring-1 ring-line-strong dark:text-slate-200"
					onclick={() => (step = 'review')}
				>
					Enter manually
				</button>
			</div>
			{#if onImportOrder}
				<p class="text-center text-sm text-slate-600 dark:text-slate-300">
					Bought several?
					<button
						type="button"
						class="font-semibold text-accent-700 hover:underline dark:text-accent-400"
						onclick={() => {
							close();
							onImportOrder?.();
						}}
					>
						Paste the order email
					</button>
				</p>
			{/if}
			{#if onImportFile}
				<p class="text-center text-sm text-slate-600 dark:text-slate-300">
					Coming from Spoolman or another app?
					<button
						type="button"
						class="font-semibold text-accent-700 hover:underline dark:text-accent-400"
						onclick={() => {
							close();
							onImportFile?.();
						}}
					>
						Import a file
					</button>
				</p>
			{/if}
		</form>
	{:else if step === 'match' && labelRead}
		<LabelMatches
			draft={labelRead.draft}
			found={labelFound}
			onpick={useMatch}
			onnew={() => useLabel(false)}
			onback={reset}
		/>
	{:else if step === 'saved' && created}
		<div class="space-y-4 p-4">
			<Notice kind="error"><p>{placeProblem}</p></Notice>
			<div class="flex justify-end">
				<button type="button" class="btn-primary" onclick={close}>Done</button>
			</div>
		</div>
	{:else if step === 'duplicate' && created}
		<div class="p-4">
			<DuplicateMerge
				spool={created}
				candidates={duplicates}
				fresh
				onMerged={(s) => {
					created = null;
					onMerged(s);
					close();
				}}
				onSkip={close}
			/>
		</div>
	{:else}
		<form onsubmit={save} class="space-y-5 p-4">
			{#if labelNew}
				<Notice kind="info">
					Nothing in the catalog matches this label, so it's a new filament, filled in from what the
					label says. Check it before saving.
				</Notice>
			{/if}
			{#if parsed}
				<div
					class="flex gap-3 rounded-xl bg-white p-3 ring-1 ring-slate-200 dark:bg-slate-800 dark:ring-line-strong"
				>
					{#if form.image_url}
						<img
							src={form.image_url}
							alt=""
							width="64"
							height="64"
							class="size-16 shrink-0 rounded-lg object-cover"
							referrerpolicy="no-referrer"
						/>
					{/if}
					<div class="min-w-0 text-sm">
						<p class="line-clamp-2 font-medium">{parsed.draft.title ?? parsed.url}</p>
						<p
							class="mt-1 text-xs {parsed.complete
								? 'text-emerald-700 dark:text-emerald-400'
								: 'text-amber-700 dark:text-amber-400'}"
						>
							{parsed.complete
								? 'All key details found. Give them a quick look.'
								: `${essentialsMissing} key ${essentialsMissing === 1 ? "detail wasn't" : "details weren't"} found. ${essentialsMissing === 1 ? "It's" : "They're"} marked below; fill in what you know.`}
						</p>
					</div>
				</div>
				{#each parsed.warnings as w (w)}
					<Notice kind="warning">
						{w}
					</Notice>
				{/each}
			{:else if fromCatalog}
				<p
					class="rounded-lg bg-white px-3 py-2 text-sm ring-1 ring-slate-200 dark:bg-slate-800 dark:ring-line-strong"
				>
					Filled in from {catalogName(fromCatalog.source)}: {fromCatalog.brand_name}
					{fromCatalog.product_name}, {fromCatalog.color_name}{#if labelRead}, with the lot number
						from the label{/if}. Check the weight and add what you paid.
				</p>
			{/if}

			{#if onBuyAgain}
				<ExistingFilament
					brand={form.brand_name}
					material={form.material_code}
					product={form.product_name}
					color={form.color_name}
					onBuyAgain={(s) => {
						close();
						onBuyAgain(s);
					}}
				/>
			{/if}

			<section class="grid grid-cols-2 gap-3">
				<h3 class="col-span-2 text-sm font-semibold">Filament</h3>
				<label class="col-span-2 sm:col-span-1">
					<span class="field-label">Brand * {@render hintBadge(hint('brand_name'))}</span>
					<input
						required
						bind:value={form.brand_name}
						class="field mt-1 w-full {ringFor(hint('brand_name'))}"
					/>
				</label>
				<label class="col-span-2 sm:col-span-1">
					<span class="field-label">Material * {@render hintBadge(hint('material_code'))}</span>
					<MaterialPicker
						bind:value={form.material_code}
						{materials}
						ring={ringFor(hint('material_code'))}
						names
					/>
				</label>
				<label class="col-span-2">
					<span class="field-label">Product line {@render hintBadge(hint('product_name'))}</span>
					<input
						bind:value={form.product_name}
						placeholder="e.g. PLA Basic, PolyTerra"
						class="field mt-1 w-full {ringFor(hint('product_name'))}"
					/>
				</label>
				<label class="col-span-2">
					<span class="field-label">Product page</span>
					<input
						type="url"
						inputmode="url"
						bind:value={form.source_url}
						onchange={() => {
							if (!form.vendor.trim()) form.vendor = storeName(form.source_url.trim());
						}}
						placeholder="https://… (where you'd buy it again)"
						class="field mt-1 w-full"
					/>
				</label>
				<label class="col-span-2 sm:col-span-1">
					<span class="field-label">Color name * {@render hintBadge(hint('color_name'))}</span>
					<input
						required
						bind:value={form.color_name}
						class="field mt-1 w-full {ringFor(hint('color_name'))}"
					/>
				</label>
				<label class="col-span-2 sm:col-span-1">
					<span class="field-label">Diameter</span>
					<select bind:value={form.diameter_mm} class="field mt-1 w-full">
						<option value={1.75}>1.75 mm</option>
						<option value={2.85}>2.85 mm</option>
						<option value={3}>3.00 mm</option>
					</select>
				</label>
				<FilamentLookFields
					bind:colors={form.colors}
					bind:multi={
						() => multi,
						(v) => {
							form.multi_color = v;
							multiSet = true;
						}
					}
					bind:finish={
						() => finish,
						(v) => {
							form.finish = v;
							finishSet = true;
						}
					}
					name={form.color_name}
					td={fromCatalog?.td_value}
					finishNote={!finishSet && finish
						? `${finishLabel(finish)}, going by the name. Change it if that's wrong.`
						: ''}
				>
					{#snippet colorHint()}{@render hintBadge(hint('color_hex'))}{/snippet}
				</FilamentLookFields>
			</section>

			<details
				open={!!parsed}
				class="rounded-xl bg-white p-3 ring-1 ring-slate-200 dark:bg-slate-800/50 dark:ring-line-strong"
			>
				<summary class="cursor-pointer text-sm font-semibold">Manufacturer print settings</summary>
				<div class="mt-3 grid grid-cols-1 gap-3 sm:grid-cols-2">
					{@render rangeField('Nozzle temp', '°C', 'nozzle_temp_min_c', 'nozzle_temp_max_c')}
					{@render rangeField('Bed temp', '°C', 'bed_temp_min_c', 'bed_temp_max_c')}
					{@render rangeField(
						'Print speed',
						'mm/s',
						'print_speed_min_mm_s',
						'print_speed_max_mm_s'
					)}
					<fieldset>
						<legend class="field-label">Drying {@render hintBadge(hint('drying_temp_c'))}</legend>
						<div class="flex items-center gap-1">
							<input
								type="number"
								inputmode="numeric"
								placeholder="°C"
								aria-label="Drying temperature"
								bind:value={form.drying_temp_c}
								class="field mt-1 w-full {ringFor(hint('drying_temp_c'))}"
							/>
							<input
								type="number"
								inputmode="decimal"
								step="0.5"
								placeholder="hours"
								aria-label="Drying hours"
								bind:value={form.drying_time_h}
								class="field mt-1 w-full {ringFor(hint('drying_time_min'))}"
							/>
						</div>
					</fieldset>
				</div>
			</details>

			<section class="grid grid-cols-2 gap-3">
				<h3 class="col-span-2 text-sm font-semibold">This spool</h3>
				<SpoolKindField bind:refill={form.is_refill} onchange={kindChanged} />
				{#if form.is_refill}
					<ReusableSpoolField bind:weight={form.tare_weight_g} />
				{/if}
				<div>
					<span class="flex items-center gap-1">
						<label for="{uid}-spool-count" class="field-label">How many spools</label>
						<Help id="spool.count" label="How many spools" />
					</span>
					<input
						id="{uid}-spool-count"
						type="number"
						inputmode="numeric"
						min="1"
						max="999"
						step="1"
						bind:value={() => form.spool_count, setSpoolCount}
						class="field mt-1 w-full"
					/>
				</div>
				<div>
					<span class="flex items-center gap-1">
						<label for="{uid}-spool-netWeight" class="field-label">
							{several ? 'Net weight per spool (g) *' : 'Net weight (g) *'}
						</label>
						<Help id="spool.netWeight" label="Net weight" />
					</span>
					<input
						id="{uid}-spool-netWeight"
						type="number"
						inputmode="decimal"
						required
						min="1"
						bind:value={form.initial_weight_g}
						class="field mt-1 w-full"
					/>
				</div>
				<div>
					<span class="flex items-center gap-1">
						<label for="{uid}-spool-remaining" class="field-label">
							{several ? 'Remaining, all spools (g)' : 'Remaining (g)'}
						</label>
						<Help id="spool.remaining" label="Remaining" />
					</span>
					<input
						id="{uid}-spool-remaining"
						type="number"
						inputmode="decimal"
						min="0"
						placeholder={several ? 'all full' : 'same as net'}
						bind:value={form.remaining_weight_g}
						class="field mt-1 w-full"
					/>
				</div>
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
						placeholder={form.is_refill ? 'if you weigh it on one' : 'for weigh-ins'}
						bind:value={form.tare_weight_g}
						class="field mt-1 w-full"
					/>
					{#if form.tare_weight_g == null}
						<span class="mt-1 block text-xs text-slate-500 dark:text-slate-400">
							Needed to use Weigh. Most plastic spools weigh 150–250 g.
						</span>
					{/if}
				</div>
				{#if !form.is_refill}
					<SpoolWeightSuggestions
						bind:weight={form.tare_weight_g}
						brand={form.brand_name}
						material={form.material_code}
					/>
				{/if}
				<AcquisitionFields
					bind:acquisition={form.acquisition}
					bind:date={form.purchase_date}
					bind:from={form.vendor}
					bind:price={form.purchase_price}
					bind:discounted={form.discounted}
					bind:discountNote={form.discount_note}
					count={Math.max(1, Math.floor(num(form.spool_count) ?? 1))}
				/>
				<AddSpoolPlacement
					bind:status={form.status}
					bind:locationId={form.location_id}
					bind:dryerId
					bind:dryerSlot
					bind:full={dryerFull}
					bind:printerSlot
					{several}
					{shelf}
					{locations}
					ownDrying={form.drying_temp_c != null || form.drying_time_h != null}
				/>
				<div>
					<span class="flex items-center gap-1">
						<label for="{uid}-spool-labelCode" class="field-label">Label code</label>
						<Help id="spool.labelCode" label="Label code" />
					</span>
					<input
						id="{uid}-spool-labelCode"
						bind:value={form.label_code}
						placeholder="R-0042"
						class="field mt-1 w-full"
					/>
				</div>
				<div>
					<span class="flex items-center gap-1">
						<label for="{uid}-spool-lot" class="field-label">Lot number</label>
						<Help id="spool.lot" label="Lot number" />
					</span>
					<input
						id="{uid}-spool-lot"
						bind:value={form.lot_number}
						placeholder="from the box, optional"
						autocomplete="off"
						class="field mt-1 w-full"
					/>
				</div>
				<label class="col-span-2">
					<span class="field-label">Notes</span>
					<textarea rows="2" bind:value={form.notes} class="field mt-1 w-full"></textarea>
				</label>
			</section>

			{#if error}{@render problem(error)}{/if}
			<div
				class="sticky bottom-0 -mx-4 flex gap-2 border-t border-slate-200 bg-slate-50/95 px-4 py-3 backdrop-blur dark:border-line-soft dark:bg-slate-900/95"
			>
				<button
					type="button"
					onclick={reset}
					class="rounded-lg px-4 py-2.5 font-medium ring-1 ring-line-strong"
				>
					Back
				</button>
				<button
					type="submit"
					disabled={saving}
					class="btn-primary flex-1 py-2.5 text-base disabled:opacity-60"
				>
					{saving ? 'Saving…' : 'Save spool'}
				</button>
			</div>
		</form>
	{/if}
</Modal>
