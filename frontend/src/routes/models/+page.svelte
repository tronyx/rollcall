<script lang="ts">
	import ListSkeleton from '#lib/components/ListSkeleton.svelte';
	import Notice from '#lib/components/Notice.svelte';
	import { resolve } from '$app/paths';
	import { page } from '$app/state';
	import { goto, replaceState } from '$app/navigation';
	import { api, ApiError, latestOnly, serverUrl, SUPERSEDED } from '#lib/api/client.ts';
	import type {
		DuplicateFiles,
		LibraryModel,
		LibraryScan,
		ModelFacets,
		ModelFilter,
		UploadConflict
	} from '#lib/api/types.ts';
	import ConfirmInline from '#lib/components/ConfirmInline.svelte';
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
	let facets = $state<ModelFacets>({ tags: [], designers: [], licenses: [] });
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
		sort: (params.get('sort') as ModelFilter['sort']) ?? 'name'
	});
	const filtered = $derived(
		!!(filter.q || filter.tag || filter.designer || filter.license || filter.format)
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
		filter = { q: '', tag: '', designer: '', license: '', format: '', sort: filter.sort };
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

	// The library folder.
	let scanning = $state(false);
	let scan = $state<LibraryScan | null>(null);
	async function runScan() {
		scanning = true;
		error = null;
		try {
			scan = await api.scanLibrary();
			await load();
		} catch (e) {
			error = e instanceof ApiError ? e.message : 'Could not scan the library folder.';
		} finally {
			scanning = false;
		}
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

	const card =
		'rounded-2xl bg-white p-4 shadow-sm ring-1 ring-slate-200 dark:bg-slate-900 dark:ring-slate-800';
	const select =
		'rounded-lg border-0 bg-white px-3 py-2 text-sm shadow-sm ring-1 ring-slate-300 focus:ring-2 focus:ring-orange-500 dark:bg-slate-800 dark:ring-slate-700';
	const button =
		'rounded-lg px-3 py-2 text-sm font-semibold text-slate-700 ring-1 ring-slate-300 hover:bg-slate-50 disabled:opacity-50 dark:text-slate-200 dark:ring-slate-700 dark:hover:bg-slate-800';
	const primary =
		'rounded-lg bg-orange-700 px-4 py-2 text-sm font-semibold text-white shadow-sm hover:bg-orange-800 disabled:opacity-50';
</script>

<svelte:head><title>Models · Rollcall</title></svelte:head>

<header class="mb-4 flex flex-wrap items-center justify-between gap-3">
	<h1 class="text-xl font-bold tracking-tight">Models</h1>
	<div class="flex flex-wrap gap-2">
		{#if session.user?.is_admin}
			<button type="button" data-write class={button} disabled={scanning} onclick={runScan}>
				{scanning ? 'Scanning…' : 'Scan library folder'}
			</button>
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
	class="mb-4 rounded-2xl border-2 border-dashed px-4 py-4 text-center text-sm transition-colors {dragging
		? 'border-orange-500 bg-orange-50 dark:bg-orange-950'
		: 'border-slate-300 dark:border-slate-700'}"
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
{#if scan}
	<section class="{card} mb-4 text-sm" aria-label="Scan result">
		<p>
			Found {scan.models_added} new {scan.models_added === 1 ? 'model' : 'models'} and {scan.files_added}
			new {scan.files_added === 1 ? 'file' : 'files'}{scan.files_removed
				? `; ${scan.files_removed} ${scan.files_removed === 1 ? 'file is' : 'files are'} gone from the folder`
				: ''}.
		</p>
		{#if scan.problems.length}
			<details class="mt-2">
				<summary class="cursor-pointer">{scan.problems.length} files couldn't be read</summary>
				<ul class="mt-1 list-disc pl-5 text-slate-600 dark:text-slate-400">
					{#each scan.problems as p (p)}<li>{p}</li>{/each}
				</ul>
			</details>
		{/if}
		<button type="button" class="mt-2 text-xs underline" onclick={() => (scan = null)}>Hide</button>
	</section>
{/if}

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

<div class="mb-4 flex flex-wrap items-center gap-2">
	<input
		type="search"
		placeholder="Search names, files, tags, notes"
		aria-label="Search models"
		bind:value={filter.q}
		oninput={() => filterChanged(250)}
		class="{select} min-w-0 basis-full sm:max-w-xs sm:flex-1 sm:basis-auto"
	/>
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
		<button
			type="button"
			class="text-sm font-semibold text-orange-700 dark:text-orange-400"
			onclick={clearFilters}
		>
			Clear
		</button>
	{/if}
</div>

{#if selecting}
	<section class="{card} mb-4 space-y-3 text-sm" aria-label="Change selected models">
		<div class="flex flex-wrap items-center gap-2">
			<span class="font-medium">{selected.length} selected</span>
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
	<div
		class="rounded-2xl border-2 border-dashed border-slate-300 py-12 text-center dark:border-slate-700"
	>
		{#if filtered}
			<p class="font-medium">Nothing matches.</p>
			<p class="mt-1 text-sm text-slate-500 dark:text-slate-400">Try another search or filter.</p>
		{:else}
			<p class="font-medium">No models yet.</p>
			<p class="mt-1 text-sm text-slate-500 dark:text-slate-400">
				Add STL, 3MF, OBJ or STEP files above{session.user?.is_admin
					? ', or scan your library folder'
					: ''}.
			</p>
		{/if}
	</div>
{:else}
	<p class="mb-2 text-sm text-slate-500 dark:text-slate-400">
		{models.length}
		{models.length === 1 ? 'model' : 'models'}
	</p>
	<ul class="grid grid-cols-2 gap-3 sm:grid-cols-3 lg:grid-cols-4">
		{#each models as m (m.id)}
			{@const isSelected = selected.includes(m.id)}
			<li
				class="relative overflow-hidden rounded-2xl bg-white shadow-sm ring-1 dark:bg-slate-900 {isSelected
					? 'ring-2 ring-orange-500'
					: 'ring-slate-200 dark:ring-slate-800'}"
			>
				<a
					href={resolve('/models/[id]', { id: m.id })}
					class="block"
					onclick={(e) => {
						if (selecting) {
							e.preventDefault();
							toggle(m.id);
						}
					}}
				>
					<div
						class="flex aspect-square items-center justify-center bg-slate-100 dark:bg-slate-800"
					>
						{#if m.thumbnail_url}
							<img
								src={serverUrl(m.thumbnail_url)}
								alt=""
								loading="lazy"
								width="320"
								height="320"
								class="size-full object-contain"
							/>
						{:else}
							<MenuIcon name="cube" class="size-12 text-slate-500 dark:text-slate-400" />
						{/if}
					</div>
					<div class="p-3">
						<h2 class="truncate font-semibold" title={m.name}>{m.name}</h2>
						<p class="truncate text-xs text-slate-500 dark:text-slate-400">{modelLine(m)}</p>
						{#if m.tags.length}
							<p class="mt-1 flex flex-wrap gap-1">
								{#each m.tags.slice(0, 3) as t (t)}
									<span
										class="rounded-full bg-slate-100 px-2 py-0.5 text-xs text-slate-700 dark:bg-slate-800 dark:text-slate-300"
									>
										{t}
									</span>
								{/each}
								{#if m.tags.length > 3}<span class="text-xs text-slate-500">
										+{m.tags.length - 3}
									</span>{/if}
							</p>
						{/if}
					</div>
				</a>
				{#if selecting}
					<input
						type="checkbox"
						class="absolute top-2 left-2 size-5 accent-orange-600"
						checked={isSelected}
						onchange={() => toggle(m.id)}
						aria-label="Select {m.name}"
					/>
				{/if}
				<span
					class="absolute top-2 right-2 rounded bg-white/90 px-1.5 py-0.5 text-[10px] font-semibold text-slate-700 uppercase dark:bg-slate-900/90 dark:text-slate-200"
				>
					{m.formats.join(' ')}
				</span>
			</li>
		{/each}
	</ul>
{/if}

<UploadDuplicateDialog {conflict} files={conflictFiles} onchoose={chose} />
