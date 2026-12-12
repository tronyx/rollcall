<script lang="ts">
	import PageTitle from '#lib/components/PageTitle.svelte';
	// How much to charge for a print: what it costs to make (filament,
	// electricity, the printer's wear, your time, failed prints and extras),
	// then fees, profit and tax. A model from the library fills in its
	// filament and print time; anything can be typed in instead.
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
	const pct = (n: number) => `${Math.round(n * 10) / 10}%`;
</script>

<svelte:head><title>Price calculator · Rollcall</title></svelte:head>

<header class="mb-4">
	<PageTitle eyebrow="Pricing" title="Price calculator" />
	<p class="mt-1 text-sm text-slate-600 dark:text-slate-300">
		What a print costs to make, and what to charge for it. Pick a model to fill in its filament and
		print time, or type them in.
	</p>
</header>

<div class="grid gap-4 lg:grid-cols-[minmax(0,3fr)_minmax(0,2fr)]">
	<div class="space-y-4">
		<section class="card space-y-3">
			<h2 class="font-semibold">The print</h2>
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
					class="mt-2 text-sm font-medium text-orange-700 hover:underline dark:text-orange-400"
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
				<label>
					<span class="field-label">Pieces a plate</span>
					<input class="field mt-1 w-full" type="number" min="1" bind:value={pieces} />
				</label>
				<label>
					<span class="field-label">Plates</span>
					<input class="field mt-1 w-full" type="number" min="1" bind:value={plates} />
				</label>
			</div>
		</section>

		<section class="card space-y-3">
			<h2 class="font-semibold">Printer and electricity</h2>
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
				<label>
					<span class="field-label">It lasts (hours)</span>
					<input class="field mt-1 w-full" type="number" min="0" bind:value={rates.lifespanHours} />
				</label>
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

		<section class="card space-y-3">
			<h2 class="font-semibold">Your time and failed prints</h2>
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
				<label>
					<span class="field-label">Prints that fail (%)</span>
					<input
						class="field mt-1 w-full"
						type="number"
						min="0"
						max="90"
						bind:value={rates.failurePct}
					/>
				</label>
			</div>
			<p class="text-xs text-slate-500 dark:text-slate-400">
				Preparing and finishing are for each plate: slicing, starting it, removing supports,
				sanding. A failed print's filament, power and wear are paid for by the ones that work.
			</p>
		</section>

		<section class="card space-y-3">
			<h2 class="font-semibold">Extras, fees and profit</h2>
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
				class="text-sm font-medium text-orange-700 hover:underline dark:text-orange-400"
				onclick={() => extras.push({ label: 'Shipping', amount: 0 })}
			>
				+ Add an extra
			</button>
			<div class="grid grid-cols-1 gap-2 sm:grid-cols-3">
				<label>
					<span class="field-label">Marketplace fees (%)</span>
					<input class="field mt-1 w-full" type="number" min="0" bind:value={rates.feePct} />
				</label>
				<label>
					<span class="field-label">Profit (%)</span>
					<input class="field mt-1 w-full" type="number" min="0" bind:value={rates.marginPct} />
				</label>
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
		<section class="card" aria-live="polite">
			<h2 class="font-semibold">What to charge</h2>
			<p class="mt-2 font-mono text-3xl font-bold tracking-tight tabular-nums">{m(result.total)}</p>
			<p class="text-sm text-slate-600 dark:text-slate-300">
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
			<dl class="mt-4 space-y-1 text-sm">
				{#each [['Filament', result.filament], ['Electricity' + (result.kwh != null ? ` (${result.kwh} kWh)` : ''), result.electricity], ['Printer wear', result.machine], ['Your time', result.labor], ['Failed prints', result.failures], ['Extras', result.extras]] as [label, value] (label)}
					<div class="flex justify-between gap-2">
						<dt class="text-slate-600 dark:text-slate-300">{label}</dt>
						<dd class="tabular-nums">{m(value as number)}</dd>
					</div>
				{/each}
				<div
					class="flex justify-between gap-2 border-t border-slate-100 pt-1 font-semibold dark:border-slate-800"
				>
					<dt>Cost to make</dt>
					<dd class="tabular-nums">{m(result.cost)}</dd>
				</div>
				<div class="flex justify-between gap-2">
					<dt class="text-slate-600 dark:text-slate-300">Fees ({pct(rates.feePct)})</dt>
					<dd class="tabular-nums">{m(result.fees)}</dd>
				</div>
				<div class="flex justify-between gap-2">
					<dt class="text-slate-600 dark:text-slate-300">Profit</dt>
					<dd class="tabular-nums">{m(result.profit)}</dd>
				</div>
				<div
					class="flex justify-between gap-2 border-t border-slate-100 pt-1 font-semibold dark:border-slate-800"
				>
					<dt>Price</dt>
					<dd class="tabular-nums">{m(result.price)}</dd>
				</div>
				{#if rates.taxPct > 0}
					<div class="flex justify-between gap-2">
						<dt class="text-slate-600 dark:text-slate-300">Tax ({pct(rates.taxPct)})</dt>
						<dd class="tabular-nums">{m(result.tax)}</dd>
					</div>
				{/if}
			</dl>
			{#if result.pieces > 1}
				<p class="mt-3 text-xs text-slate-500 dark:text-slate-400">
					Each piece costs {m(result.costPerPiece)} to make.
				</p>
			{/if}
			<button
				type="button"
				class="btn-outline mt-4 text-sm"
				onclick={() => (rates = { ...DEFAULT_RATES })}
			>
				Reset rates
			</button>
		</section>
	</aside>
</div>
