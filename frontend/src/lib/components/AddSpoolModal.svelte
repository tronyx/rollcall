<script lang="ts">
	import Notice from '#lib/components/Notice.svelte';
	import { inTreeOrder, locationLabel, placeable, roomNote } from '#lib/util/locations.ts';
	import { api } from '#lib/api/client.ts';
	import { readProblem, saveProblem, type Problem } from '#lib/util/addSpoolErrors.ts';
	import type {
		FieldSource,
		Location,
		Material,
		ParseDraft,
		ParseResult,
		CatalogEntry,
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

	let {
		open = $bindable(false),
		materials,
		locations,
		onCreated,
		onMerged,
		onImportOrder,
		onBuyAgain
	}: {
		open: boolean;
		materials: Material[];
		locations: Location[];
		onCreated: (s: Spool) => void;
		/** The new spool went into an existing entry, which is `s` now. */
		onMerged: (s: Spool) => void;
		/** Opens the order import instead. */
		onImportOrder?: () => void;
		/** Opens "Buy again" for a filament that's already here, instead of this form. */
		onBuyAgain?: (s: Spool) => void;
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
		location_id: '',
		status: 'sealed',
		label_code: '',
		lot_number: '',
		notes: ''
	});

	let dialog: HTMLDialogElement | undefined = $state();
	let step = $state<'url' | 'review' | 'duplicate'>('url');
	// A saved spool that matches others, while we ask whether to merge.
	let created = $state<Spool | null>(null);
	let catalogOff = $state(false);
	let duplicates = $state<Spool[]>([]);
	let url = $state('');
	let parsing = $state(false);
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

	/** A refill has no spool of its own, so the maker's spool weight doesn't apply. */
	function kindChanged(refill: boolean) {
		if (catalogTare == null) return;
		if (refill && form.tare_weight_g === catalogTare) form.tare_weight_g = null;
		if (!refill && form.tare_weight_g == null) form.tare_weight_g = catalogTare;
	}

	$effect(() => {
		if (!dialog) return;
		if (open && !dialog.open) dialog.showModal();
		if (!open && dialog.open) dialog.close();
	});

	function reset() {
		step = 'url';
		created = null;
		duplicates = [];
		url = '';
		parsed = null;
		error = null;
		finishSet = false;
		multiSet = false;
		fromCatalog = null;
		form = emptyForm();
	}

	function close() {
		// Closed without choosing: the new spool stays its own entry.
		if (step === 'duplicate' && created) onCreated(created);
		open = false;
		reset();
	}

	/**
	 * Guessed fields get an amber "check this" hint; values from structured data
	 * don't. A field the page didn't have is only marked as a problem (red) when
	 * the spool can't be saved without it; the rest get a quiet "not found".
	 */
	type Hint = 'missing' | 'optional' | 'check' | null;
	const GUESSY: FieldSource[] = ['url', 'derived', 'page_text', 'llm', 'title'];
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
				currency: null
			},
			null
		);
		// The maker's empty spool; a refill doesn't come with one.
		catalogTare = size?.tare_g ?? null;
		form.tare_weight_g = form.is_refill ? null : catalogTare;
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

	async function save(e: SubmitEvent) {
		e.preventDefault();
		if (!form.initial_weight_g) return;
		const count = Math.max(1, Math.floor(num(form.spool_count) ?? 1));
		saving = true;
		error = null;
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
					source_url: parsed?.final_url ?? (text(url) || null),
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
				status: form.status,
				label_code: text(form.label_code),
				lot_number: text(form.lot_number),
				notes: text(form.notes)
			});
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

	const input =
		'mt-1 w-full rounded-lg border-0 bg-white px-3 py-2 text-sm shadow-sm ring-1 ring-slate-300 focus:ring-2 focus:ring-orange-500 dark:bg-slate-800 dark:ring-slate-700';
	const ringFor = (h: Hint) =>
		h === 'missing' ? '!ring-red-500' : h === 'check' ? '!ring-amber-500' : '';
	const label = 'block text-xs font-medium text-slate-600 dark:text-slate-300';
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
		<legend class={label}>{title} ({unit}) {@render hintBadge(hint(minKey))}</legend>
		<div class="flex items-center gap-1">
			<input
				type="number"
				inputmode="numeric"
				class="{input} {ringFor(hint(minKey))}"
				placeholder="min"
				aria-label="{title} minimum"
				bind:value={form[minKey] as number | null}
			/>
			<span class="mt-1 text-slate-500 dark:text-slate-400" aria-hidden="true">–</span>
			<input
				type="number"
				inputmode="numeric"
				class="{input} {ringFor(hint(maxKey))}"
				placeholder="max"
				aria-label="{title} maximum"
				bind:value={form[maxKey] as number | null}
			/>
		</div>
	</fieldset>
{/snippet}

<dialog
	bind:this={dialog}
	onclose={close}
	class="m-0 mt-auto max-h-[92dvh] w-full max-w-none overflow-y-auto rounded-t-2xl bg-slate-50 p-0 text-slate-900 shadow-2xl backdrop:bg-black/50 sm:m-auto sm:max-w-2xl sm:rounded-2xl dark:bg-slate-900 dark:text-slate-100"
	aria-labelledby="add-spool-title"
>
	<div
		class="sticky top-0 z-10 flex items-center justify-between border-b border-slate-200 bg-slate-50/95 px-4 py-3 backdrop-blur dark:border-slate-800 dark:bg-slate-900/95"
	>
		<h2 id="add-spool-title" class="text-lg font-semibold">
			{step === 'url' ? 'Add spool' : step === 'duplicate' ? 'Spool saved' : 'Review and save'}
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
		<form onsubmit={parse} class="space-y-4 px-4 pb-4">
			<label class="block">
				<span class={label}>Product link (Amazon or manufacturer page)</span>
				<input
					type="url"
					required
					inputmode="url"
					placeholder="https://us.polymaker.com/products/…"
					bind:value={url}
					class={input}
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
					class="rounded-lg bg-orange-700 px-4 py-2.5 font-semibold text-white disabled:opacity-60"
				>
					{parsing ? 'Reading page…' : 'Fetch details'}
				</button>
				<button
					type="button"
					class="rounded-lg px-4 py-2.5 font-medium text-slate-700 ring-1 ring-slate-300 dark:text-slate-200 dark:ring-slate-700"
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
		</form>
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
			{#if parsed}
				<div
					class="flex gap-3 rounded-xl bg-white p-3 ring-1 ring-slate-200 dark:bg-slate-800 dark:ring-slate-700"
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
					class="rounded-lg bg-white px-3 py-2 text-sm ring-1 ring-slate-200 dark:bg-slate-800 dark:ring-slate-700"
				>
					Filled in from {catalogName(fromCatalog.source)}: {fromCatalog.brand_name}
					{fromCatalog.product_name}, {fromCatalog.color_name}. Check the weight and add what you
					paid.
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
					<span class={label}>Brand * {@render hintBadge(hint('brand_name'))}</span>
					<input
						required
						bind:value={form.brand_name}
						class="{input} {ringFor(hint('brand_name'))}"
					/>
				</label>
				<label class="col-span-2 sm:col-span-1">
					<span class={label}>Material * {@render hintBadge(hint('material_code'))}</span>
					<MaterialPicker
						bind:value={form.material_code}
						{materials}
						{input}
						ring={ringFor(hint('material_code'))}
						names
					/>
				</label>
				<label class="col-span-2">
					<span class={label}>Product line {@render hintBadge(hint('product_name'))}</span>
					<input
						bind:value={form.product_name}
						placeholder="e.g. PLA Basic, PolyTerra"
						class="{input} {ringFor(hint('product_name'))}"
					/>
				</label>
				<label class="col-span-2 sm:col-span-1">
					<span class={label}>Color name * {@render hintBadge(hint('color_name'))}</span>
					<input
						required
						bind:value={form.color_name}
						class="{input} {ringFor(hint('color_name'))}"
					/>
				</label>
				<label class="col-span-2 sm:col-span-1">
					<span class={label}>Diameter</span>
					<select bind:value={form.diameter_mm} class={input}>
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
					{input}
					{label}
				>
					{#snippet colorHint()}{@render hintBadge(hint('color_hex'))}{/snippet}
				</FilamentLookFields>
			</section>

			<details
				open={!!parsed}
				class="rounded-xl bg-white p-3 ring-1 ring-slate-200 dark:bg-slate-800/50 dark:ring-slate-700"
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
						<legend class={label}>Drying {@render hintBadge(hint('drying_temp_c'))}</legend>
						<div class="flex items-center gap-1">
							<input
								type="number"
								inputmode="numeric"
								placeholder="°C"
								aria-label="Drying temperature"
								bind:value={form.drying_temp_c}
								class="{input} {ringFor(hint('drying_temp_c'))}"
							/>
							<input
								type="number"
								inputmode="decimal"
								step="0.5"
								placeholder="hours"
								aria-label="Drying hours"
								bind:value={form.drying_time_h}
								class="{input} {ringFor(hint('drying_time_min'))}"
							/>
						</div>
					</fieldset>
				</div>
			</details>

			<section class="grid grid-cols-2 gap-3">
				<h3 class="col-span-2 text-sm font-semibold">This spool</h3>
				<SpoolKindField bind:refill={form.is_refill} onchange={kindChanged} {label} />
				{#if form.is_refill}
					<ReusableSpoolField bind:weight={form.tare_weight_g} {label} {input} />
				{/if}
				<label>
					<span class={label}>How many spools</span>
					<input
						type="number"
						inputmode="numeric"
						min="1"
						max="999"
						step="1"
						bind:value={form.spool_count}
						class={input}
					/>
				</label>
				<label>
					<span class={label}>{several ? 'Net weight per spool (g) *' : 'Net weight (g) *'}</span>
					<input
						type="number"
						inputmode="decimal"
						required
						min="1"
						bind:value={form.initial_weight_g}
						class={input}
					/>
				</label>
				<label>
					<span class={label}>{several ? 'Remaining, all spools (g)' : 'Remaining (g)'}</span>
					<input
						type="number"
						inputmode="decimal"
						min="0"
						placeholder={several ? 'all full' : 'same as net'}
						bind:value={form.remaining_weight_g}
						class={input}
					/>
				</label>
				<label>
					<span class={label}>
						{form.is_refill ? 'Reusable spool weight (g)' : 'Empty spool weight (g)'}
					</span>
					<input
						type="number"
						inputmode="decimal"
						min="0"
						placeholder={form.is_refill ? 'if you weigh it on one' : 'for weigh-ins'}
						bind:value={form.tare_weight_g}
						class={input}
					/>
					{#if form.tare_weight_g == null}
						<span class="mt-1 block text-xs text-slate-500 dark:text-slate-400">
							Needed to use Weigh. Most plastic spools weigh 150–250 g.
						</span>
					{/if}
				</label>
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
					{input}
					{label}
				/>
				<label>
					<span class={label}>Status</span>
					<select bind:value={form.status} class={input}>
						<option value="sealed">Sealed</option>
						<option value="active">Active</option>
						<option value="drying">Drying</option>
					</select>
				</label>
				<label>
					<span class={label}>Location</span>
					<select bind:value={form.location_id} class={input}>
						<option value="">None</option>
						{#each inTreeOrder(placeable(locations)) as { location: l } (l.id)}<option value={l.id}>
								{locationLabel(l, locations)}{roomNote(l)}
							</option>{/each}
					</select>
				</label>
				<label>
					<span class={label}>Label code</span>
					<input bind:value={form.label_code} placeholder="R-0042" class={input} />
				</label>
				<label>
					<span class={label}>Lot number</span>
					<input
						bind:value={form.lot_number}
						placeholder="from the box, optional"
						autocomplete="off"
						class={input}
					/>
				</label>
				<label class="col-span-2">
					<span class={label}>Notes</span>
					<textarea rows="2" bind:value={form.notes} class={input}></textarea>
				</label>
			</section>

			{#if error}{@render problem(error)}{/if}
			<div
				class="sticky bottom-0 -mx-4 flex gap-2 border-t border-slate-200 bg-slate-50/95 px-4 py-3 backdrop-blur dark:border-slate-800 dark:bg-slate-900/95"
			>
				<button
					type="button"
					onclick={reset}
					class="rounded-lg px-4 py-2.5 font-medium ring-1 ring-slate-300 dark:ring-slate-700"
				>
					Back
				</button>
				<button
					type="submit"
					disabled={saving}
					class="flex-1 rounded-lg bg-orange-700 px-4 py-2.5 font-semibold text-white disabled:opacity-60"
				>
					{saving ? 'Saving…' : 'Save spool'}
				</button>
			</div>
		</form>
	{/if}
</dialog>
