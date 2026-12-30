<script lang="ts">
	import PageTitle from '#lib/components/PageTitle.svelte';
	// How much to charge for a print: what it costs to make (filament,
	// electricity, the printer's wear, your time, failed prints and extras),
	// then fees, profit and tax. A model from the library fills in its
	// filament and print time; anything can be typed in instead.
	import { goto } from '$app/navigation';
	import { page } from '$app/state';
	import { resolve } from '$app/paths';
	import { onMount } from 'svelte';
	import { api } from '#lib/api/client.ts';
	import type { LibraryModel, LibraryModelDetail, Print, Printer, Spool } from '#lib/api/types.ts';
	import ColorSwatch from '#lib/components/ColorSwatch.svelte';
	import Notice from '#lib/components/Notice.svelte';
	import { money } from '#lib/util/format.ts';
	import { checkStock, needsOf, needsSources, perGram, powerOf } from '#lib/util/modelNeeds.ts';
	import SpoolPicker from '#lib/components/SpoolPicker.svelte';
	import { canWorkShop } from '#lib/state/prefs.svelte.ts';
	import { productSearch } from '#lib/util/products.ts';
	import { spoolLabel } from '#lib/util/prints.ts';
	import { isSliced } from '#lib/util/modelNeeds.ts';
	import {
		DEFAULT_RATES,
		quote,
		readRates,
		type ExtraLine,
		type FilamentLine,
		type Rates
	} from '#lib/util/priceCalc.ts';
	import Help from '#lib/components/Help.svelte';
	const uid = $props.id();

	const RATES_KEY = 'rollcall.priceRates';

	let models = $state<LibraryModel[]>([]);
	let printers = $state<Printer[]>([]);
	let spools = $state<Spool[]>([]);
	let currency = $state('USD');
	let ratePerKwh = $state<number | null>(null);

	let modelId = $state('');
	let model = $state<LibraryModelDetail | null>(null);
	let prints = $state<Print[]>([]);
	let sourceIndex = $state(0);
	let loadingModel = $state(false);

	// The form.
	type Line = FilamentLine & { color: string | null; spoolId: string | null };
	let filaments = $state<Line[]>([
		{ label: 'Filament', grams: 0, perKg: 20, color: null, spoolId: null }
	]);
	let hours = $state(0);
	let minutes = $state(0);
	let pieces = $state(1);
	let plates = $state(1);
	let printerId = $state('');
	let watts = $state<number | null>(null);
	let rates = $state<Rates>({ ...DEFAULT_RATES });
	let extras = $state<ExtraLine[]>([{ label: 'Packaging', amount: 0 }]);

	onMount(async () => {
		try {
			rates = readRates(JSON.parse(localStorage.getItem(RATES_KEY) ?? 'null'));
		} catch {
			rates = { ...DEFAULT_RATES };
		}
		const [m, p, s, settings] = await Promise.all([
			api.models().catch(() => []),
			api.printers().catch(() => []),
			api.spools().catch(() => []),
			api.settings().catch(() => null)
		]);
		models = m;
		printers = p;
		spools = s;
		if (settings) {
			currency = settings.default_currency;
			ratePerKwh = settings.electricity_rate ?? null;
		}
		const def = printers.find((x) => x.is_default) ?? printers[0];
		if (def) pickPrinter(def.id);
		const wanted = page.url.searchParams.get('model');
		if (wanted && models.some((x) => x.id === wanted)) await pickModel(wanted);
	});

	// The rates are kept in this browser from one quote to the next.
	$effect(() => {
		const r = $state.snapshot(rates);
		try {
			localStorage.setItem(RATES_KEY, JSON.stringify(r));
		} catch {
			// Private browsing: they last until the page closes.
		}
	});

	function pickPrinter(id: string) {
		printerId = id;
		watts = printers.find((x) => x.id === id)?.power_w ?? null;
	}

	/** The sliced 3MFs of the model (all plates, then each), then its last print. */
	const sources = $derived(
		model
			? needsSources(model.files, prints)
					.filter((src) => src.kind === 'print' || isSliced(src.file))
					.flatMap((src) =>
						src.kind === 'plates' && src.file.plates.length > 1
							? [src, ...src.file.plates.map((p) => ({ ...src, plate: p.plate }))]
							: [src]
					)
			: []
	);
	const unsliced = $derived(
		!!model && sources.length === 0 && model.files.some((f) => f.plates.length > 0)
	);

	function sourceLabel(src: (typeof sources)[number]): string {
		if (src.kind === 'print') return 'Its last print';
		const name = model && model.files.length > 1 ? `${src.file.original_name}: ` : '';
		if (src.plate != null) return `${name}Plate ${src.plate}`;
		return `${name}${src.file.plates.length > 1 ? 'All plates' : 'The sliced 3MF'}`;
	}

	async function pickModel(id: string) {
		modelId = id;
		model = null;
		prints = [];
		sourceIndex = 0;
		if (!id) return;
		loadingModel = true;
		try {
			[model, prints] = await Promise.all([
				api.model(id),
				api.prints({ model_id: id, limit: 20 }).catch(() => [])
			]);
			fillFrom(0);
		} finally {
			loadingModel = false;
		}
	}

	/** Spools to pick a filament from: the ones in stock, then used-up ones. */
	const pickable = $derived(
		[...spools].sort((a, b) => Number(a.status === 'empty') - Number(b.status === 'empty'))
	);

	/** A spool picked for a filament line: its name, color and price per kg. */
	function pickSpool(f: Line, id: string | null) {
		f.spoolId = id;
		const s = id ? spools.find((x) => x.id === id) : null;
		if (!s) {
			f.label = 'Filament';
			f.color = null;
			return;
		}
		f.label = spoolLabel(s);
		f.color = s.color_hex;
		const g = perGram(s);
		if (g != null) f.perKg = Math.round(g * 1000 * 100) / 100;
	}

	/** Fills the filament and time from a source: grams, and the price of a matching spool. */
	function fillFrom(index: number) {
		sourceIndex = index;
		const src = sources[index];
		if (!src) return;
		const needs = checkStock(needsOf(src), spools);
		if (needs.length) {
			filaments = needs.map((n) => ({
				label: [n.filament_type ?? 'Filament', n.spools[0]?.color_name].filter(Boolean).join(' · '),
				grams: n.grams ?? 0,
				perKg:
					n.cost && n.grams
						? Math.round((n.cost.amount / n.grams) * 1000 * 100) / 100
						: (filaments[0]?.perKg ?? 20),
				color: n.color_hex,
				spoolId: n.spools[0]?.id ?? null
			}));
		}
		const power = powerOf(src, printers, ratePerKwh, printerId || null);
		if (power) {
			hours = Math.floor(power.seconds / 3600);
			minutes = Math.round((power.seconds % 3600) / 60);
		}
		pieces = 1;
		plates = 1;
	}

	const result = $derived(
		quote({
			filaments,
			hours: (Number(hours) || 0) + (Number(minutes) || 0) / 60,
			pieces,
			plates,
			watts,
			ratePerKwh,
			extras,
			...rates
		})
	);
	const m = (n: number) => money(n, currency);

	/** Your time for one piece, printed on so many plates. */
	function minutesEach(plates: number): number {
		const all = (Number(rates.prepMinutes) || 0) + (Number(rates.postMinutes) || 0);
		const of = plates > 1 ? 1 : Math.max(1, Math.round(Number(pieces) || 1));
		return Math.round((all / of) * 100) / 100;
	}

	/** A new product's form, with the price of one piece before tax: an
	 * order adds its own tax. */
	function saveAsProduct() {
		const src = sources[sourceIndex];
		// Read from all of a model's plates, one piece takes them all.
		const each = src?.kind === 'plates' && src.plate == null ? src.file.plates.length : 1;
		const spool = filaments.length === 1 && spools.find((x) => x.id === filaments[0].spoolId);
		const search = productSearch({
			name: model?.name ?? '',
			model_id: model?.id ?? null,
			filament_id: spool ? spool.filament_id : null,
			plates: each,
			pieces_per_plate: each > 1 ? 1 : Math.max(1, Math.round(Number(pieces) || 1)),
			price: Math.round((result.price / result.pieces) * 100) / 100,
			minutes: minutesEach(each)
		});
		goto(resolve('/shop/products/[id]', { id: 'new' }) + search);
	}
	const pct = (n: number) => `${Math.round(n * 10) / 10}%`;

	// What the price is made of, each in its own color: the costs to make it,
	// then the fees, profit and tax on top. The bar and the rows share them.
	type Part = { id: string; label: string; value: number; color: string };
	const costParts = $derived<Part[]>([
		{
			id: 'filament',
			label: 'Filament',
			value: result.filament,
			color: 'bg-sky-600 dark:bg-sky-500'
		},
		{
			id: 'electricity',
			label: 'Electricity' + (result.kwh != null ? ` (${result.kwh} kWh)` : ''),
			value: result.electricity,
			color: 'bg-amber-600 dark:bg-amber-300'
		},
		{
			id: 'wear',
			label: 'Printer wear',
			value: result.machine,
			color: 'bg-violet-500 dark:bg-violet-400'
		},
		{ id: 'labor', label: 'Your time', value: result.labor, color: 'bg-cyan-700 dark:bg-cyan-300' },
		{
			id: 'failures',
			label: 'Failed prints',
			value: result.failures,
			color: 'bg-red-500 dark:bg-red-400'
		},
		{ id: 'extras', label: 'Extras', value: result.extras, color: 'bg-slate-500' }
	]);
	const feeColor = 'bg-slate-700 dark:bg-slate-300';
	const profitColor = 'bg-emerald-600 dark:bg-emerald-400';
	const taxColor = 'bg-slate-900 dark:bg-slate-100';
	const barParts = $derived(
		[
			...costParts,
			{ id: 'fees', label: 'Fees', value: result.fees, color: feeColor },
			{ id: 'profit', label: 'Profit', value: result.profit, color: profitColor },
			{ id: 'tax', label: 'Tax', value: rates.taxPct > 0 ? result.tax : 0, color: taxColor }
		].filter((p) => p.value > 0)
	);
	const barTotal = $derived(barParts.reduce((sum, p) => sum + p.value, 0));
	const row = 'flex items-center justify-between gap-3';
	const sub =
		'flex justify-between gap-3 border-t border-slate-200 pt-1.5 font-semibold dark:border-line-strong';
</script>

<!-- A numbered heading for each step of the form, as on the website's "How it works". -->
{#snippet step(n: string, title: string)}
	<div class="flex items-center gap-3">
		<span
			class="eyebrow rounded-lg bg-accent-50 px-2 py-1 ring-1 ring-accent-200 dark:bg-accent-950 dark:ring-accent-900"
			aria-hidden="true"
		>
			{n}
		</span>
		<h2 class="text-lg font-semibold tracking-tight">{title}</h2>
	</div>
{/snippet}

{#snippet dot(color: string)}
	<span class="size-2.5 shrink-0 rounded-sm {color}" aria-hidden="true"></span>
{/snippet}

<svelte:head><title>Price calculator · Rollcall</title></svelte:head>

<header class="mb-4">
	<PageTitle eyebrow="Shop" title="Price calculator" />
	<p class="mt-1 text-sm text-slate-600 dark:text-slate-300">
		What a print costs to make, and what to charge for it. Pick a model to fill in its filament and
		print time, or type them in.
	</p>
</header>

<div class="grid gap-4 lg:grid-cols-[minmax(0,3fr)_minmax(0,2fr)]">
	<div class="space-y-4">
		<section class="card space-y-4 p-5">
			{@render step('01', 'The print')}
			<label class="block">
				<span class="field-label">Model</span>
				<select
					class="field mt-1 w-full"
					value={modelId}
					onchange={(e) => pickModel(e.currentTarget.value)}
				>
					<option value="">None: I'll type it in</option>
					{#each models as x (x.id)}<option value={x.id}>{x.name}</option>{/each}
				</select>
			</label>
			{#if loadingModel}
				<p class="text-sm text-slate-500 dark:text-slate-400">Reading the model…</p>
			{:else if model && sources.length > 1}
				<label class="block">
					<span class="field-label">Read it from</span>
					<select
						class="field mt-1 w-full"
						value={sourceIndex}
						onchange={(e) => fillFrom(Number(e.currentTarget.value))}
					>
						{#each sources as src, i (i)}<option value={i}>{sourceLabel(src)}</option>{/each}
					</select>
				</label>
			{:else if model && sources.length === 0}
				<Notice kind="info">
					{unsliced
						? "This model's 3MF wasn't sliced, so it doesn't say how many grams or how long."
						: 'This model has no sliced 3MF or print to read the grams and time from.'}
					Type them in, or
					<a class="underline" href={resolve('/models/[id]', { id: model.id })}>
						add a sliced 3MF to the model
					</a>.
				</Notice>
			{/if}

			<div>
				<span class="field-label">Filament, for one plate</span>
				<ul class="mt-1 space-y-2">
					{#each filaments as f, i (i)}
						<li class="flex flex-wrap items-center gap-2">
							{#if f.color}<ColorSwatch hex={f.color} size="sm" />{/if}
							<SpoolPicker
								class="min-w-48 flex-1"
								label="Filament"
								spools={pickable}
								value={f.spoolId}
								none="Not from my spools"
								onpick={(id) => pickSpool(f, id)}
							/>
							<label class="flex items-center gap-1 text-sm">
								<input
									class="field w-24 text-right"
									type="number"
									min="0"
									step="0.01"
									aria-label="Grams of {f.label}"
									bind:value={f.grams}
								/> g
							</label>
							<label class="flex items-center gap-1 text-sm">
								<input
									class="field w-24 text-right"
									type="number"
									min="0"
									step="0.01"
									aria-label="Price of a kilogram of {f.label}"
									bind:value={f.perKg}
								/>
								{currency}/kg
							</label>
							{#if filaments.length > 1}
								<button
									type="button"
									class="text-sm text-slate-500 hover:underline dark:text-slate-400"
									onclick={() => filaments.splice(i, 1)}
								>
									Remove
								</button>
							{/if}
						</li>
					{/each}
				</ul>
				<button
					type="button"
					class="mt-2 text-sm font-medium text-accent-700 hover:underline dark:text-accent-400"
					onclick={() =>
						filaments.push({
							label: 'Filament',
							grams: 0,
							perKg: filaments[0]?.perKg ?? 20,
							color: null,
							spoolId: null
						})}
				>
					+ Add filament
				</button>
			</div>

			<div class="grid grid-cols-2 gap-2 sm:grid-cols-4">
				<label>
					<span class="field-label">Hours</span>
					<input class="field mt-1 w-full" type="number" min="0" bind:value={hours} />
				</label>
				<label>
					<span class="field-label">Minutes</span>
					<input class="field mt-1 w-full" type="number" min="0" max="59" bind:value={minutes} />
				</label>
				<div>
					<span class="flex items-center gap-1">
						<label for="{uid}-pricing-pieces" class="field-label">Pieces a plate</label>
						<Help id="pricing.pieces" label="Pieces a plate" />
					</span>
					<input
						id="{uid}-pricing-pieces"
						class="field mt-1 w-full"
						type="number"
						min="1"
						bind:value={pieces}
					/>
				</div>
				<label>
					<span class="field-label">Plates</span>
					<input class="field mt-1 w-full" type="number" min="1" bind:value={plates} />
				</label>
			</div>
		</section>

		<section class="card space-y-4 p-5">
			{@render step('02', 'Printer and electricity')}
			<div class="grid grid-cols-1 gap-2 sm:grid-cols-3">
				{#if printers.length}
					<label>
						<span class="field-label">Printer</span>
						<select
							class="field mt-1 w-full"
							value={printerId}
							onchange={(e) => pickPrinter(e.currentTarget.value)}
						>
							{#each printers as p (p.id)}<option value={p.id}>{p.name}</option>{/each}
						</select>
					</label>
				{/if}
				<label>
					<span class="field-label">Power (W)</span>
					<input class="field mt-1 w-full" type="number" min="0" bind:value={watts} />
				</label>
				<label>
					<span class="field-label">Rate ({currency}/kWh)</span>
					<input
						class="field mt-1 w-full"
						type="number"
						min="0"
						step="0.00001"
						bind:value={ratePerKwh}
					/>
				</label>
				<label>
					<span class="field-label">Printer price ({currency})</span>
					<input class="field mt-1 w-full" type="number" min="0" bind:value={rates.printerPrice} />
				</label>
				<div>
					<span class="flex items-center gap-1">
						<label for="{uid}-pricing-lifespan" class="field-label">It lasts (hours)</label>
						<Help id="pricing.lifespan" label="It lasts" />
					</span>
					<input
						id="{uid}-pricing-lifespan"
						class="field mt-1 w-full"
						type="number"
						min="0"
						bind:value={rates.lifespanHours}
					/>
				</div>
				<label>
					<span class="field-label">Upkeep ({currency}/hour)</span>
					<input
						class="field mt-1 w-full"
						type="number"
						min="0"
						step="0.01"
						bind:value={rates.upkeepPerHour}
					/>
				</label>
			</div>
			<p class="text-xs text-slate-500 dark:text-slate-400">
				The printer's price over the hours it lasts, plus nozzles, plates and repairs, is its wear
				for each hour it prints. The watts and the rate come from the printer and Settings.
			</p>
		</section>

		<section class="card space-y-4 p-5">
			{@render step('03', 'Your time and failed prints')}
			<div class="grid grid-cols-2 gap-2 sm:grid-cols-4">
				<label>
					<span class="field-label">Preparing (min)</span>
					<input class="field mt-1 w-full" type="number" min="0" bind:value={rates.prepMinutes} />
				</label>
				<label>
					<span class="field-label">Finishing (min)</span>
					<input class="field mt-1 w-full" type="number" min="0" bind:value={rates.postMinutes} />
				</label>
				<label>
					<span class="field-label">Hourly rate</span>
					<input class="field mt-1 w-full" type="number" min="0" bind:value={rates.laborPerHour} />
				</label>
				<div>
					<span class="flex items-center gap-1">
						<label for="{uid}-pricing-failRate" class="field-label">Prints that fail (%)</label>
						<Help id="pricing.failRate" label="Prints that fail" />
					</span>
					<input
						id="{uid}-pricing-failRate"
						class="field mt-1 w-full"
						type="number"
						min="0"
						max="90"
						bind:value={rates.failurePct}
					/>
				</div>
			</div>
			<p class="text-xs text-slate-500 dark:text-slate-400">
				Preparing and finishing are for each plate: slicing, starting it, removing supports,
				sanding. A failed print's filament, power and wear are paid for by the ones that work.
			</p>
		</section>

		<section class="card space-y-4 p-5">
			{@render step('04', 'Extras, fees and profit')}
			<ul class="space-y-2">
				{#each extras as e, i (i)}
					<li class="flex flex-wrap items-center gap-2">
						<input class="field min-w-0 flex-1" aria-label="Extra cost" bind:value={e.label} />
						<label class="flex items-center gap-1 text-sm">
							<input
								class="field w-28 text-right"
								type="number"
								min="0"
								step="0.01"
								aria-label="Amount for {e.label}"
								bind:value={e.amount}
							/>
							{currency}
						</label>
						<button
							type="button"
							class="text-sm text-slate-500 hover:underline dark:text-slate-400"
							onclick={() => extras.splice(i, 1)}
						>
							Remove
						</button>
					</li>
				{/each}
			</ul>
			<button
				type="button"
				class="text-sm font-medium text-accent-700 hover:underline dark:text-accent-400"
				onclick={() => extras.push({ label: 'Shipping', amount: 0 })}
			>
				+ Add an extra
			</button>
			<div class="grid grid-cols-1 gap-2 sm:grid-cols-3">
				<div>
					<span class="flex items-center gap-1">
						<label for="{uid}-pricing-fees" class="field-label">Marketplace fees (%)</label>
						<Help id="pricing.fees" label="Marketplace fees" />
					</span>
					<input
						id="{uid}-pricing-fees"
						class="field mt-1 w-full"
						type="number"
						min="0"
						bind:value={rates.feePct}
					/>
				</div>
				<div>
					<span class="flex items-center gap-1">
						<label for="{uid}-pricing-profit" class="field-label">Profit (%)</label>
						<Help id="pricing.profit" label="Profit" />
					</span>
					<input
						id="{uid}-pricing-profit"
						class="field mt-1 w-full"
						type="number"
						min="0"
						bind:value={rates.marginPct}
					/>
				</div>
				<label>
					<span class="field-label">Sales tax or VAT (%)</span>
					<input class="field mt-1 w-full" type="number" min="0" bind:value={rates.taxPct} />
				</label>
			</div>
			<p class="text-xs text-slate-500 dark:text-slate-400">
				Extras are for the whole order, such as packaging and postage. Fees and profit are shares of
				the price before tax. Your rates are kept in this browser for next time.
			</p>
		</section>
	</div>

	<aside class="lg:sticky lg:top-[calc(var(--header-h)+1rem)] lg:self-start">
		<section
			class="card relative overflow-hidden p-5 shadow-lg ring-accent-200 sm:p-6 dark:ring-accent-900"
			aria-live="polite"
		>
			<div
				class="absolute inset-x-0 top-0 h-1 bg-linear-to-r from-accent-500 to-accent-700"
				aria-hidden="true"
			></div>
			<h2 class="eyebrow">What to charge</h2>
			<p
				class="mt-2 font-mono text-4xl font-bold tracking-tight [overflow-wrap:anywhere] tabular-nums sm:text-5xl"
			>
				{m(result.total)}
			</p>
			<p class="mt-1 font-mono text-sm text-slate-600 dark:text-slate-300">
				{#if result.pieces > 1}
					{m(result.perPiece)} each for {result.pieces} pieces
				{:else}
					for one piece
				{/if}
				{#if rates.taxPct > 0}, with tax{/if}
			</p>
			{#if result.problem}
				<div class="mt-3"><Notice kind="warning">{result.problem}</Notice></div>
			{/if}
			{#if result.problem}
				<!-- No price covers the fees and profit, so there's no split to show. -->
				<div
					class="mt-5 h-3 rounded-full bg-red-600 bg-[repeating-linear-gradient(135deg,transparent_0_6px,rgb(255_255_255/0.35)_6px_12px)] dark:bg-red-500"
					role="img"
					aria-label="No price covers these fees and profit"
				></div>
			{:else if barTotal > 0}
				<!-- How the price splits; the colored squares in the rows below are its key. -->
				<div
					class="mt-5 flex h-3 gap-0.5 overflow-hidden rounded-full bg-slate-100 dark:bg-slate-800"
					role="img"
					aria-label="How the price splits: {barParts
						.map((p) => `${p.label} ${Math.round((p.value / barTotal) * 100)}%`)
						.join(', ')}"
				>
					{#each barParts as p (p.id)}
						<div
							class="h-full motion-safe:transition-all {p.color}"
							style:width="{(p.value / barTotal) * 100}%"
						></div>
					{/each}
				</div>
			{/if}
			<dl class="mt-5 space-y-1.5 text-sm">
				{#each costParts as p (p.id)}
					<div class={row}>
						<dt class="flex min-w-0 items-center gap-2 text-slate-600 dark:text-slate-300">
							{@render dot(p.color)}{p.label}
						</dt>
						<dd class="font-mono tabular-nums">{m(p.value)}</dd>
					</div>
				{/each}
				<div class={sub}>
					<dt>Cost to make</dt>
					<dd class="font-mono tabular-nums">{m(result.cost)}</dd>
				</div>
				<div class={row}>
					<dt class="flex items-center gap-2 text-slate-600 dark:text-slate-300">
						{@render dot(feeColor)}Fees ({pct(rates.feePct)})
					</dt>
					<dd class="font-mono tabular-nums">{m(result.fees)}</dd>
				</div>
				<div class={row}>
					<dt class="flex items-center gap-2 text-slate-600 dark:text-slate-300">
						{@render dot(profitColor)}Profit
					</dt>
					<dd class="font-mono tabular-nums">{m(result.profit)}</dd>
				</div>
				<div class={sub}>
					<dt>Price</dt>
					<dd class="font-mono tabular-nums">{m(result.price)}</dd>
				</div>
				{#if rates.taxPct > 0}
					<div class={row}>
						<dt class="flex items-center gap-2 text-slate-600 dark:text-slate-300">
							{@render dot(taxColor)}Tax ({pct(rates.taxPct)})
						</dt>
						<dd class="font-mono tabular-nums">{m(result.tax)}</dd>
					</div>
				{/if}
			</dl>
			{#if result.pieces > 1}
				<p class="mt-3 text-xs text-slate-500 dark:text-slate-400">
					Each piece costs {m(result.costPerPiece)} to make.
				</p>
			{/if}
			<div class="mt-4 flex flex-wrap gap-2">
				{#if canWorkShop() && !result.problem && result.price > 0}
					<button type="button" class="btn-outline text-sm" onclick={saveAsProduct}>
						Save as product
					</button>
				{/if}
				<button
					type="button"
					class="btn-outline text-sm"
					onclick={() => (rates = { ...DEFAULT_RATES })}
				>
					Reset rates
				</button>
			</div>
			{#if canWorkShop() && !result.problem && result.price > 0 && rates.taxPct > 0}
				<p class="mt-2 text-xs text-slate-500 dark:text-slate-400">
					A product is saved at its price before tax.
				</p>
			{/if}
		</section>
	</aside>
</div>
