<script lang="ts">
	import { unsaved } from '#lib/state/unsaved.svelte.ts';
	import Modal from '#lib/components/Modal.svelte';
	import Notice from '#lib/components/Notice.svelte';
	import { inTreeOrder, locationLabel, placeable, roomNote } from '#lib/util/locations.ts';
	import { api } from '#lib/api/client.ts';
	import {
		labelProblem,
		readProblem,
		saveProblem,
		type Problem
	} from '#lib/util/addSpoolErrors.ts';
	import { MAX_LABEL_PHOTOS, shrinkPhoto } from '#lib/util/labelPhoto.ts';
	import { labelMatches, labelQueries, labelSize } from '#lib/util/labelMatch.ts';
	import ColorSwatch from './ColorSwatch.svelte';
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
		SpoolStatus,
		AcquisitionKind,
		Finish,
		FilamentLook,
		MultiColor
	} from '#lib/api/types.ts';
	import AcquisitionFields from './AcquisitionFields.svelte';
	import SpoolKindField from './SpoolKindField.svelte';
	import ReusableSpoolField from './ReusableSpoolField.svelte';
	import SpoolWeightSuggestions from './SpoolWeightSuggestions.svelte';
	import DuplicateMerge from './DuplicateMerge.svelte';
	import ExistingFilament from './ExistingFilament.svelte';
	import CatalogSearch from './CatalogSearch.svelte';
	import { storeName } from '#lib/util/format.ts';
	import { catalogName } from '#lib/util/catalog.ts';
	import FilamentLookFields from './FilamentLookFields.svelte';
	import MaterialPicker from './MaterialPicker.svelte';
	import { finishLabel, guessFinish, guessMultiColor, materialCode } from '#lib/util/finish.ts';
	import { colorList } from '#lib/util/swatch.ts';
	import Help from './Help.svelte';
	import DryerSlotField from './DryerSlotField.svelte';
	import PrinterSlotField from './PrinterSlotField.svelte';
	import { loadPrinters } from '#lib/state/printers.svelte.ts';
	import { untrack } from 'svelte';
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

	type Form = {
		brand_name: string;
		material_code: string;
		product_name: string;
		color_name: string;
		colors: string[];
		finish: Finish | null;
		multi_color: MultiColor | null;
		diameter_mm: number;
		nozzle_temp_min_c: number | null;
		nozzle_temp_max_c: number | null;
		bed_temp_min_c: number | null;
		bed_temp_max_c: number | null;
		print_speed_min_mm_s: number | null;
		print_speed_max_mm_s: number | null;
		drying_temp_c: number | null;
		drying_time_h: number | null;
		image_url: string;
		source_url: string;
		spool_count: number | null;
		initial_weight_g: number | null;
		remaining_weight_g: number | null;
		tare_weight_g: number | null;
		is_refill: boolean;
		purchase_price: number | null;
		purchase_date: string;
		vendor: string;
		acquisition: AcquisitionKind;
		discounted: boolean;
		discount_note: string;
		location_id: string;
		status: SpoolStatus;
		label_code: string;
		lot_number: string;
		notes: string;
	};

	const today = () => new Date().toISOString().slice(0, 10);
	const emptyForm = (): Form => ({
		brand_name: '',
		material_code: 'PLA',
		product_name: '',
		color_name: '',
		colors: [],
		finish: null,
		multi_color: null,
		diameter_mm: 1.75,
		nozzle_temp_min_c: null,
		nozzle_temp_max_c: null,
		bed_temp_min_c: null,
		bed_temp_max_c: null,
		print_speed_min_mm_s: null,
		print_speed_max_mm_s: null,
		drying_temp_c: null,
		drying_time_h: null,
		image_url: '',
		source_url: '',
		spool_count: 1,
		initial_weight_g: 1000,
		remaining_weight_g: null,
		tare_weight_g: null,
		is_refill: false,
		purchase_price: null,
		purchase_date: today(),
		vendor: '',
		acquisition: 'bought',
		discounted: false,
		discount_note: '',
		// The Shelf, once it's known; a link, catalog pick or label keeps it.
		location_id: shelf?.id ?? '',
		status: 'sealed',
		label_code: '',
		lot_number: '',
		notes: ''
	});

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
	let readingLabel = $state(false);
	let labelError = $state<Problem | null>(null);
	let labelInput = $state<HTMLInputElement>();
	// What the label said, and the catalog entries that may be it.
	let labelRead = $state<ParseResult | null>(null);
	let labelFound = $state<CatalogEntry[]>([]);
	// Nothing in the catalog was this label's filament.
	let labelNew = $state(false);
	// New spools go on the shelf unless another location is picked. It's made
	// the first time it's needed.
	let shelf = $state<Location | null>(null);
	$effect(() => {
		if (!open) return;
		api
			.shelf()
			.then((l) => {
				shelf = l;
				if (!form.location_id) form.location_id = l.id;
			})
			.catch(() => (shelf = null));
	});
	$effect(() => {
		if (!open) return;
		api
			.aiStatus()
			.then((r) => (readsLabels = r.reads_labels))
			.catch(() => (readsLabels = false));
	});
	let saving = $state(false);
	let error = $state<Problem | null>(null);
	let parsed = $state<ParseResult | null>(null);
	let form = $state<Form>(emptyForm());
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
		form = emptyForm();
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
		parsing = true;
		error = null;
		try {
			const res = await api.parseUrl(url.trim());
			parsed = res;
			applyDraft(res.draft, res.final_url);
			step = 'review';
		} catch (err) {
			error = readProblem(err);
		} finally {
			parsing = false;
		}
	}

	async function readLabel(files: FileList | null) {
		const picked = Array.from(files ?? []).slice(0, MAX_LABEL_PHOTOS);
		if (labelInput) labelInput.value = '';
		if (!picked.length) return;
		readingLabel = true;
		labelError = null;
		error = null;
		try {
			const photos = await Promise.all(picked.map(shrinkPhoto));
			const res = await api.readLabel(photos);
			labelRead = res;
			labelFound = await catalogFor(res.draft);
			if (labelFound.length) step = 'match';
			else useLabel(true);
		} catch (err) {
			labelError = labelProblem(err);
		} finally {
			readingLabel = false;
		}
	}

	// The catalog entries that are the label's filament: the most exact search
	// that finds any. A catalog that is off or can't be reached finds none.
	async function catalogFor(d: ParseDraft): Promise<CatalogEntry[]> {
		for (const q of labelQueries(d)) {
			try {
				const r = await api.catalog(q, 50);
				if (!r.enabled) return [];
				const found = labelMatches(r.results, d);
				if (found.length) return found;
			} catch {
				return [];
			}
		}
		return [];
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
		if (!d) return;
		form.lot_number = d.lot_number ?? '';
		const fill = [
			'nozzle_temp_min_c',
			'nozzle_temp_max_c',
			'bed_temp_min_c',
			'bed_temp_max_c',
			'drying_temp_c'
		] as const;
		for (const k of fill) if (form[k] == null && d[k] != null) form[k] = d[k];
		if (form.drying_time_h == null && d.drying_time_min != null)
			form.drying_time_h = Math.round((d.drying_time_min / 60) * 10) / 10;
		if (!size && d.nominal_weight_g) form.initial_weight_g = d.nominal_weight_g;
	}

	function applyDraft(d: ParseDraft & FilamentLook, finalUrl: string | null) {
		const f = emptyForm();
		form = {
			...f,
			brand_name: d.brand_name ?? '',
			// A material that isn't in the list yet is added with the spool.
			material_code: (d.material_code && materialCode(d.material_code)) || f.material_code,
			product_name: d.product_name ?? '',
			color_name: d.color_name ?? '',
			colors: colorList(d),
			finish: d.finish ?? null,
			multi_color: d.multi_color ?? null,
			diameter_mm: d.diameter_mm ?? 1.75,
			nozzle_temp_min_c: d.nozzle_temp_min_c,
			nozzle_temp_max_c: d.nozzle_temp_max_c,
			bed_temp_min_c: d.bed_temp_min_c,
			bed_temp_max_c: d.bed_temp_max_c,
			print_speed_min_mm_s: d.print_speed_min_mm_s,
			print_speed_max_mm_s: d.print_speed_max_mm_s,
			drying_temp_c: d.drying_temp_c,
			drying_time_h:
				d.drying_time_min != null ? Math.round((d.drying_time_min / 60) * 10) / 10 : null,
			image_url: d.image_url ?? '',
			// The page it was read from; a catalog match has none, so you can paste one.
			source_url: finalUrl ?? f.source_url,
			initial_weight_g: d.nominal_weight_g ?? 1000,
			purchase_price: d.price,
			// Where the link came from, such as "amazon.com".
			vendor: storeName(finalUrl)
		};
		finishSet = !!d.finish;
		multiSet = !!d.multi_color;
	}

	function applyCatalog(e: CatalogEntry, size: CatalogSize | null) {
		parsed = null;
		applyDraft(
			{
				...e,
				title: null,
				image_url: null,
				diameter_mm: size?.diameter_mm ?? null,
				nominal_weight_g: size?.weight_g ?? null,
				price: null,
				currency: null,
				lot_number: null
			},
			null
		);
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

	const num = (v: number | null | undefined) =>
		v === null || v === undefined || Number.isNaN(v) ? null : v;
	const text = (v: string) => (v.trim() ? v.trim() : null);
	const several = $derived((num(form.spool_count) ?? 1) > 1);
	// Several spools can't share one dryer or printer slot: they go on the shelf.
	$effect(() => {
		if (!several) return;
		untrack(() => {
			if (form.status === 'drying') form.status = 'sealed';
			printerSlot = '';
		});
	});
	// A spool loaded into a printer is open.
	$effect(() => {
		if (printerSlot && untrack(() => form.status) === 'sealed') form.status = 'active';
	});

	/** Where the spool goes once it's saved, as the form says when Save is pressed. */
	interface Placement {
		drying: boolean;
		dryerId: string;
		dryerSlot: number | null;
		temperature: number | null;
		minutes: number | null;
		printerSlot: string;
	}

	/** The drying temperature and time from the form, or why they can't be used. */
	function dryingValues(): { temperature: number | null; minutes: number | null } | string {
		const t = num(form.drying_temp_c);
		const h = num(form.drying_time_h);
		if (t != null && !(t >= 20 && t <= 150))
			return 'The drying temperature is between 20 and 150°C.';
		const minutes = h != null && h > 0 ? Math.round(h * 60) : null;
		if (minutes != null && minutes > 7 * 24 * 60)
			return 'The drying time is at most a week (168 hours).';
		return { temperature: t, minutes };
	}

	/**
	 * Puts the saved spool in the dryer or printer slot picked. Returns what
	 * went wrong, if anything: the spool is saved either way.
	 */
	async function place(spool: Spool, to: Placement): Promise<string | null> {
		try {
			if (to.drying) {
				// The form's drying values, else the filament's (or its material's).
				await api.startDrying({
					spool_ids: [spool.id],
					temperature_c: to.temperature,
					planned_min: to.minutes,
					dryer_id: to.dryerId || null,
					slots:
						to.dryerId && to.dryerSlot != null
							? [{ spool_id: spool.id, slot: to.dryerSlot }]
							: undefined,
					note: null
				});
			} else if (to.printerSlot) {
				const [printerId, slot] = to.printerSlot.split(':');
				await api.setPrinterSlot(printerId, Number(slot), spool.id);
				await loadPrinters(true);
			}
			return null;
		} catch (err) {
			const why = err instanceof Error ? err.message : '';
			return to.drying
				? `The spool is saved, but drying didn't start${why ? `: ${why}` : '.'} Start it from the spool's page.`
				: `The spool is saved, but it couldn't be loaded into the printer${why ? `: ${why}` : '.'} Load it from the spool's page.`;
		}
	}

	async function save(e: SubmitEvent) {
		e.preventDefault();
		if (!form.initial_weight_g) return;
		const count = Math.max(1, Math.floor(num(form.spool_count) ?? 1));
		error = null;
		// Taken now: the dialog may be closed and reset while it saves.
		const drying = form.status === 'drying';
		const values = drying ? dryingValues() : { temperature: null, minutes: null };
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
		const same = (a: string | null | undefined, b: string | null | undefined) =>
			(a ?? '').trim().toLowerCase() === (b ?? '').trim().toLowerCase();
		const stillPicked =
			fromCatalog != null &&
			same(form.brand_name, fromCatalog.brand_name) &&
			same(form.material_code, fromCatalog.material_code) &&
			same(form.product_name, fromCatalog.product_name) &&
			same(form.color_name, fromCatalog.color_name);
		const codes = [
			...new Set([...(barcode ? [barcode] : []), ...(stillPicked ? catalogCodes : [])])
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
			<div class="space-y-2 px-4 pb-4">
				<button
					type="button"
					disabled={readingLabel || parsing}
					class="flex w-full items-center justify-center gap-2 rounded-lg px-4 py-2.5 font-medium text-slate-700 ring-1 ring-slate-300 disabled:opacity-60 dark:text-slate-200 dark:ring-line-strong"
					onclick={() => labelInput?.click()}
				>
					<svg
						viewBox="0 0 24 24"
						class="h-5 w-5"
						fill="none"
						stroke="currentColor"
						stroke-width="1.8"
						aria-hidden="true"
					>
						<path
							d="M4 8.5A2.5 2.5 0 0 1 6.5 6h1.6l1.4-2h5l1.4 2h1.6A2.5 2.5 0 0 1 20 8.5v9a2.5 2.5 0 0 1-2.5 2.5h-11A2.5 2.5 0 0 1 4 17.5z"
						/><circle cx="12" cy="13" r="3.5" />
					</svg>
					{readingLabel ? 'Reading the label…' : 'Read a label'}
				</button>
				<input
					bind:this={labelInput}
					type="file"
					accept="image/*"
					multiple
					class="hidden"
					data-testid="label-photos"
					onchange={(e) => readLabel(e.currentTarget.files)}
				/>
				<p class="text-xs text-slate-500 dark:text-slate-400">
					Take or pick a photo of the spool's label or its box, up to {MAX_LABEL_PHOTOS}. The text
					on it gives the brand, material, color, temperatures and lot number, and you check them
					before saving. If an AI step is set up, it fills in what the text doesn't show.
				</p>
				{#if labelError}{@render problem(labelError)}{/if}
			</div>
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
					class="rounded-lg px-4 py-2.5 font-medium text-slate-700 ring-1 ring-slate-300 dark:text-slate-200 dark:ring-line-strong"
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
						class="font-semibold text-orange-700 hover:underline dark:text-orange-400"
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
						class="font-semibold text-orange-700 hover:underline dark:text-orange-400"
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
		{@const d = labelRead.draft}
		<div class="space-y-4 p-4">
			<p class="text-sm">
				The label says
				<span class="font-medium">
					{[d.brand_name, d.product_name || d.material_code, d.color_name]
						.filter(Boolean)
						.join(' · ')}
				</span>{#if d.lot_number}, lot {d.lot_number}{/if}. These are in the catalog. Pick the one
				it is, and the lot number comes along.
			</p>
			<ul
				class="divide-y divide-slate-200 rounded-xl bg-white ring-1 ring-slate-200 dark:divide-line-soft dark:bg-slate-800 dark:ring-line-strong"
			>
				{#each labelFound as e, i (i)}
					<li class="flex items-start gap-3 px-3 py-2">
						<ColorSwatch of={e} size="sm" label="{e.color_name} swatch" />
						<div class="min-w-0 flex-1">
							<button
								type="button"
								class="block text-left text-sm hover:underline"
								onclick={() => useMatch(e, labelSize(e, d))}
							>
								<span class="font-medium">{e.color_name}</span>
								<span class="text-slate-500 dark:text-slate-400">
									· {e.brand_name}
									{e.product_name}{e.discontinued ? ' · discontinued' : ''} · {catalogName(
										e.source
									)}
								</span>
							</button>
						</div>
					</li>
				{/each}
			</ul>
			<div class="flex flex-col gap-2 sm:flex-row-reverse">
				<button type="button" class="btn-primary py-2.5 text-base" onclick={() => useLabel(false)}>
					None of these: add a new filament from the label
				</button>
				<button
					type="button"
					class="rounded-lg px-4 py-2.5 font-medium text-slate-700 ring-1 ring-slate-300 dark:text-slate-200 dark:ring-line-strong"
					onclick={reset}
				>
					Back
				</button>
			</div>
		</div>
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
						bind:value={form.spool_count}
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
				<label>
					<span class="field-label">Status</span>
					<select bind:value={form.status} class="field mt-1 w-full">
						<!-- A spool going into a printer is open. -->
						{#if !printerSlot}<option value="sealed">Sealed</option>{/if}
						<option value="active">Open</option>
						<!-- One spool only: it takes a dryer slot. -->
						{#if !several}<option value="drying">Drying</option>{/if}
					</select>
				</label>
				<label>
					<span class="field-label">Location</span>
					<select bind:value={form.location_id} class="field mt-1 w-full">
						<option value="">None</option>
						{#if shelf && !locations.some((l) => l.id === shelf?.id)}
							<option value={shelf.id}>{shelf.name}</option>
						{/if}
						{#each inTreeOrder(placeable(locations)) as { location: l } (l.id)}<option value={l.id}>
								{locationLabel(l, locations)}{roomNote(l)}
							</option>{/each}
					</select>
				</label>
				{#if form.status === 'drying'}
					<div class="col-span-2 space-y-2">
						<DryerSlotField bind:dryerId bind:slot={dryerSlot} bind:full={dryerFull} />
						<p class="text-xs text-slate-500 dark:text-slate-400">
							{#if form.drying_temp_c != null || form.drying_time_h != null}
								It dries at the drying temperature and for the drying time above, and starts once
								it's saved.
							{:else}
								It dries at what the filament or its material says, and starts once it's saved. Fill
								in Drying above to set your own.
							{/if}
						</p>
					</div>
				{:else if !several}
					<div class="col-span-2">
						<PrinterSlotField bind:value={printerSlot} />
					</div>
				{/if}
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
					class="rounded-lg px-4 py-2.5 font-medium ring-1 ring-slate-300 dark:ring-line-strong"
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
