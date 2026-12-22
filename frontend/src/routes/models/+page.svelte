<script lang="ts">
	import { unsaved } from '#lib/state/unsaved.svelte.ts';
	import ListSkeleton from '#lib/components/ListSkeleton.svelte';
	import Notice from '#lib/components/Notice.svelte';
	import PageTitle from '#lib/components/PageTitle.svelte';
	import { resolve } from '$app/paths';
	import { page } from '$app/state';
	import { goto, replaceState } from '$app/navigation';
	import { api, ApiError, latestOnly, serverUrl, SUPERSEDED } from '#lib/api/client.ts';
	import type {
		DuplicateFiles,
		LibraryModel,
		ModelFacets,
		ModelFilter,
		UploadConflict
	} from '#lib/api/types.ts';
	import ConfirmInline from '#lib/components/ConfirmInline.svelte';
	import LibraryScanButton from '#lib/components/LibraryScanButton.svelte';
	import LibraryScanStatus from '#lib/components/LibraryScanStatus.svelte';
	import UploadDuplicateDialog, {
		type DuplicateChoice
	} from '#lib/components/UploadDuplicateDialog.svelte';
	import MenuIcon from '#lib/components/MenuIcon.svelte';
	import { session } from '#lib/state/session.svelte.ts';
	import { onLiveChange } from '#lib/state/live.ts';
	import {
		MODEL_ACCEPT,
		canPreview,
		fileSize,
		modelLine,
		parseTags,
		pickRandom,
		previewFile,
		refused,
		uploadGroups
	} from '#lib/util/models.ts';
	import { onMount } from 'svelte';

	let models = $state<LibraryModel[]>([]);
	let facets = $state<ModelFacets>({
		tags: [],
		designers: [],
		licenses: [],
		printers: [],
		nozzles: []
	});
	let loading = $state(true);
	let error = $state<string | null>(null);
	let notice = $state<string | null>(null);

	// Filters live in the address, so a tag link can be shared or bookmarked.
	const params = page.url.searchParams;
	let filter = $state<ModelFilter>({
		q: params.get('q') ?? '',
		tag: params.get('tag') ?? '',
		designer: params.get('designer') ?? '',
		license: params.get('license') ?? '',
		format: params.get('format') ?? '',
		printer: params.get('printer') ?? '',
		nozzle: params.get('nozzle') ?? '',
		sort: (params.get('sort') as ModelFilter['sort']) ?? 'name'
	});
	const filtered = $derived(
		!!(
			filter.q ||
			filter.tag ||
			filter.designer ||
			filter.license ||
			filter.format ||
			filter.printer ||
			filter.nozzle
		)
	);

	// Typing in the search asks again and again: only the newest answer is shown.
	const newest = latestOnly();
	async function load() {
		try {
			const r = await newest((signal) =>
				Promise.all([api.models(filter, { signal }), api.modelFacets({ signal })])
			);
			if (r === SUPERSEDED) return;
			[models, facets] = r;
			error = null;
			queueThumbnails();
		} catch (e) {
			error = e instanceof ApiError ? e.message : 'Could not load your models.';
		}
		loading = false;
	}

	let searchTimer: ReturnType<typeof setTimeout> | null = null;
	function filterChanged(delay = 0) {
		if (searchTimer) clearTimeout(searchTimer);
		searchTimer = setTimeout(() => {
			const q = new URLSearchParams();
			for (const [k, v] of Object.entries(filter)) {
				if (v && !(k === 'sort' && v === 'name')) q.set(k, String(v));
			}
			const qs = q.toString();
			replaceState(resolve('/models') + (qs ? `?${qs}` : ''), page.state);
			load();
		}, delay);
	}

	function clearFilters() {
		filter = {
			q: '',
			tag: '',
			designer: '',
			license: '',
			format: '',
			printer: '',
			nozzle: '',
			sort: filter.sort
		};
		filterChanged();
	}

	onMount(() => {
		load();
		const stop = onLiveChange(['models', 'model-files'], load);
		return () => {
			stop();
			thumbsStopped = true;
		};
	});

	// Pictures for models without one, drawn here from their files, one at a
	// time. Big files are left for the model's own page.
	const THUMB_MAX_BYTES = 50 * 1024 * 1024;
	const tried = new Set<string>();
	let thumbsRunning = false;
	let thumbsStopped = false;
	async function queueThumbnails() {
		if (thumbsRunning || typeof WebGLRenderingContext === 'undefined') return;
		thumbsRunning = true;
		try {
			for (;;) {
				const next = models.find(
					(m) => !m.thumbnail_url && !tried.has(m.id) && m.formats.some(canPreview)
				);
				if (!next || thumbsStopped) break;
				tried.add(next.id);
				try {
					const detail = await api.model(next.id);
					const f = previewFile(detail.files);
					if (!f || f.size_bytes > THUMB_MAX_BYTES) continue;
					const { renderThumbnail } = await import('#lib/util/modelView.ts');
					const updated = await api.setModelThumbnail(
						next.id,
						await renderThumbnail(f.url, f.format)
					);
					models = models.map((m) => (m.id === updated.id ? updated : m));
				} catch {
					// No picture for this one; the list still works.
				}
			}
		} finally {
			thumbsRunning = false;
		}
	}

	// Adding files.
	let fileInput = $state<HTMLInputElement>();
	let picked = $state<File[]>([]);
	let together = $state(false);
	let uploading = $state<string | null>(null);
	let dragging = $state(false);

	function pick(files: FileList | File[] | null | undefined) {
		const list = Array.from(files ?? []);
		if (list.length === 0) return;
		const bad = refused(list);
		error = bad.length
			? `Rollcall keeps STL, 3MF, OBJ, STEP and ZIP files, so it left out ${bad.join(', ')}.`
			: null;
		picked = list.filter((f) => !bad.includes(f.name));
		together = false;
	}

	// An upload that repeats a model you have waits here for your choice.
	let conflict = $state<UploadConflict | null>(null);
	let conflictFiles = $state<string[]>([]);
	let answer: ((c: DuplicateChoice) => void) | null = null;
	function askAbout(c: UploadConflict, files: File[]): Promise<DuplicateChoice> {
		conflictFiles = files.map((f) => f.name);
		conflict = c;
		return new Promise((r) => (answer = r));
	}
	function chose(c: DuplicateChoice) {
		conflict = null;
		answer?.(c);
		answer = null;
	}

	async function upload() {
		const groups = uploadGroups(picked, together);
		let added = 0;
		const replaced: string[] = [];
		const skipped: string[] = [];
		const failed: string[] = [];
		let last: LibraryModel | null = null;
		for (const [i, g] of groups.entries()) {
			const label = groups.length > 1 ? `Uploading ${i + 1} of ${groups.length}…` : 'Uploading…';
			let opts: Parameters<typeof api.uploadModel>[1] = { duplicates: 'ask' };
			for (;;) {
				uploading = label;
				try {
					last = await api.uploadModel(g, opts);
					if (opts.duplicates === 'replace') replaced.push(last.name);
					else added++;
				} catch (e) {
					const found = e instanceof ApiError && e.code === 'duplicate' && e.data?.duplicate;
					if (found) {
						uploading = 'Waiting for your choice…';
						const c = await askAbout(found as UploadConflict, g);
						if (c.action === 'cancel') skipped.push(g[0].name);
						else {
							opts =
								c.action === 'replace'
									? { duplicates: 'replace', replace: c.id }
									: { duplicates: 'keep', name: c.name };
							continue;
						}
					} else {
						failed.push(`${g[0].name}: ${e instanceof ApiError ? e.message : 'upload failed'}`);
					}
				}
				break;
			}
		}
		uploading = null;
		picked = [];
		if (fileInput) fileInput.value = '';
		error = failed.length ? failed.join(' ') : null;
		const said: string[] = [];
		if (added === 1 && last && replaced.length === 0) said.push(`Added ${last.name}.`);
		else if (added > 0) said.push(`Added ${added} ${added === 1 ? 'model' : 'models'}.`);
		if (replaced.length) said.push(`Replaced the files of ${replaced.join(', ')}.`);
		if (skipped.length) said.push(`Didn't upload ${skipped.join(', ')}.`);
		notice = said.length ? said.join(' ') : null;
		await load();
	}

	// Duplicate files.
	let duplicates = $state<DuplicateFiles[] | null>(null);
	async function showDuplicates() {
		if (duplicates) {
			duplicates = null;
			return;
		}
		try {
			duplicates = await api.modelDuplicates();
		} catch (e) {
			error = e instanceof ApiError ? e.message : 'Could not look for duplicates.';
		}
	}

	// Changing many at once.
	let selecting = $state(false);
	let selected = $state<string[]>([]);
	let batchTags = $state('');
	let batchDesigner = $state('');
	let batchLicense = $state('');
	let confirmDelete = $state(false);
	let batchBusy = $state(false);
	unsaved(() => picked.length > 0 && !uploading, 'the files picked to upload');
	unsaved(
		() => selecting && !!(batchTags.trim() || batchDesigner.trim() || batchLicense.trim()),
		'the selected models'
	);

	function toggle(id: string) {
		selected = selected.includes(id) ? selected.filter((x) => x !== id) : [...selected, id];
	}

	function stopSelecting() {
		selecting = false;
		selected = [];
		confirmDelete = false;
	}

	async function applyBatch(change: 'tags' | 'designer' | 'license' | 'delete') {
		batchBusy = true;
		error = null;
		try {
			const ids = selected;
			const r = await api.batchModels(
				change === 'tags'
					? { ids, add_tags: parseTags(batchTags) }
					: change === 'designer'
						? { ids, designer: batchDesigner }
						: change === 'license'
							? { ids, license: batchLicense }
							: { ids, delete: true }
			);
			notice =
				change === 'delete'
					? `Deleted ${r.changed} ${r.changed === 1 ? 'model' : 'models'}.`
					: `Changed ${r.changed} ${r.changed === 1 ? 'model' : 'models'}.`;
			batchTags = batchDesigner = batchLicense = '';
			if (change === 'delete') stopSelecting();
			await load();
		} catch (e) {
			error = e instanceof ApiError ? e.message : 'Could not change those models.';
		} finally {
			batchBusy = false;
		}
	}

	const card = 'card';
	const select = 'field min-h-11';
	const button = 'btn-outline px-4 py-2 font-semibold disabled:opacity-50';
	const primary = 'btn-primary';

	/** The first letter of a name, for a tile without a picture. */
	function initial(name: string): string {
		return (name.trim().match(/\p{L}|\p{N}/u)?.[0] ?? '?').toUpperCase();
	}
	// A soft wash in one of a few colors, the same for a name every time.
	const washes = [
		'from-orange-100 to-orange-200 text-orange-800 dark:from-orange-950 dark:to-slate-900 dark:text-orange-300',
		'from-sky-100 to-sky-200 text-sky-800 dark:from-sky-950 dark:to-slate-900 dark:text-sky-300',
		'from-emerald-100 to-emerald-200 text-emerald-800 dark:from-emerald-950 dark:to-slate-900 dark:text-emerald-300',
		'from-violet-100 to-violet-200 text-violet-800 dark:from-violet-950 dark:to-slate-900 dark:text-violet-300',
		'from-amber-100 to-amber-200 text-amber-900 dark:from-amber-950 dark:to-slate-900 dark:text-amber-300'
	];
	function wash(name: string): string {
		let h = 0;
		for (const c of name) h = (h * 31 + c.charCodeAt(0)) >>> 0;
		return washes[h % washes.length];
	}
</script>

<svelte:head><title>Models · Rollcall</title></svelte:head>

<header class="mb-4 flex flex-wrap items-end justify-between gap-3">
	<PageTitle eyebrow="Library" title="Models" />
	<div class="flex flex-wrap items-center gap-2">
		{#if session.user?.is_admin}
			<LibraryScanButton class={button} />
		{/if}
		{#if models.length > 1}
			<button
				type="button"
				class={button}
				title="Can't decide what to print? Opens a random model from the list."
				onclick={() => {
					const m = pickRandom(models);
					if (m) goto(resolve('/models/[id]', { id: m.id }));
				}}
			>
				Surprise me
			</button>
		{/if}
		<button type="button" class={button} onclick={showDuplicates} aria-pressed={!!duplicates}>
			Duplicates
		</button>
		<button
			type="button"
			data-write
			class={button}
			aria-pressed={selecting}
			onclick={() => (selecting ? stopSelecting() : (selecting = true))}
		>
			{selecting ? 'Done' : 'Select'}
		</button>
		<span class="hidden h-8 w-px bg-line-strong sm:block" aria-hidden="true"></span>
		<button type="button" data-write class={primary} onclick={() => fileInput?.click()}>
			Add models
		</button>
	</div>
	<input
		bind:this={fileInput}
		type="file"
		multiple
		accept={MODEL_ACCEPT}
		class="hidden"
		onchange={(e) => pick(e.currentTarget.files)}
	/>
</header>

<div
	role="region"
	aria-label="Drop model files here"
	data-write
	class="mb-4 rounded-2xl border-2 border-dashed px-4 py-5 text-center text-sm transition-colors {dragging
		? 'border-orange-500 bg-orange-50 dark:bg-orange-950'
		: 'border-line-strong bg-card/60'}"
	ondragover={(e) => {
		e.preventDefault();
		dragging = true;
	}}
	ondragleave={() => (dragging = false)}
	ondrop={(e) => {
		e.preventDefault();
		dragging = false;
		pick(e.dataTransfer?.files);
	}}
>
	{#if picked.length}
		<div class="text-left">
			<p class="font-medium">
				{picked.length}
				{picked.length === 1 ? 'file' : 'files'} ready ({fileSize(
					picked.reduce((n, f) => n + f.size, 0)
				)})
			</p>
			<ul class="mt-1 max-h-32 overflow-y-auto text-slate-600 dark:text-slate-400">
				{#each picked as f (f.name)}
					<li class="truncate">{f.name}</li>
				{/each}
			</ul>
			{#if picked.filter((f) => !f.name.toLowerCase().endsWith('.zip')).length > 1}
				<label class="mt-2 flex items-center gap-2">
					<input type="checkbox" bind:checked={together} class="size-4 accent-orange-600" />
					These are parts of one model
				</label>
			{/if}
			<p class="mt-1 text-xs text-slate-500 dark:text-slate-400">
				A ZIP becomes one model with all the model files in it.
			</p>
			<div class="mt-3 flex gap-2">
				<button type="button" class={primary} disabled={!!uploading} onclick={upload}>
					{uploading ?? 'Upload'}
				</button>
				<button
					type="button"
					class={button}
					disabled={!!uploading}
					onclick={() => {
						picked = [];
						if (fileInput) fileInput.value = '';
					}}
				>
					Cancel
				</button>
			</div>
		</div>
	{:else}
		<p class="text-slate-600 dark:text-slate-400">
			<MenuIcon
				name="cube"
				class="mr-1 inline size-5 align-text-bottom text-orange-700 dark:text-orange-400"
			/>
			Drop STL, 3MF, OBJ, STEP or ZIP files here, or
			<button
				type="button"
				class="font-semibold text-orange-700 underline dark:text-orange-400"
				onclick={() => fileInput?.click()}
			>
				pick them
			</button>.
		</p>
	{/if}
</div>

{#if error}
	<Notice kind="error" class="mb-4">
		{error}
	</Notice>
{/if}
{#if notice}
	<Notice kind="success" class="mb-4">
		{notice}
	</Notice>
{/if}
<LibraryScanStatus class="{card} mb-4" onchanged={load} />

{#if duplicates}
	<section class="{card} mb-4" aria-labelledby="dup-title">
		<h2 id="dup-title" class="mb-2 font-semibold">Duplicate files</h2>
		{#if duplicates.length === 0}
			<p class="text-sm text-slate-600 dark:text-slate-400">No file is in your library twice.</p>
		{:else}
			<ul class="space-y-3 text-sm">
				{#each duplicates as d (d.sha256)}
					<li>
						<p class="text-xs text-slate-500 dark:text-slate-400">
							Same {fileSize(d.size_bytes)} file, {d.files.length} times
						</p>
						<ul class="mt-1 space-y-0.5">
							{#each d.files as f (f.id)}
								<li>
									<a
										class="font-medium text-orange-700 hover:underline dark:text-orange-400"
										href={resolve('/models/[id]', { id: f.model_id })}
									>
										{f.model_name}
									</a>
									<span class="text-slate-500 dark:text-slate-400">· {f.original_name}</span>
								</li>
							{/each}
						</ul>
					</li>
				{/each}
			</ul>
		{/if}
	</section>
{/if}

<div class="card mb-4 flex flex-wrap items-center gap-2 p-3">
	<input
		type="search"
		placeholder="Search names, files, tags, notes"
		aria-label="Search models"
		bind:value={filter.q}
		oninput={() => filterChanged(250)}
		class="{select} min-w-0 basis-full sm:max-w-sm sm:flex-1 sm:basis-auto"
	/>
	<span class="hidden h-8 w-px bg-line sm:block" aria-hidden="true"></span>
	<select bind:value={filter.tag} onchange={() => filterChanged()} aria-label="Tag" class={select}>
		<option value="">All tags</option>
		{#each facets.tags as t (t.name)}<option value={t.name}>{t.name} ({t.count})</option>{/each}
	</select>
	{#if facets.designers.length}
		<select
			bind:value={filter.designer}
			onchange={() => filterChanged()}
			aria-label="Designer"
			class={select}
		>
			<option value="">All designers</option>
			{#each facets.designers as d (d.name)}<option value={d.name.toLowerCase()}>
					{d.name}
				</option>{/each}
		</select>
	{/if}
	{#if facets.licenses.length}
		<select
			bind:value={filter.license}
			onchange={() => filterChanged()}
			aria-label="License"
			class={select}
		>
			<option value="">All licenses</option>
			{#each facets.licenses as l (l.name)}<option value={l.name.toLowerCase()}>
					{l.name}
				</option>{/each}
		</select>
	{/if}
	<select
		bind:value={filter.format}
		onchange={() => filterChanged()}
		aria-label="File type"
		class={select}
	>
		<option value="">All file types</option>
		<option value="stl">STL</option>
		<option value="3mf">3MF</option>
		<option value="obj">OBJ</option>
		<option value="step">STEP</option>
	</select>
	<!-- What the 3MFs were set up to print on, from their slicer settings. -->
	{#if facets.printers.length}
		<select
			bind:value={filter.printer}
			onchange={() => filterChanged()}
			aria-label="Printer"
			class={select}
		>
			<option value="">All printers</option>
			{#each facets.printers as p (p.name)}<option value={p.name.toLowerCase()}>
					{p.name}
				</option>{/each}
		</select>
	{/if}
	{#if facets.nozzles.length}
		<select
			bind:value={filter.nozzle}
			onchange={() => filterChanged()}
			aria-label="Nozzle"
			class={select}
		>
			<option value="">All nozzles</option>
			{#each facets.nozzles as n (n.name)}<option value={n.name}>{n.name} mm</option>{/each}
		</select>
	{/if}
	<select
		bind:value={filter.sort}
		onchange={() => filterChanged()}
		aria-label="Sort"
		class={select}
	>
		<option value="name">Name</option>
		<option value="newest">Newest</option>
		<option value="oldest">Oldest</option>
		<option value="size">Largest</option>
	</select>
	{#if filtered}
		<button type="button" class="link-action min-h-11 px-2" onclick={clearFilters}> Clear </button>
	{/if}
</div>

{#if selecting}
	<section class="{card} mb-4 space-y-3 text-sm" aria-label="Change selected models">
		<div class="flex flex-wrap items-center gap-2">
			<span
				class="rounded-full bg-orange-700 px-2.5 py-0.5 font-mono text-xs font-semibold text-white tabular-nums"
			>
				{selected.length} selected
			</span>
			<button
				type="button"
				class="text-orange-700 underline dark:text-orange-400"
				onclick={() => (selected = models.map((m) => m.id))}
			>
				Select all {models.length}
			</button>
			{#if selected.length}
				<button type="button" class="underline" onclick={() => (selected = [])}>None</button>
			{/if}
		</div>
		{#if selected.length}
			<div class="flex flex-wrap gap-2">
				<form
					class="flex gap-2"
					onsubmit={(e) => {
						e.preventDefault();
						applyBatch('tags');
					}}
				>
					<input
						class={select}
						placeholder="Add tags"
						aria-label="Tags to add"
						bind:value={batchTags}
					/>
					<button class={button} disabled={batchBusy || !batchTags.trim()}>Add</button>
				</form>
				<form
					class="flex gap-2"
					onsubmit={(e) => {
						e.preventDefault();
						applyBatch('designer');
					}}
				>
					<input
						class={select}
						placeholder="Designer"
						aria-label="Designer for all"
						list="model-designers"
						bind:value={batchDesigner}
					/>
					<button class={button} disabled={batchBusy}>Set</button>
				</form>
				<form
					class="flex gap-2"
					onsubmit={(e) => {
						e.preventDefault();
						applyBatch('license');
					}}
				>
					<input
						class={select}
						placeholder="License"
						aria-label="License for all"
						list="model-licenses"
						bind:value={batchLicense}
					/>
					<button class={button} disabled={batchBusy}>Set</button>
				</form>
				{#if confirmDelete}
					<ConfirmInline
						message="Delete {selected.length} {selected.length === 1
							? 'model'
							: 'models'} and their uploaded files?"
						busy={batchBusy}
						onconfirm={() => applyBatch('delete')}
						oncancel={() => (confirmDelete = false)}
					/>
				{:else}
					<button
						type="button"
						class="rounded-lg px-3 py-2 font-semibold text-red-700 ring-1 ring-red-300 hover:bg-red-50 dark:text-red-300 dark:ring-red-800 dark:hover:bg-red-950"
						onclick={() => (confirmDelete = true)}
					>
						Delete
					</button>
				{/if}
			</div>
		{/if}
	</section>
	<datalist id="model-designers">
		{#each facets.designers as d (d.name)}<option value={d.name}></option>{/each}
	</datalist>
	<datalist id="model-licenses">
		{#each facets.licenses as l (l.name)}<option value={l.name}></option>{/each}
	</datalist>
{/if}

{#if loading}
	<ListSkeleton label="Loading models…" />
{:else if models.length === 0}
	<div class="rounded-2xl border-2 border-dashed border-line-strong bg-card/60 py-12 text-center">
		<MenuIcon name="cube" class="mx-auto mb-2 size-10 text-orange-700 dark:text-orange-400" />
		{#if filtered}
			<p class="font-medium">Nothing matches.</p>
			<p class="mt-1 text-sm text-slate-500 dark:text-slate-400">Try another search or filter.</p>
		{:else}
			<p class="font-medium">No models yet.</p>
			<p class="mt-1 text-sm text-slate-500 dark:text-slate-400" data-write>
				Add STL, 3MF, OBJ or STEP files above{session.user?.is_admin
					? ', or scan your library folder'
					: ''}.
			</p>
		{/if}
	</div>
{:else}
	<p class="mb-3 stat-label">
		<span class="text-slate-900 tabular-nums dark:text-white">{models.length}</span>
		{models.length === 1 ? 'model' : 'models'}
	</p>
	<ul
		class="grid grid-cols-2 gap-3 sm:grid-cols-3 sm:gap-4 lg:grid-cols-[repeat(auto-fill,minmax(14rem,1fr))]"
	>
		{#each models as m (m.id)}
			{@const isSelected = selected.includes(m.id)}
			<li
				class="group relative flex flex-col overflow-hidden rounded-2xl bg-card shadow-sm ring-1 transition hover:shadow-md hover:ring-2 hover:ring-orange-500 motion-safe:hover:-translate-y-0.5 {isSelected
					? 'ring-2 ring-orange-600 dark:ring-orange-400'
					: 'ring-line'}"
			>
				<a
					href={resolve('/models/[id]', { id: m.id })}
					class="flex flex-1 flex-col"
					onclick={(e) => {
						if (selecting) {
							e.preventDefault();
							toggle(m.id);
						}
					}}
				>
					<div
						class="flex aspect-square items-center justify-center border-b border-line-soft {m.thumbnail_url
							? 'bg-slate-100 dark:bg-slate-800'
							: `bg-linear-to-br ${wash(m.name)}`}"
					>
						{#if m.thumbnail_url}
							<img
								src={serverUrl(m.thumbnail_url)}
								alt=""
								loading="lazy"
								width="320"
								height="320"
								class="size-full object-contain p-2 transition motion-safe:group-hover:scale-[1.03]"
							/>
						{:else}
							<span class="text-5xl font-extrabold tracking-tight" aria-hidden="true">
								{initial(m.name)}
							</span>
						{/if}
					</div>
					<div class="flex flex-1 flex-col gap-1.5 p-3">
						<h2 class="truncate font-bold" title={m.name}>{m.name}</h2>
						<p class="truncate text-xs text-slate-600 dark:text-slate-400">{modelLine(m)}</p>
						{#if m.tags.length}<p class="flex flex-wrap gap-1">
								{#each m.tags.slice(0, 3) as t (t)}
									<span
										class="rounded-full bg-orange-50 px-2 py-0.5 text-xs font-medium text-orange-800 ring-1 ring-orange-200 dark:bg-orange-950 dark:text-orange-200 dark:ring-orange-900"
									>
										{t}
									</span>
								{/each}
								{#if m.tags.length > 3}<span class="text-xs text-slate-600 dark:text-slate-400">
										+{m.tags.length - 3}
									</span>{/if}
							</p>{/if}
						{#if m.print_count}
							<p class="mt-auto pt-1 text-xs text-slate-600 dark:text-slate-400">
								<span class="font-mono font-semibold text-slate-900 tabular-nums dark:text-white">
									{m.print_count}
								</span>
								{m.print_count === 1 ? 'print' : 'prints'}
							</p>
						{/if}
					</div>
				</a>
				{#if isSelected}
					<span
						class="pointer-events-none absolute inset-0 rounded-2xl bg-orange-500/10 dark:bg-orange-400/10"
						aria-hidden="true"
					></span>
				{/if}
				{#if selecting}
					<input
						type="checkbox"
						class="absolute top-2 left-2 size-6 accent-orange-600"
						checked={isSelected}
						onchange={() => toggle(m.id)}
						aria-label="Select {m.name}"
					/>
				{/if}
				<span
					class="absolute top-2 right-2 rounded-md bg-white px-1.5 py-0.5 font-mono text-[10px] font-semibold text-slate-700 uppercase shadow-sm ring-1 ring-line dark:bg-slate-900 dark:text-slate-200"
				>
					{m.formats.join(' ')}
				</span>
			</li>
		{/each}
	</ul>
{/if}

<UploadDuplicateDialog {conflict} files={conflictFiles} onchoose={chose} />
