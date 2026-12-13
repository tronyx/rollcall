<script lang="ts">
	import { changed, unsaved } from '#lib/state/unsaved.svelte.ts';
	import Notice from '#lib/components/Notice.svelte';
	import PageTitle from '#lib/components/PageTitle.svelte';
	import { goto } from '$app/navigation';
	import { resolve } from '$app/paths';
	import { page } from '$app/state';
	import { api, ApiError, serverUrl } from '#lib/api/client.ts';
	import type {
		LibraryModel,
		LibraryModelDetail,
		ModelFacets,
		Print,
		Printer,
		Spool
	} from '#lib/api/types.ts';
	import ConfirmInline from '#lib/components/ConfirmInline.svelte';
	import MenuIcon from '#lib/components/MenuIcon.svelte';
	import ModelViewer from '#lib/components/ModelViewer.svelte';
	import { onLiveChange } from '#lib/state/live.ts';
	import { canWrite } from '#lib/state/session.svelte.ts';
	import ColorSwatch from '#lib/components/ColorSwatch.svelte';
	import { costs, dateTime, dayOf, duration, grams, money, printedAt } from '#lib/util/format.ts';
	import {
		checkStock,
		isSliced,
		needsOf,
		needsSources,
		powerOf,
		totalCost
	} from '#lib/util/modelNeeds.ts';
	import { spoolLabel } from '#lib/util/prints.ts';
	import {
		COMMON_LICENSES,
		MODEL_ACCEPT,
		canPreview,
		fileSize,
		modelLine,
		parseTags,
		plateLine,
		platePicture,
		printSetupLine,
		previewFile,
		unslicedLine
	} from '#lib/util/models.ts';
	import { fitsOn, modelSize, sizeLine } from '#lib/util/modelSize.ts';
	import SlicerMenu from '#lib/components/SlicerMenu.svelte';
	import { onMount } from 'svelte';

	const id = $derived(page.params.id ?? '');
	let model = $state<LibraryModelDetail | null>(null);
	let prints = $state<Print[]>([]);
	let spools = $state<Spool[]>([]);

	/** Where "What it takes" reads from: each sliced 3MF (all plates or one), then the last print. */
	const sources = $derived(
		model
			? needsSources(model.files, prints).flatMap((src) =>
					src.kind === 'plates' && src.file.plates.length > 1
						? [src, ...src.file.plates.map((p) => ({ ...src, plate: p.plate }))]
						: [src]
				)
			: []
	);
	let sourceIndex = $state(0);
	const source = $derived(sources[Math.min(sourceIndex, sources.length - 1)] ?? null);
	const needs = $derived(source ? checkStock(needsOf(source), spools) : []);
	const needsTotal = $derived(totalCost(needs));
	/** Grams and cost are known: it's from a sliced 3MF or a print. */
	const needsGrams = $derived(needs.every((n) => n.grams != null));
	let printers = $state<Printer[]>([]);
	// Added to the print queue from here, this visit.
	let queued = $state(false);
	let queueing = $state(false);
	async function addToQueue() {
		if (!model) return;
		queueing = true;
		try {
			await api.addToQueue({ model_id: model.id });
			queued = true;
		} catch (e) {
			error = e instanceof ApiError ? e.message : 'Could not add it to the queue.';
		} finally {
			queueing = false;
		}
	}
	// The size of its largest part, and the printers (with a build volume) it fits.
	const size = $derived(model ? modelSize(model.files) : null);
	const fit = $derived(size ? fitsOn(size, printers) : { fits: [], tooBig: [] });
	let ratePerKwh = $state<number | null>(null);
	let currency = $state<string | null>(null);
	/** Electricity for the source: the slicer's time (or the print's) at the printer's watts. */
	/** The printer whose watts count, chosen here ('' for the print's own or the default). */
	let powerPrinter = $state('');
	const power = $derived(
		source && needsGrams ? powerOf(source, printers, ratePerKwh, powerPrinter || null) : null
	);
	/** Filament and electricity together, per currency. */
	const allCosts = $derived.by(() => {
		const out: Record<string, number> = { ...needsTotal };
		if (power?.cost != null && currency) {
			out[currency] = Math.round(((out[currency] ?? 0) + power.cost) * 100) / 100;
		}
		return out;
	});
	const previewable = $derived(model?.files.filter((f) => canPreview(f.format)).length ?? 0);
	const slicedFiles = $derived(model?.files.filter((f) => f.plates.length).length ?? 0);
	/** `The sliced 3MF` as `the sliced 3MF`. */
	function lowerFirst(s: string): string {
		return s.charAt(0).toLowerCase() + s.slice(1);
	}
	function sourceLabel(src: (typeof sources)[number]): string {
		if (src.kind === 'print') return `Its last print, ${dayOf(printedAt(src.print))}`;
		const name = slicedFiles > 1 ? `${src.file.original_name}: ` : '';
		const unsliced = isSliced(src.file) ? '' : ', not sliced';
		if (src.plate != null) return `${name}Plate ${src.plate}${unsliced}`;
		if (!unsliced) return `${name}${src.file.plates.length > 1 ? 'All plates' : 'The sliced 3MF'}`;
		return `${name}${src.file.plates.length > 1 ? 'All plates' : 'The 3MF'}${unsliced}`;
	}

	/** Hands a file to a slicer through a short-lived link it can fetch. */
	const printGrams = (p: Print) => p.slots.reduce((n, s) => n + (s.grams ?? 0), 0);
	let error = $state<string | null>(null);
	let loading = $state(true);
	let shownId = $state<string | null>(null);
	const shown = $derived(
		model?.files.find((f) => f.id === shownId) ?? (model ? previewFile(model.files) : null)
	);

	async function load() {
		try {
			[model, prints] = await Promise.all([api.model(id), api.prints({ model_id: id, limit: 20 })]);
			spools = await api.spools().catch(() => spools);
			const [ps, settings] = await Promise.all([
				api.printers().catch(() => printers),
				api.settings().catch(() => null)
			]);
			printers = ps;
			if (settings) {
				ratePerKwh = settings.electricity_rate ?? null;
				currency = settings.default_currency;
			}
			error = null;
			autoPicture();
		} catch (e) {
			error = e instanceof ApiError ? e.message : 'Could not load this model.';
		} finally {
			loading = false;
		}
	}

	onMount(() => {
		load();
		return onLiveChange(['models', 'model-files', 'spools'], load);
	});

	// A model without a picture gets one drawn from its first file.
	let drawing = false;
	async function autoPicture() {
		const m = model;
		// Saving the picture is a change: a view-only account goes without.
		if (!canWrite()) return;
		if (!m || m.thumbnail_url || drawing || typeof WebGLRenderingContext === 'undefined') return;
		const f = previewFile(m.files);
		if (!f || f.size_bytes > 50 * 1024 * 1024) return;
		drawing = true;
		try {
			const { renderThumbnail } = await import('#lib/util/modelView.ts');
			const updated = await api.setModelThumbnail(m.id, await renderThumbnail(f.url, f.format));
			if (model?.id === updated.id) model = { ...model, ...updated };
		} catch {
			// The page works without one.
		} finally {
			drawing = false;
		}
	}

	async function savePicture(image: Blob) {
		const updated = await api.setModelThumbnail(id, image);
		if (model) model = { ...model, ...updated };
	}

	let pictureInput = $state<HTMLInputElement>();
	async function uploadPicture(file: File | undefined) {
		if (!file) return;
		try {
			await savePicture(file);
			error = null;
		} catch (e) {
			error = e instanceof ApiError ? e.message : 'Could not save the picture.';
		}
	}

	async function removePicture() {
		await api.clearModelThumbnail(id);
		if (model) model = { ...model, thumbnail_url: null };
	}

	// Editing.
	let editing = $state(false);
	let facets = $state<ModelFacets>({
		tags: [],
		designers: [],
		licenses: [],
		printers: [],
		nozzles: []
	});
	let others = $state<LibraryModel[]>([]);
	let form = $state({
		name: '',
		designer: '',
		source_url: '',
		license: '',
		notes: '',
		parent_id: '',
		tags: ''
	});
	let saving = $state(false);
	// The model's details as the form opened, to tell whether any changed.
	let opened: unknown = null;
	unsaved(() => editing && changed(form, opened), 'this model');

	async function startEdit() {
		if (!model) return;
		form = {
			name: model.name,
			designer: model.designer ?? '',
			source_url: model.source_url ?? '',
			license: model.license ?? '',
			notes: model.notes ?? '',
			parent_id: model.parent_id ?? '',
			tags: model.tags.join(', ')
		};
		opened = $state.snapshot(form);
		editing = true;
		[facets, others] = await Promise.all([api.modelFacets(), api.models()]);
	}

	async function save(e: SubmitEvent) {
		e.preventDefault();
		saving = true;
		try {
			const blank = (s: string) => (s.trim() ? s.trim() : null);
			const updated = await api.updateModel(id, {
				name: form.name,
				designer: blank(form.designer),
				source_url: blank(form.source_url),
				license: blank(form.license),
				notes: blank(form.notes),
				parent_id: form.parent_id || null,
				tags: parseTags(form.tags)
			});
			editing = false;
			error = null;
			if (model) model = { ...model, ...updated };
			await load();
		} catch (e) {
			error = e instanceof ApiError ? e.message : 'Could not save.';
		} finally {
			saving = false;
		}
	}

	// Files.
	let filesInput = $state<HTMLInputElement>();
	let adding = $state(false);
	async function addFiles(list: FileList | null) {
		const files = Array.from(list ?? []);
		if (!files.length) return;
		adding = true;
		try {
			model = await api.addModelFiles(id, files);
			error = null;
		} catch (e) {
			error = e instanceof ApiError ? e.message : 'Could not add the files.';
		} finally {
			adding = false;
			if (filesInput) filesInput.value = '';
		}
	}

	let confirmFile = $state<string | null>(null);
	async function removeFile(fileId: string) {
		try {
			await api.deleteModelFile(fileId);
			confirmFile = null;
			await load();
		} catch (e) {
			error = e instanceof ApiError ? e.message : 'Could not remove the file.';
		}
	}

	let confirmDelete = $state(false);
	let deleting = $state(false);
	async function remove() {
		deleting = true;
		try {
			await api.deleteModel(id);
			await goto(resolve('/models'));
		} catch (e) {
			error = e instanceof ApiError ? e.message : 'Could not delete the model.';
			deleting = false;
		}
	}

	/** Shows the source as its site's name. */
	function siteOf(url: string): string {
		try {
			return new URL(url).hostname.replace(/^www\./, '');
		} catch {
			return url;
		}
	}

	const link = 'font-medium text-orange-700 hover:underline dark:text-orange-400';

	/** Grams from "What it takes", for the numbers at the top. */
	const needsGramsTotal = $derived(
		needsGrams && needs.length ? needs.reduce((g, n) => g + (n.grams ?? 0), 0) : null
	);
</script>

<svelte:head><title>{model?.name ?? 'Model'} · Rollcall</title></svelte:head>

<p class="mb-3 text-sm">
	<a href={resolve('/models')} class={link}>All models</a>
</p>

{#if error}
	<Notice kind="error" class="mb-4">
		{error}
	</Notice>
{/if}

{#if loading}
	<p class="py-12 text-center text-slate-500 dark:text-slate-400">Loading…</p>
{:else if model}
	<!-- The 3D view below shows the model, so the header carries its name and numbers. -->
	<header class="card mb-6 p-4 sm:p-6">
		<div class="flex min-w-0 flex-col gap-3">
			<div class="flex flex-wrap items-start justify-between gap-3">
				<div class="min-w-0">
					<PageTitle eyebrow="Model" title={model.name} />
					<p class="mt-1 text-sm text-slate-600 dark:text-slate-400">
						{modelLine(model)}{model.print_count
							? ` · printed ${model.print_count} ${model.print_count === 1 ? 'time' : 'times'}`
							: ''}
					</p>
				</div>
				<div class="flex flex-wrap gap-2">
					<a href={serverUrl(`/api/models/${model.id}/download`)} class="btn-primary" download>
						Download all
					</a>
					{#if queued}
						<a href={resolve('/prints/queue')} class="btn-outline py-2 font-semibold">
							In the queue
						</a>
					{:else}
						<button
							type="button"
							data-write
							class="btn-outline py-2 font-semibold text-slate-700 dark:text-slate-200"
							disabled={queueing}
							onclick={addToQueue}
						>
							Add to queue
						</button>
					{/if}
					<button
						type="button"
						data-write
						class="btn-outline py-2 font-semibold text-slate-700 dark:text-slate-200"
						onclick={startEdit}
					>
						Edit
					</button>
				</div>
			</div>
			{#if model.tags.length}
				<p class="flex flex-wrap gap-1.5">
					{#each model.tags as t (t)}
						<a
							href="{resolve('/models')}?tag={encodeURIComponent(t)}"
							class="rounded-full bg-orange-50 px-2.5 py-1 text-xs font-medium text-orange-800 ring-1 ring-orange-200 hover:bg-orange-100 dark:bg-orange-950 dark:text-orange-200 dark:ring-orange-900 dark:hover:bg-orange-900"
						>
							{t}
						</a>
					{/each}
				</p>
			{/if}
			<dl class="grid grid-cols-2 gap-3 sm:grid-cols-3 lg:grid-cols-6">
				<div class="stat-tile">
					<dt class="stat-label">Files</dt>
					<dd class="stat-value">{model.files.length}</dd>
				</div>
				<div class="stat-tile">
					<dt class="stat-label">Size</dt>
					<dd class="stat-value">{fileSize(model.size_bytes)}</dd>
				</div>
				<div class="stat-tile">
					<dt class="stat-label">Printed</dt>
					<dd class="stat-value">{model.print_count}×</dd>
				</div>
				{#if needsGramsTotal != null}
					<div class="stat-tile">
						<dt class="stat-label">Filament</dt>
						<dd class="stat-value">{grams(needsGramsTotal)}</dd>
					</div>
				{/if}
				{#if power}
					<div class="stat-tile">
						<dt class="stat-label">Time</dt>
						<dd class="stat-value">{duration(power.seconds)}</dd>
					</div>
				{/if}
				{#if costs(allCosts)}
					<div class="stat-tile ring-orange-300 dark:ring-orange-800">
						<dt class="stat-label">Cost</dt>
						<dd class="stat-value text-orange-700 dark:text-orange-400">
							{needs.some((n) => n.cost?.estimate) ? '≈ ' : ''}{costs(allCosts)}
						</dd>
					</div>
				{/if}
			</dl>
		</div>
	</header>

	<div class="grid gap-4 lg:grid-cols-[3fr_2fr]">
		<div class="space-y-4">
			{#if shown}
				{#key shown.id}
					<ModelViewer file={shown} onpicture={canWrite() ? savePicture : undefined} />
				{/key}
			{:else}
				<div
					class="flex aspect-[4/3] flex-col items-center justify-center gap-2 rounded-2xl bg-slate-100 p-4 ring-1 ring-line text-center text-sm text-slate-600 dark:bg-slate-800 dark:text-slate-300"
				>
					{#if model.thumbnail_url}
						<img src={serverUrl(model.thumbnail_url)} alt="" class="max-h-full object-contain" />
					{:else}
						<MenuIcon name="cube" class="size-12 text-slate-500 dark:text-slate-400" />
						<p>STEP files can't be shown here. Download them to open in your CAD app.</p>
					{/if}
				</div>
			{/if}

			<section class="card" aria-labelledby="files-title">
				<div class="mb-3 flex items-center justify-between gap-2">
					<h2 id="files-title" class="stat-label">Files</h2>
					<button
						type="button"
						data-write
						class="btn-outline py-2 font-semibold text-slate-700 dark:text-slate-200"
						disabled={adding}
						onclick={() => filesInput?.click()}
					>
						{adding ? 'Adding…' : 'Add files'}
					</button>
					<input
						bind:this={filesInput}
						type="file"
						multiple
						accept={MODEL_ACCEPT}
						class="hidden"
						onchange={(e) => addFiles(e.currentTarget.files)}
					/>
				</div>
				{#if size}
					<p class="mb-2 text-sm text-slate-600 dark:text-slate-300">
						<span class="font-medium text-slate-800 dark:text-slate-100">{sizeLine(size)}</span>
						{#if fit.fits.length}
							· Fits {fit.fits.map((p) => p.name).join(', ')}
						{/if}
						{#if fit.tooBig.length}
							<span class="text-red-700 dark:text-red-400">
								· Too big for {fit.tooBig.map((p) => p.name).join(', ')}
							</span>
						{/if}
					</p>
				{/if}
				<ul class="divide-y divide-slate-200 text-sm dark:divide-slate-800">
					{#each model.files as f (f.id)}
						<li class="flex flex-wrap items-center gap-x-3 gap-y-1 py-2">
							<div class="min-w-0 flex-1">
								<p class="truncate font-medium" title={f.original_name}>{f.original_name}</p>
								<p class="text-xs text-slate-500 dark:text-slate-400">
									{f.format.toUpperCase()} · {fileSize(f.size_bytes)}{f.source === 'library'
										? ' · in the library folder'
										: ''}
								</p>
								{#if printSetupLine(f)}
									<p class="text-xs text-slate-600 dark:text-slate-300">{printSetupLine(f)}</p>
								{/if}
								{#if f.plates.length && !isSliced(f)}
									<p class="text-xs text-slate-600 dark:text-slate-300">{unslicedLine(f.plates)}</p>
								{:else}
									{#each f.plates as pl (pl.plate)}
										<p class="text-xs text-slate-600 dark:text-slate-300">
											{plateLine(pl, f.plates.length)}
										</p>
									{/each}
								{/if}
								{#if f.plates.some((pl) => pl.picture)}
									<!-- What the slicer drew of each plate, saved in the 3MF. -->
									<ul class="mt-1.5 flex flex-wrap gap-2">
										{#each f.plates as pl (pl.plate)}
											{@const src = platePicture(f.id, pl)}
											{#if src}
												<li>
													<a
														href={serverUrl(src)}
														target="_blank"
														rel="noopener"
														title="Plate {pl.plate}"
														class="block overflow-hidden rounded-lg bg-slate-100 ring-1 ring-line dark:bg-slate-800"
													>
														<img
															src={serverUrl(src)}
															alt="Plate {pl.plate}"
															loading="lazy"
															class="size-20 object-contain"
														/>
													</a>
													{#if f.plates.length > 1}
														<p
															class="mt-0.5 text-center text-xs text-slate-500 dark:text-slate-400"
														>
															Plate {pl.plate}
														</p>
													{/if}
												</li>
											{/if}
										{/each}
									</ul>
								{/if}
								{#if canPreview(f.format)}
									<div class="mt-1.5">
										<SlicerMenu file={f} onerror={(m) => (error = m)} />
									</div>
								{/if}
							</div>
							{#if confirmFile === f.id}
								<ConfirmInline
									message={f.source === 'library'
										? 'Take it out of Rollcall? The file stays in the folder.'
										: 'Delete this file?'}
									confirm={f.source === 'library' ? 'Take out' : 'Delete'}
									onconfirm={() => removeFile(f.id)}
									oncancel={() => (confirmFile = null)}
								/>
							{:else}
								<div class="flex gap-3">
									{#if canPreview(f.format) && previewable > 1}
										{#if shown?.id === f.id}
											<span class="text-slate-500 dark:text-slate-400">In the 3D view</span>
										{:else}
											<button type="button" class={link} onclick={() => (shownId = f.id)}>
												Show in 3D
											</button>
										{/if}
									{/if}
									<a href={serverUrl(`${f.url}?download=true`)} class={link} download>Download</a>
									<button
										type="button"
										data-write
										class="font-medium text-red-700 hover:underline dark:text-red-300"
										onclick={() => (confirmFile = f.id)}
									>
										Remove
									</button>
								</div>
							{/if}
						</li>
					{/each}
				</ul>
				{#if model.files.length === 0}
					<p class="text-sm text-slate-500 dark:text-slate-400">No files. Add some above.</p>
				{/if}
			</section>
		</div>

		<div class="space-y-4">
			{#if editing}
				<form class="card space-y-3" onsubmit={save} aria-labelledby="edit-title">
					<h2 id="edit-title" class="stat-label">Edit {model.name}</h2>
					<label class="field-label">
						Name
						<input class="field mt-1 w-full" bind:value={form.name} required maxlength="300" />
					</label>
					<label class="field-label">
						Designer
						<input
							class="field mt-1 w-full"
							bind:value={form.designer}
							list="designers"
							maxlength="200"
						/>
					</label>
					<label class="field-label">
						Where it's from
						<input
							class="field mt-1 w-full"
							type="url"
							bind:value={form.source_url}
							placeholder="https://www.printables.com/model/…"
						/>
					</label>
					<label class="field-label">
						License
						<input
							class="field mt-1 w-full"
							bind:value={form.license}
							list="licenses"
							maxlength="100"
						/>
					</label>
					<label class="field-label">
						Tags, separated by commas
						<input class="field mt-1 w-full" bind:value={form.tags} placeholder="desk, gifts" />
					</label>
					<label class="field-label">
						Part of
						<select class="field mt-1 w-full" bind:value={form.parent_id}>
							<option value="">Nothing (a model of its own)</option>
							{#each others.filter((o) => o.id !== model?.id) as o (o.id)}
								<option value={o.id}>{o.name}</option>
							{/each}
						</select>
					</label>
					<label class="field-label">
						Notes
						<textarea class="field mt-1 w-full" rows="4" bind:value={form.notes}></textarea>
					</label>
					<div class="flex gap-2">
						<button class="btn-primary" disabled={saving}>
							{saving ? 'Saving…' : 'Save'}
						</button>
						<button
							type="button"
							class="btn-outline py-2 font-semibold text-slate-700 dark:text-slate-200"
							onclick={() => (editing = false)}
						>
							Cancel
						</button>
					</div>
					<datalist id="designers">
						{#each facets.designers as d (d.name)}<option value={d.name}></option>{/each}
					</datalist>
					<datalist id="licenses">
						{#each [...new Set( [...facets.licenses.map((l) => l.name), ...COMMON_LICENSES] )] as l (l)}<option
								value={l}
							></option>{/each}
					</datalist>
				</form>
			{:else}
				<section class="card text-sm" aria-labelledby="about-title">
					<h2 id="about-title" class="mb-3 stat-label">About</h2>
					<dl class="grid grid-cols-[auto_1fr] gap-x-4 gap-y-1.5">
						<dt class="text-slate-500 dark:text-slate-400">Designer</dt>
						<dd>{model.designer ?? 'Not set'}</dd>
						<dt class="text-slate-500 dark:text-slate-400">License</dt>
						<dd>{model.license ?? 'Not set'}</dd>
						{#if model.source_url}
							<dt class="text-slate-500 dark:text-slate-400">From</dt>
							<dd class="min-w-0 truncate">
								<a href={model.source_url} class={link} target="_blank" rel="noopener noreferrer">
									{siteOf(model.source_url)}
								</a>
							</dd>
						{/if}
						{#if model.parent_id && model.parent_name}
							<dt class="text-slate-500 dark:text-slate-400">Part of</dt>
							<dd>
								<a href={resolve('/models/[id]', { id: model.parent_id })} class={link}>
									{model.parent_name}
								</a>
							</dd>
						{/if}
						{#if model.library_path}
							<dt class="text-slate-500 dark:text-slate-400">Folder</dt>
							<dd class="break-all">{model.library_path}</dd>
						{/if}
						<dt class="text-slate-500 dark:text-slate-400">Added</dt>
						<dd>{dayOf(model.created_at)}</dd>
					</dl>
					{#if model.notes}
						<p class="mt-3 whitespace-pre-line">{model.notes}</p>
					{/if}
				</section>
			{/if}

			<section class="card text-sm" aria-labelledby="needs-title">
				<div class="mb-2 flex items-baseline justify-between gap-2">
					<h2 id="needs-title" class="stat-label">What it takes</h2>
					<a href="{resolve('/shop/pricing')}?model={model.id}" class="text-sm {link}">Price it</a>
				</div>
				{#if !source}
					<p class="text-slate-600 dark:text-slate-300">
						Add a 3MF saved from Bambu Studio or OrcaSlicer (sliced, for the grams), or print it
						once, and this shows the filament it needs, what that costs and whether you have it.
					</p>
				{:else}
					{#if sources.length > 1}
						<label class="mb-2 block">
							<span class="sr-only">Read it from</span>
							<select class="field w-full" bind:value={sourceIndex}>
								{#each sources as src, i (i)}
									<option value={i}>{sourceLabel(src)}</option>
								{/each}
							</select>
						</label>
					{:else}
						<p class="mb-2 text-xs text-slate-500 dark:text-slate-400">
							From {lowerFirst(sourceLabel(source))}
						</p>
					{/if}
					<ul class="divide-y divide-slate-200 dark:divide-slate-800">
						{#each needs as n, i (i)}
							<li class="flex items-start gap-3 py-2">
								<ColorSwatch hex={n.color_hex} size="sm" label={n.filament_type ?? 'Filament'} />
								<div class="min-w-0 flex-1">
									<p class="flex justify-between gap-2">
										<span class="font-medium">{n.filament_type ?? 'Filament'}</span>
										{#if n.grams != null}
											<span class="font-mono font-semibold tabular-nums">{grams(n.grams)}</span>
										{/if}
									</p>
									{#if n.stock === 'yes'}
										<a
											href={resolve('/spools/[id]', { id: n.spools[0].id })}
											class="block truncate text-emerald-700 hover:underline dark:text-emerald-400"
										>
											✓ {spoolLabel(n.spools[0])}, {grams(n.spools[0].remaining_weight_g)} left{n
												.spools.length > 1
												? ` (+${n.spools.length - 1} more)`
												: ''}
										</a>
									{:else if n.stock === 'short'}
										<p class="text-amber-700 dark:text-amber-300">
											Only {grams(n.have)} left in this color
										</p>
									{:else}
										<p class="text-red-700 dark:text-red-300">None in stock in this color</p>
									{/if}
									{#if n.cost}
										<p class="text-xs text-slate-500 dark:text-slate-400">
											{n.cost.estimate ? '≈ ' : ''}{money(n.cost.amount, n.cost.currency)}{n.cost
												.estimate
												? `, from your ${n.filament_type ?? ''} prices`
												: ''}
										</p>
									{/if}
								</div>
							</li>
						{/each}
					</ul>
					<p class="mt-2 border-t border-slate-200 pt-2 font-medium dark:border-slate-800">
						{needs.every((n) => n.stock === 'yes')
							? 'You have everything for it'
							: `Missing ${needs.filter((n) => n.stock !== 'yes').length} of ${needs.length}`}
					</p>
					{#if power && printers.filter((p) => p.power_w).length > 1}
						<label class="mt-2 flex items-center justify-between gap-2 text-xs">
							<span class="text-slate-600 dark:text-slate-300">Power for printer</span>
							<select bind:value={powerPrinter} class="field min-w-0 py-1 text-xs">
								<option value="">
									{source?.kind === 'print' ? 'The one it printed on' : 'Default printer'}
								</option>
								{#each printers.filter((p) => p.power_w) as p (p.id)}
									<option value={p.id}>{p.name} ({p.power_w} W)</option>
								{/each}
							</select>
						</label>
					{/if}
					{#if needsGrams || power}
						<dl class="mt-1 space-y-0.5 tabular-nums">
							{#if needsGrams}
								<div class="flex justify-between gap-2">
									<dt class="text-slate-600 dark:text-slate-300">Filament</dt>
									<dd>
										{grams(needs.reduce((g, n) => g + (n.grams ?? 0), 0))}{costs(needsTotal)
											? ` · ${needs.some((n) => n.cost?.estimate) ? '≈ ' : ''}${costs(needsTotal)}`
											: ''}
									</dd>
								</div>
							{/if}
							{#if power}
								<div class="flex justify-between gap-2">
									<dt class="text-slate-600 dark:text-slate-300">Electricity</dt>
									<dd>
										{power.kwh != null ? `${power.kwh} kWh over ` : ''}{duration(
											power.seconds
										)}{power.cost != null && currency ? ` · ${money(power.cost, currency)}` : ''}
									</dd>
								</div>
							{/if}
							{#if costs(allCosts) && power?.cost != null && costs(needsTotal)}
								<div
									class="mt-1 flex items-baseline justify-between gap-2 border-t border-line pt-1.5 font-semibold"
								>
									<dt>Total</dt>
									<dd class="font-mono text-lg text-orange-700 dark:text-orange-400">
										{needs.some((n) => n.cost?.estimate) ? '≈ ' : ''}{costs(allCosts)}
									</dd>
								</div>
							{/if}
						</dl>
					{/if}
					{#if power && power.cost == null}
						<p class="mt-1 text-xs text-slate-500 dark:text-slate-400">
							Set your default printer’s watts and a rate per kWh in
							<a href={resolve('/settings')} class="underline">Settings</a> for the electricity cost.
						</p>
					{/if}
					{#if !needsGrams}
						<p class="mt-1 text-xs text-slate-500 dark:text-slate-400">
							This 3MF wasn’t sliced, so it says which filaments it’s set to print with but not how
							much. Slice it in Bambu Studio or OrcaSlicer, save it, and upload it again with
							<b>Replace</b> for the grams and cost.
						</p>
					{:else if needs.some((n) => !n.cost)}
						<p class="mt-1 text-xs text-slate-500 dark:text-slate-400">
							Spools without a price leave their filament out of the cost.
						</p>
					{/if}
				{/if}
			</section>

			{#if prints.length}
				<section class="card" aria-labelledby="prints-title">
					<div class="mb-2 flex items-baseline justify-between gap-2">
						<h2 id="prints-title" class="stat-label">Prints</h2>
						<a href={resolve('/prints')} class="text-sm {link}">All prints</a>
					</div>
					<ul class="space-y-1.5 text-sm">
						{#each prints as p (p.id)}
							<li class="flex flex-wrap justify-between gap-x-3">
								<span>
									{dateTime(printedAt(p))}{p.project_name ? ` · ${p.project_name}` : ''}
									{#if p.outcome === 'failed'}<span
											class="font-semibold text-red-700 dark:text-red-300"
										>
											· failed
										</span>{/if}
								</span>
								<span class="font-mono text-slate-600 tabular-nums dark:text-slate-400">
									{grams(printGrams(p))}
								</span>
							</li>
						{/each}
					</ul>
				</section>
			{/if}

			{#if model.children.length}
				<section class="card" aria-labelledby="parts-title">
					<h2 id="parts-title" class="mb-3 stat-label">Parts and remixes</h2>
					<ul class="space-y-1 text-sm">
						{#each model.children as c (c.id)}
							<li>
								<a href={resolve('/models/[id]', { id: c.id })} class={link}>{c.name}</a>
								<span class="text-slate-500 dark:text-slate-400">· {modelLine(c)}</span>
							</li>
						{/each}
					</ul>
				</section>
			{/if}

			<section class="card" aria-labelledby="picture-title">
				<h2 id="picture-title" class="mb-3 stat-label">Picture</h2>
				{#if model.thumbnail_url}
					<img
						src={serverUrl(model.thumbnail_url)}
						alt="Picture of {model.name}"
						width="128"
						height="128"
						class="mb-2 aspect-square w-32 rounded-lg bg-slate-100 object-contain dark:bg-slate-800"
					/>
				{:else}
					<p class="mb-2 text-sm text-slate-500 dark:text-slate-400">No picture yet.</p>
				{/if}
				<div class="flex flex-wrap gap-2" data-write>
					<button
						type="button"
						class="btn-outline py-2 font-semibold text-slate-700 dark:text-slate-200"
						onclick={() => pictureInput?.click()}
					>
						Upload a picture
					</button>
					{#if model.thumbnail_url}
						<button
							type="button"
							class="btn-outline py-2 font-semibold text-slate-700 dark:text-slate-200"
							onclick={removePicture}
						>
							Remove
						</button>
					{/if}
				</div>
				<input
					bind:this={pictureInput}
					type="file"
					accept="image/png,image/jpeg,image/webp,image/gif,image/avif"
					class="hidden"
					onchange={(e) => uploadPicture(e.currentTarget.files?.[0])}
				/>
				<p class="mt-2 text-xs text-slate-500 dark:text-slate-400" data-write>
					Or turn the 3D view the way you like and press Use as picture.
				</p>
			</section>

			<section class="card text-sm ring-red-200 dark:ring-red-900" data-write>
				{#if confirmDelete}
					<ConfirmInline
						message={model.library_path
							? 'Delete it from Rollcall? Its files stay in the library folder, and a scan adds them back.'
							: 'Delete this model and its files?'}
						busy={deleting}
						onconfirm={remove}
						oncancel={() => (confirmDelete = false)}
					/>
				{:else}
					<button
						type="button"
						class="font-semibold text-red-700 hover:underline dark:text-red-300"
						onclick={() => (confirmDelete = true)}
					>
						Delete model
					</button>
				{/if}
			</section>
		</div>
	</div>
{/if}
